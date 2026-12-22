use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::arch::x86_64::cpu::UserAccess;
use crate::arch::x86_64::interrupts::Registers;
use crate::arch::x86_64::io::{rdmsr, wrmsr};
use crate::arch::x86_64::{enable_interrupts, rtc, timer};
use crate::console;
use crate::mem::paging;
use crate::process;
use crate::vfs::{self, Error, Kind};

const MAX_IO: usize = 64 * 1024;
const MAX_PATH: usize = 512;

const SYS_READ: usize = 0;
const SYS_WRITE: usize = 1;
const SYS_OPEN: usize = 2;
const SYS_CLOSE: usize = 3;
const SYS_LSEEK: usize = 8;
const SYS_GETPID: usize = 39;
const SYS_EXIT: usize = 60;
const SYS_EXEC: usize = 59;
const SYS_UNAME: usize = 63;
const SYS_GETCWD: usize = 79;
const SYS_CHDIR: usize = 80;
const SYS_MKDIR: usize = 83;
const SYS_UNLINK: usize = 87;
const SYS_GETUID: usize = 102;
const SYS_GETPPID: usize = 110;
const SYS_DATE: usize = 1000;
const SYS_CLEAR: usize = 1001;
const SYS_REBOOT: usize = 1002;
const SYS_HALT: usize = 1003;
const SYS_UPTIME: usize = 1004;
const SYS_LIST: usize = 1005;
const SYS_SPAWN: usize = 1006;
const SYS_SLEEP: usize = 1007;
const SYS_PS: usize = 1008;
const SYS_WAIT: usize = 1009;

const O_WRITE: usize = 1;
const O_RDWR: usize = 2;
const O_CREAT: usize = 0x40;
const O_TRUNC: usize = 0x200;
const O_APPEND: usize = 0x400;
const O_DIRECTORY: usize = 0x10000;

const ENOENT: isize = -2;
const ENOEXEC: isize = -8;
const EBADF: isize = -9;
const EAGAIN: isize = -11;
const EACCES: isize = -13;
const EFAULT: isize = -14;
const EEXIST: isize = -17;
const ENOTDIR: isize = -20;
const EISDIR: isize = -21;
const EINVAL: isize = -22;
const ENFILE: isize = -23;
const ERANGE: isize = -34;
const ENOSYS: isize = -38;

const MSR_FS_BASE: u32 = 0xc000_0100;
const MSR_GS_BASE: u32 = 0xc000_0101;

const ARCH_SET_FS: u64 = 0x1001;
const ARCH_SET_GS: u64 = 0x1002;
const ARCH_GET_FS: u64 = 0x1003;
const ARCH_GET_GS: u64 = 0x1004;

