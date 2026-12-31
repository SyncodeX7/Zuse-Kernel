use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::arch::x86_64::cpu::UserAccess;
use crate::arch::x86_64::interrupts::Registers;
use crate::arch::x86_64::{enable_interrupts, rtc, timer};
use crate::console;
use crate::disk;
use crate::mem::{paging, user};
use crate::process;
use crate::random;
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
const SYS_RMDIR: usize = 84;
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
const SYS_SPAWN_ARGS: usize = 1010;
const SYS_EXEC_ARGS: usize = 1011;

const O_WRITE: usize = 1;
const O_RDWR: usize = 2;
const O_CREAT: usize = 0x40;
const O_TRUNC: usize = 0x200;
const O_APPEND: usize = 0x400;
const O_DIRECTORY: usize = 0x10000;

const ENOENT: isize = -2;
const EIO: isize = -5;
const ENOEXEC: isize = -8;
const EBADF: isize = -9;
const EAGAIN: isize = -11;
const EFAULT: isize = -14;
const EEXIST: isize = -17;
const ENOTDIR: isize = -20;
const EISDIR: isize = -21;
const EINVAL: isize = -22;
const ENFILE: isize = -23;
const ENOTTY: isize = -25;
const ENOSPC: isize = -28;
const ESPIPE: isize = -29;
const ERANGE: isize = -34;
const ENOSYS: isize = -38;
const ENOTEMPTY: isize = -39;

const ARCH_SET_GS: u64 = 0x1001;
const ARCH_SET_FS: u64 = 0x1002;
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

    if number == SYS_SPAWN_ARGS {
        let Some(path) = user_string(registers.rdi as usize, MAX_PATH) else {
            registers.rax = EFAULT as u64;
            return 0;
        };
        let Some(argv) = user_args(registers.rsi as usize, &path) else {
            registers.rax = EFAULT as u64;
            return 0;
        };
        return match process::spawn_args(&path, &argv) {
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

    if number == SYS_EXEC || number == SYS_EXEC_ARGS {
        let Some(path) = user_string(registers.rdi as usize, MAX_PATH) else {
            registers.rax = EFAULT as u64;
            return 0;
        };
        let argv = if number == SYS_EXEC_ARGS {
            let Some(argv) = user_args(registers.rsi as usize, &path) else {
                registers.rax = EFAULT as u64;
                return 0;
            };
            argv
        } else {
            vec![path.clone()]
        };
        return match process::exec_args(&path, &argv) {
            Ok((entry, stack)) => {
                enter_user(registers, entry, stack);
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
        SYS_RMDIR => rmdir(registers.rdi as usize),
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
        return read_stdin_linux(registers, registers.rsi as usize, registers.rdx as usize);
    }

    if number == SYS_EXEC {
        return execve(registers);
    }

    if number == 35 {
        return nanosleep(registers);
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
        4 | 6 => stat_path(registers.rdi as usize, registers.rsi as usize),
        5 => fstat(registers.rdi as usize, registers.rsi as usize),
        7 => 0,
        8 => linux_lseek(
            registers.rdi as usize,
            registers.rsi as isize,
            registers.rdx as usize,
        ),
        9 => mmap(registers),
        10 => mprotect(registers),
        11 => munmap(registers),
        12 => brk(registers),
        13 => rt_sigaction(registers.rdx as usize),
        14 => rt_sigprocmask(registers.rdx as usize),
        16 => ENOTTY,
        21 => access(registers.rdi as usize),
        25 => mremap(registers),
        28 | 157 | 273 | 334 => 0,
        39 | 186 => process::current_pid() as isize,
        63 => uname(registers.rdi as usize),
        72 => fcntl(registers.rdi as usize),
        74 | 75 => fsync_fd(registers.rdi as usize),
        76 => truncate_path(registers.rdi as usize, registers.rsi as isize),
        77 => ftruncate_fd(registers.rdi as usize, registers.rsi as isize),
        79 => getcwd(registers.rdi as usize, registers.rsi as usize),
        80 => chdir(registers.rdi as usize),
        83 => mkdir(registers.rdi as usize),
        84 => rmdir(registers.rdi as usize),
        87 => unlink(registers.rdi as usize),
        89 => readlink(
            registers.rdi as usize,
            registers.rsi as usize,
            registers.rdx as usize,
        ),
        96 => gettimeofday(registers.rdi as usize, registers.rsi as usize),
        102 | 104 | 107 | 108 => 0,
        110 => process::parent_pid() as isize,
        131 => sigaltstack(registers.rsi as usize),
        158 => arch_prctl(registers.rdi, registers.rsi),
        162 => sync_disk(),
        201 => time_syscall(registers.rdi as usize),
        218 => process::set_tid_address(registers.rdi) as isize,
        228 => clock_gettime(registers.rdi as usize, registers.rsi as usize),
        257 => openat(
            registers.rsi as usize,
            registers.rdx as usize,
            registers.r10 as usize,
        ),
        262 => newfstatat(registers.rsi as usize, registers.rdx as usize),
        318 => getrandom(registers.rdi as usize, registers.rsi as usize),
        _ => ENOSYS,
    };

    registers.rax = result as u64;
    0
}

fn enter_user(registers: &mut Registers, entry: u64, stack: u64) {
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
}

fn execve(registers: &mut Registers) -> u64 {
    let Some(path) = user_string(registers.rdi as usize, MAX_PATH) else {
        registers.rax = EFAULT as u64;
        return 0;
    };
    let Some(argv) = user_args(registers.rsi as usize, &path) else {
        registers.rax = EFAULT as u64;
        return 0;
    };
    match process::exec_args(&path, &argv) {
        Ok((entry, stack)) => {
            enter_user(registers, entry, stack);
            0
        }
        Err(()) => {
            registers.rax = ENOEXEC as u64;
            0
        }
    }
}

fn user_args(pointer: usize, path: &str) -> Option<Vec<String>> {
    if pointer == 0 {
        return Some(vec![String::from(path)]);
    }
    let mut args = Vec::new();
    for index in 0..64usize {
        let address = pointer.checked_add(index * 8)?;
        if !mapped(address, 8) {
            return None;
        }
        let value = copy_from_user(address, 8)?;
        let argument = u64::from_le_bytes(value.as_slice().try_into().ok()?);
        if argument == 0 {
            break;
        }
        let text = user_string(argument as usize, 4096)?;
        args.push(text);
    }
    Some(args)
}

fn mmap(registers: &Registers) -> isize {
    let flags = registers.r10;
    if flags & 0x20 == 0 && registers.r8 as isize != -1 {
        return user::ENODEV;
    }
    process::with_memory(|root, memory| {
        user::mmap(
            root,
            memory,
            registers.rdi,
            registers.rsi,
            registers.rdx,
            flags,
        )
    })
    .unwrap_or(user::ENOMEM)
}

fn mprotect(registers: &Registers) -> isize {
    process::with_memory(|root, memory| {
        user::mprotect(root, memory, registers.rdi, registers.rsi, registers.rdx)
    })
    .unwrap_or(user::ENOMEM)
}

fn munmap(registers: &Registers) -> isize {
    process::with_memory(|root, memory| user::munmap(root, memory, registers.rdi, registers.rsi))
        .unwrap_or(user::ENOMEM)
}

fn mremap(registers: &Registers) -> isize {
    process::with_memory(|root, memory| {
        user::mremap(
            root,
            memory,
            registers.rdi,
            registers.rsi,
            registers.rdx,
            registers.r10,
            registers.r8,
        )
    })
    .unwrap_or(user::ENOMEM)
}

fn brk(registers: &Registers) -> isize {
    process::with_memory(|root, memory| user::brk(root, memory, registers.rdi) as isize)
        .unwrap_or(user::ENOMEM)
}

fn arch_prctl(code: u64, address: u64) -> isize {
    match code {
        ARCH_SET_FS => {
            process::set_fs_base(address);
            0
        }
        ARCH_SET_GS => {
            process::set_gs_base(address);
            0
        }
        ARCH_GET_FS => {
            let value = process::fs_base().to_le_bytes();
            if !copy_to_user(address as usize, &value) {
                return EFAULT;
            }
            0
        }
        ARCH_GET_GS => {
            let value = process::gs_base().to_le_bytes();
            if !copy_to_user(address as usize, &value) {
                return EFAULT;
            }
            0
        }
        _ => EINVAL,
    }
}

fn linux_lseek(fd: usize, offset: isize, whence: usize) -> isize {
    if fd < 3 {
        return ESPIPE;
    }
    lseek(fd, offset, whence)
}

fn fcntl(fd: usize) -> isize {
    if fd < 3 || fd_node(fd).is_some() {
        0
    } else {
        EBADF
    }
}

fn fd_node(fd: usize) -> Option<vfs::NodeRef> {
    process::with_files(|files| {
        files
            .descriptors
            .get(fd)
            .and_then(|slot| slot.as_ref())
            .map(|entry| entry.node.clone())
    })
    .flatten()
}

fn getrandom(pointer: usize, count: usize) -> isize {
    if count == 0 {
        return 0;
    }
    let want = count.min(MAX_IO);
    let mut bytes = vec![0u8; want];
    random::fill(&mut bytes);
    if !copy_to_user(pointer, &bytes) {
        return EFAULT;
    }
    want as isize
}

fn rt_sigaction(old: usize) -> isize {
    if old != 0 && !copy_to_user(old, &[0u8; 32]) {
        return EFAULT;
    }
    0
}

fn rt_sigprocmask(old: usize) -> isize {
    if old != 0 && !copy_to_user(old, &[0u8; 8]) {
        return EFAULT;
    }
    0
}

fn sigaltstack(old: usize) -> isize {
    if old != 0 && !copy_to_user(old, &[0u8; 24]) {
        return EFAULT;
    }
    0
}

fn nanosleep(registers: &mut Registers) -> u64 {
    let Some(bytes) = copy_from_user(registers.rdi as usize, 16) else {
        registers.rax = EFAULT as u64;
        return 0;
    };
    let seconds = i64::from_le_bytes(bytes[0..8].try_into().unwrap());
    let nanoseconds = i64::from_le_bytes(bytes[8..16].try_into().unwrap());
    if seconds < 0 || !(0..1_000_000_000).contains(&nanoseconds) {
        registers.rax = EINVAL as u64;
        return 0;
    }
    let remaining = registers.rsi as usize;
    if remaining != 0 && !copy_to_user(remaining, &[0u8; 16]) {
        registers.rax = EFAULT as u64;
        return 0;
    }
    let milliseconds = (seconds as u64)
        .saturating_mul(1000)
        .saturating_add(nanoseconds as u64 / 1_000_000);
    process::block_wake(registers, timer::ticks_for_ms(milliseconds), 0)
}

fn stat_path(pointer: usize, buffer: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    let node = match fs.resolve(&cwd, &path) {
        Ok(node) => node,
        Err(error) => return errno(error),
    };
    fill_node_stat(&node, buffer)
}

fn newfstatat(path_pointer: usize, buffer: usize) -> isize {
    let Some(path) = user_string(path_pointer, MAX_PATH) else {
        return EFAULT;
    };
    if path.is_empty() {
        return ENOENT;
    }
    stat_path_string(&path, buffer)
}

fn stat_path_string(path: &str, buffer: usize) -> isize {
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    let node = match fs.resolve(&cwd, path) {
        Ok(node) => node,
        Err(error) => return errno(error),
    };
    fill_node_stat(&node, buffer)
}

fn fstat(fd: usize, buffer: usize) -> isize {
    if fd < 3 {
        return fill_stat(buffer, Kind::File, 0, true);
    }
    let Some(node) = fd_node(fd) else {
        return EBADF;
    };
    fill_node_stat(&node, buffer)
}

fn fill_node_stat(node: &vfs::NodeRef, buffer: usize) -> isize {
    let guard = node.lock();
    let kind = guard.kind();
    let size = guard.size() as u64;
    drop(guard);
    fill_stat(buffer, kind, size, false)
}

fn fill_stat(buffer: usize, kind: Kind, size: u64, tty: bool) -> isize {
    let mut out = [0u8; 144];
    let mode: u32 = if tty {
        0o020620
    } else if kind == Kind::Dir {
        0o040755
    } else {
        0o100644
    };
    out[8..16].copy_from_slice(&1u64.to_le_bytes());
    out[16..24].copy_from_slice(&1u64.to_le_bytes());
    out[24..28].copy_from_slice(&mode.to_le_bytes());
    out[28..32].copy_from_slice(&0u32.to_le_bytes());
    out[32..36].copy_from_slice(&0u32.to_le_bytes());
    out[48..56].copy_from_slice(&size.to_le_bytes());
    out[56..64].copy_from_slice(&4096u64.to_le_bytes());
    out[64..72].copy_from_slice(&size.div_ceil(512).to_le_bytes());
    if !copy_to_user(buffer, &out) {
        return EFAULT;
    }
    0
}

fn access(pointer: usize) -> isize {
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
        Ok(_) => 0,
        Err(error) => errno(error),
    }
}

fn readlink(pointer: usize, buffer: usize, size: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let target = if path == "/proc/self/exe" {
        process::current_exe().unwrap_or_else(|| String::from("/bin/init"))
    } else if path == "/proc/self/cwd" {
        process::with_files(|files| files.cwd.clone()).unwrap_or_else(|| String::from("/"))
    } else {
        return EINVAL;
    };
    let bytes = target.as_bytes();
    let count = bytes.len().min(size);
    if count > 0 && !copy_to_user(buffer, &bytes[..count]) {
        return EFAULT;
    }
    count as isize
}

fn openat(pointer: usize, flags: usize, mode: usize) -> isize {
    open(pointer, flags, mode)
}

fn gettimeofday(value: usize, zone: usize) -> isize {
    let (seconds, microseconds) = unix_time();
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&seconds.to_le_bytes());
    out[8..16].copy_from_slice(&microseconds.to_le_bytes());
    if value != 0 && !copy_to_user(value, &out) {
        return EFAULT;
    }
    if zone != 0 && !copy_to_user(zone, &[0u8; 8]) {
        return EFAULT;
    }
    0
}

fn clock_gettime(clock: usize, pointer: usize) -> isize {
    let (seconds, nanoseconds) = if clock == 0 {
        unix_time()
    } else {
        let milliseconds = timer::uptime_ms();
        (
            (milliseconds / 1000) as i64,
            ((milliseconds % 1000) * 1_000_000) as i64,
        )
    };
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&seconds.to_le_bytes());
    out[8..16].copy_from_slice(&nanoseconds.to_le_bytes());
    if !copy_to_user(pointer, &out) {
        return EFAULT;
    }
    0
}