pub fn handle(registers: &mut Registers) -> u64 {
    let number = registers.rax as usize;

    if number == SYS_EXIT {
        return process::exit_current(registers.rdi as i32);
    }

    if number == SYS_WAIT {
        return process::wait_for_child(registers, registers.rdi as i32);
    }

    if number == SYS_SLEEP {
        return process::block_wake(registers, timer::ticks_for_ms(registers.rdi), 0);
    }

    if number == SYS_READ && registers.rdi == 0 {
        return read_stdin(registers, registers.rsi as usize, registers.rdx as usize);
    }

    if number == SYS_SPAWN {
        let Some(path) = user_string(registers.rdi as usize, MAX_PATH) else {
            registers.rax = EINVAL as u64;
            return 0;
        };
        return match process::spawn_path(&path) {
            Ok(pid) => {
                registers.rax = pid as u64;
                0
            }
            Err(()) => {
                registers.rax = ENOEXEC as u64;
                0
            }
        };
    }

    if number == SYS_EXEC {
        let Some(path) = user_string(registers.rdi as usize, MAX_PATH) else {
            registers.rax = EINVAL as u64;
            return 0;
        };
        return match process::exec_path(&path) {
            Ok((entry, stack)) => {
                registers.r15 = 0;
                registers.r14 = 0;
                registers.r13 = 0;
                registers.r12 = 0;
                registers.r11 = 0;
                registers.r10 = 0;
                registers.r9 = 0;
                registers.r8 = 0;
                registers.rbp = 0;
                registers.rdi = 0;
                registers.rsi = 0;
                registers.rdx = 0;
                registers.rcx = 0;
                registers.rbx = 0;
                registers.rax = 0;
                registers.rip = entry;
                registers.cs = 0x23;
                registers.rflags = 0x202;
                registers.rsp = stack;
                registers.ss = 0x1b;
                0
            }
            Err(()) => {
                registers.rax = ENOEXEC as u64;
                0
            }
        };
    }

    let result = match number {
        SYS_READ => read(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        SYS_WRITE => write(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        SYS_OPEN => open(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        SYS_CLOSE => close(registers.rdi as usize),
        SYS_LSEEK => lseek(
            registers.rdi as usize,
            registers.rsi as isize,
            registers.rdx as usize,
        ),
        SYS_GETPID => process::current_pid() as isize,
        SYS_UNAME => uname(registers.rdi as usize),
        SYS_GETCWD => getcwd(registers.rdi as usize, registers.rsi as usize),
        SYS_CHDIR => chdir(registers.rdi as usize),
        SYS_MKDIR => mkdir(registers.rdi as usize),
        SYS_UNLINK => unlink(registers.rdi as usize),
        SYS_GETUID => 0,
        SYS_GETPPID => process::parent_pid() as isize,
        SYS_DATE => date(registers.rdi as usize, registers.rsi as usize),
        SYS_CLEAR => {
            console::clear();
            0
        }
        SYS_REBOOT => {
            crate::uefi::reset();
        }
        SYS_HALT => {
            crate::arch::x86_64::halt();
        }
        SYS_UPTIME => timer::uptime_ms() as isize,
        SYS_LIST => list(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        SYS_PS => ps(registers.rdi as usize, registers.rsi as usize),
        _ => -38,
    };

    registers.rax = result as u64;
    0
}

pub fn handle_linux(registers: &mut Registers) -> u64 {
    enable_interrupts();
    let number = registers.rax as usize;

    if number == SYS_EXIT || number == 231 {
        return process::exit_current(registers.rdi as i32);
    }

    if number == 0 && registers.rdi == 0 {
        return read_stdin(registers, registers.rsi as usize, registers.rdx as usize);
    }

    let result = match number {
        0 => read(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        1 => write(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        2 => open(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        3 => close(registers.rdi as usize),
        8 => lseek(
            registers.rdi as usize,
            registers.rsi as isize,
            registers.rdx as usize,
        ),
        39 => process::current_pid() as isize,
        63 => uname(registers.rdi as usize),
        79 => getcwd(registers.rdi as usize, registers.rsi as usize),
        80 => chdir(registers.rdi as usize),
        83 => mkdir(registers.rdi as usize),
        87 => unlink(registers.rdi as usize),
        102 | 104 | 107 | 108 => 0,
        110 => process::parent_pid() as isize,
        158 => arch_prctl(registers),
        218 => process::current_pid() as isize,
        273 => 0,
        334 => 0,
        _ => ENOSYS,
    };

    registers.rax = result as u64;
    0
}

fn arch_prctl(registers: &mut Registers) -> isize {
    let code = registers.rdi;
    let address = registers.rsi;
    unsafe {
        match code {
            ARCH_SET_FS => {
                wrmsr(MSR_FS_BASE, address);
                0
            }
            ARCH_SET_GS => {
                wrmsr(MSR_GS_BASE, address);
                0
            }
            ARCH_GET_FS => {
                registers.rsi = rdmsr(MSR_FS_BASE);
                0
            }
            ARCH_GET_GS => {
                registers.rsi = rdmsr(MSR_GS_BASE);
                0
            }
            _ => EINVAL,
        }
    }
}

fn read_stdin(registers: &mut Registers, pointer: usize, count: usize) -> u64 {
    if count == 0 {
        registers.rax = 0;
        return 0;
    }
    let Some(key) = console::try_read_key() else {
        return process::block_wake(registers, 1, EAGAIN);
    };
    let byte = match key {
        0x000d => b'\n',
        0x0008 => 0x7f,
        value if value < 0x100 => value as u8,
        _ => 0,
    };
    if !copy_to_user(pointer, &[byte]) {
        registers.rax = EFAULT as u64;
        return 0;
    }
    registers.rax = 1;
    0
}

fn read(fd: usize, pointer: usize, count: usize) -> isize {
    if count == 0 {
        return 0;
    }

    if fd == 0 {
        let key = console::read_key();
        let byte = match key {
            0x000d => b'\n',
            0x0008 => 0x7f,
            value if value < 0x100 => value as u8,
            _ => 0,
        };
        if !copy_to_user(pointer, &[byte]) {
            return EFAULT;
        }
        return 1;
    }

    process::with_files(|files| {
        let Some(slot) = files.descriptors.get_mut(fd) else {
            return EBADF;
        };
        let Some(entry) = slot.as_mut() else {
            return EBADF;
        };

        if entry.node.lock().kind() == Kind::Dir {
            return EISDIR;
        }

        let want = count.min(MAX_IO);
        let mut buffer = vec![0u8; want];
        let read = entry.node.lock().read_at(entry.offset, &mut buffer);
        if read > 0 {
            entry.offset += read;
        }

        if !copy_to_user(pointer, &buffer[..read]) {
            return EFAULT;
        }
        read as isize
    })
    .unwrap_or(EBADF)
}

fn write(fd: usize, pointer: usize, count: usize) -> isize {
    if count == 0 {
        return 0;
    }

    let want = count.min(MAX_IO);
    let Some(data) = copy_from_user(pointer, want) else {
        return EFAULT;
    };

    if fd == 1 || fd == 2 {
        console::write_bytes(&data);
        return data.len() as isize;
    }

    process::with_files(|files| {
        let Some(slot) = files.descriptors.get_mut(fd) else {
            return EBADF;
        };
        let Some(entry) = slot.as_mut() else {
            return EBADF;
        };
        if !entry.writable {
            return EBADF;
        }

        let start = if entry.append {
            entry.node.lock().size()
        } else {
            entry.offset
        };
        let written = entry.node.lock().write_at(start, &data);
        entry.offset = start + written;
        written as isize
    })
    .unwrap_or(EBADF)
}

fn open(pointer: usize, flags: usize, _mode: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };

    let create = flags & O_CREAT != 0;
    let writable = flags & (O_WRITE | O_RDWR) != 0;
    let truncate = flags & O_TRUNC != 0;
    let append = flags & O_APPEND != 0;

    let node = match fs.resolve(&cwd, &path) {
        Ok(node) => node,
        Err(Error::NotFound) if create => {
            if fs.create_file(&cwd, &path).is_err() {
                return ENOENT;
            }
            match fs.resolve(&cwd, &path) {
                Ok(node) => node,
                Err(_) => return ENOENT,
            }
        }
        Err(error) => return errno(error),
    };

    let kind = node.lock().kind();
    if kind == Kind::Dir {
        if writable || truncate || flags & O_DIRECTORY == 0 && create {
            return EISDIR;
        }
    } else if flags & O_DIRECTORY != 0 {
        return ENOTDIR;
    }

    if truncate && writable && kind == Kind::File {
        node.lock().truncate();
    }

    process::with_files(|files| {
        for index in 3..files.descriptors.len() {
            if files.descriptors[index].is_none() {
                files.descriptors[index] = Some(process::Fd {
                    node,
                    offset: 0,
                    writable,
                    append,
                });
                return index as isize;
            }
        }
        ENFILE
    })
    .unwrap_or(EBADF)
}

fn close(fd: usize) -> isize {
    if fd < 3 {
        return EBADF;
    }
    process::with_files(|files| match files.descriptors.get_mut(fd) {
        Some(slot) if slot.is_some() => {
            *slot = None;
            0
        }
        _ => EBADF,
    })
    .unwrap_or(EBADF)
}

fn lseek(fd: usize, offset: isize, whence: usize) -> isize {
    if fd < 3 {
        return EBADF;
    }
    process::with_files(|files| {
        let Some(entry) = files.descriptors.get_mut(fd).and_then(|slot| slot.as_mut()) else {
            return EBADF;
        };

        let base = match whence {
            0 => 0,
            1 => entry.offset as isize,
            2 => entry.node.lock().size() as isize,
            _ => return EINVAL,
        };
        let target = match base.checked_add(offset) {
            Some(value) if value >= 0 => value as usize,
            _ => return EINVAL,
        };
        entry.offset = target;
        target as isize
    })
    .unwrap_or(EBADF)
}

fn getcwd(pointer: usize, size: usize) -> isize {
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    let bytes = cwd.as_bytes();
    let needed = bytes.len() + 1;
    let mut out = vec![0u8; needed];
    out[..bytes.len()].copy_from_slice(bytes);
    let count = needed.min(size);
    if count == 0 {
        return EINVAL;
    }
    if !copy_to_user(pointer, &out[..count]) {
        return EFAULT;
    }
    if count < needed {
        return ERANGE;
    }
    needed as isize
}

fn chdir(pointer: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };

    match fs.resolve(&cwd, &path) {
        Ok(node) => {
            if node.lock().kind() != Kind::Dir {
                return ENOTDIR;
            }
            let normalized = fs.normalize(&cwd, &path);
            process::with_files(|files| files.cwd = normalized);
            0
        }
        Err(error) => errno(error),
    }
}

fn mkdir(pointer: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    match fs.mkdir(&cwd, &path) {
        Ok(()) => 0,
        Err(error) => errno(error),
    }
}

fn unlink(pointer: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    match fs.remove(&cwd, &path) {
        Ok(()) => 0,
        Err(error) => errno(error),
    }
}

fn uname(pointer: usize) -> isize {
    let mut out = [0u8; 390];
    let fields: [&[u8]; 6] = [b"Zuse", b"zuse", b"0.1.1", b"0.1.1", b"x86_64", b""];
    for (index, field) in fields.iter().enumerate() {
        let base = index * 65;
        let count = field.len().min(64);
        out[base..base + count].copy_from_slice(&field[..count]);
    }
    if !copy_to_user(pointer, &out) {
        return EFAULT;
    }
    0
}

fn date(pointer: usize, size: usize) -> isize {
    let Some(now) = rtc::now() else {
        return EINVAL;
    };
    let text = alloc::format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}\n",
        now.year,
        now.month,
        now.day,
        now.hour,
        now.minute,
        now.second
    );
    let bytes = text.as_bytes();
    let count = bytes.len().min(size);
    if !copy_to_user(pointer, &bytes[..count]) {
        return EFAULT;
    }
    count as isize
}

fn list(pointer: usize, buffer: usize, size: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    let entries = match fs.list(&cwd, &path) {
        Ok(entries) => entries,
        Err(error) => return errno(error),
    };

    let mut out = String::new();
    for (name, kind) in entries {
        out.push(if kind == Kind::Dir { 'd' } else { 'f' });
        out.push(' ');
        out.push_str(&name);
        out.push('\n');
    }

    let bytes = out.as_bytes();
    let count = bytes.len().min(size);
    if count > 0 && !copy_to_user(buffer, &bytes[..count]) {
        return EFAULT;
    }
    count as isize
}

fn ps(pointer: usize, size: usize) -> isize {
    let text = process::listing();
    let bytes = text.as_bytes();
    let count = bytes.len().min(size);
    if count > 0 && !copy_to_user(pointer, &bytes[..count]) {
        return EFAULT;
    }
    count as isize
}

fn errno(error: Error) -> isize {
    match error {
        Error::NotFound => ENOENT,
        Error::NotDir => ENOTDIR,
        Error::IsDir => EISDIR,
        Error::Exists => EEXIST,
        Error::NotEmpty => EACCES,
        Error::Invalid => EINVAL,
    }
}

fn copy_from_user(pointer: usize, count: usize) -> Option<Vec<u8>> {
    if !mapped(pointer, count) {
        return None;
    }
    let mut out = vec![0u8; count];
    let _access = UserAccess::begin();
    unsafe {
        core::ptr::copy_nonoverlapping(pointer as *const u8, out.as_mut_ptr(), count);
    }
    Some(out)
}

fn copy_to_user(pointer: usize, data: &[u8]) -> bool {
    if !mapped(pointer, data.len()) {
        return false;
    }
    let _access = UserAccess::begin();
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), pointer as *mut u8, data.len());
    }
    true
}

fn user_string(pointer: usize, limit: usize) -> Option<String> {
    let mut bytes = Vec::new();
    let _access = UserAccess::begin();
    for offset in 0..limit {
        let address = pointer.checked_add(offset)?;
        if !mapped(address, 1) {
            return None;
        }
        let byte = unsafe { *(address as *const u8) };
        if byte == 0 {
            break;
        }
        bytes.push(byte);
    }
    let text = core::str::from_utf8(&bytes).ok()?;
    Some(String::from(text))
}

fn mapped(address: usize, length: usize) -> bool {
    if length == 0 {
        return true;
    }
    let Some(end) = address.checked_add(length) else {
        return false;
    };
    if address < paging::USER_BASE as usize || end > paging::USER_TOP as usize {
        return false;
    }

    let mut page = address & !0xfff;
    while page < end {
        if paging::translate(page as u64).is_none() {
            return false;
        }
        page += 4096;
    }
    true
}