fn time_syscall(pointer: usize) -> isize {
    let (seconds, _) = unix_time();
    if pointer != 0 && !copy_to_user(pointer, &seconds.to_le_bytes()) {
        return EFAULT;
    }
    seconds as isize
}

fn unix_time() -> (i64, i64) {
    let Some(now) = rtc::now() else {
        let milliseconds = timer::uptime_ms();
        return (
            (milliseconds / 1000) as i64,
            ((milliseconds % 1000) * 1000) as i64,
        );
    };
    let days = days_from_civil(now.year as i64, now.month as i64, now.day as i64);
    let seconds =
        days * 86400 + now.hour as i64 * 3600 + now.minute as i64 * 60 + now.second as i64;
    let microseconds = (timer::uptime_ms() % 1000) as i64 * 1000;
    (seconds, microseconds)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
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

fn read_stdin_linux(registers: &mut Registers, pointer: usize, count: usize) -> u64 {
    if count == 0 {
        registers.rax = 0;
        return 0;
    }
    let Some(key) = console::try_read_key() else {
        registers.rip = registers.rip.wrapping_sub(2);
        registers.rax = 0;
        return process::block_wake(registers, 1, 0);
    };
    let byte = match key {
        0x000d => b'\n',
        0x0008 => 0x7f,
        value if value < 0x100 => value as u8,
        _ => {
            registers.rip = registers.rip.wrapping_sub(2);
            registers.rax = 0;
            return process::block_wake(registers, 1, 0);
        }
    };
    if !copy_to_user(pointer, &[byte]) {
        registers.rax = EFAULT as u64;
        return 0;
    }
    match byte {
        b'\n' => console::write_bytes(b"\n"),
        0x7f => console::write_bytes(b"\x08 \x08"),
        0x20..=0x7e => console::write_bytes(&[byte]),
        _ => {}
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

    let Some((node, path, offset, append)) = process::with_files(|files| {
        let entry = files.descriptors.get(fd)?.as_ref()?;
        if !entry.writable {
            return None;
        }
        Some((
            entry.node.clone(),
            entry.path.clone(),
            entry.offset,
            entry.append,
        ))
    })
    .flatten() else {
        return EBADF;
    };

    let (kind, owned, size) = {
        let guard = node.lock();
        (guard.kind(), guard.owned(), guard.size())
    };
    if kind == Kind::Dir {
        return EISDIR;
    }
    if !owned {
        return 0;
    }
    let start = if append { size } else { offset };
    let Some(fs) = vfs::get() else {
        return EBADF;
    };
    if let Err(error) = fs.persist_write(&path, start as u64, &data) {
        return errno(error);
    }

    let written = {
        let mut guard = node.lock();
        guard.write_at(start, &data)
    };
    process::with_files(|files| {
        if let Some(entry) = files.descriptors.get_mut(fd).and_then(|slot| slot.as_mut()) {
            entry.offset = start + written;
        }
    });
    written as isize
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
    let absolute = fs.normalize(&cwd, &path);

    let node = match fs.resolve(&cwd, &path) {
        Ok(node) => node,
        Err(Error::NotFound) if create => {
            if let Err(error) = fs.create_file(&cwd, &path) {
                return errno(error);
            }
            match fs.resolve(&cwd, &path) {
                Ok(node) => node,
                Err(_) => return ENOENT,
            }
        }
        Err(error) => return errno(error),
    };

    let (kind, owned) = {
        let guard = node.lock();
        (guard.kind(), guard.owned())
    };
    if kind == Kind::Dir {
        if writable || truncate || flags & O_DIRECTORY == 0 && create {
            return EISDIR;
        }
    } else if flags & O_DIRECTORY != 0 {
        return ENOTDIR;
    }

    if truncate && writable && kind == Kind::File && owned {
        if let Err(error) = fs.persist_truncate(&absolute) {
            return errno(error);
        }
        node.lock().truncate();
    }

    process::with_files(|files| {
        for index in 3..files.descriptors.len() {
            if files.descriptors[index].is_none() {
                files.descriptors[index] = Some(process::Fd {
                    node,
                    path: absolute,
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

fn rmdir(pointer: usize) -> isize {
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    match fs.remove_dir(&cwd, &path) {
        Ok(()) => 0,
        Err(error) => errno(error),
    }
}

fn truncate_path(pointer: usize, length: isize) -> isize {
    if length < 0 {
        return EINVAL;
    }
    let Some(path) = user_string(pointer, MAX_PATH) else {
        return EFAULT;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    let Some(cwd) = process::with_files(|files| files.cwd.clone()) else {
        return EINVAL;
    };
    match fs.truncate(&cwd, &path, length as usize) {
        Ok(()) => 0,
        Err(error) => errno(error),
    }
}

fn ftruncate_fd(fd: usize, length: isize) -> isize {
    if length < 0 {
        return EINVAL;
    }
    let Some((node, path)) = process::with_files(|files| {
        let entry = files.descriptors.get(fd)?.as_ref()?;
        if !entry.writable {
            return None;
        }
        Some((entry.node.clone(), entry.path.clone()))
    })
    .flatten() else {
        return EBADF;
    };
    let Some(fs) = vfs::get() else {
        return ENOENT;
    };
    match fs.truncate_node(&node, &path, length as usize) {
        Ok(()) => 0,
        Err(error) => errno(error),
    }
}

fn fsync_fd(fd: usize) -> isize {
    if fd_node(fd).is_none() {
        return EBADF;
    }
    if disk::flush() { 0 } else { EIO }
}

fn sync_disk() -> isize {
    if disk::flush() { 0 } else { EIO }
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
        Error::NotEmpty => ENOTEMPTY,
        Error::Invalid => EINVAL,
        Error::NoSpace => ENOSPC,
        Error::Io => EIO,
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
        if paging::translate_user(page as u64).is_none() {
            return false;
        }
        page += 4096;
    }
    true
}
