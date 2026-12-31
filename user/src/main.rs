#![no_std]
#![no_main]

use core::arch::asm;

const MAX_LINE: usize = 256;
const MAX_PATH: usize = 256;
const CHUNK: usize = 512;

const O_WRITE: usize = 1;
const O_CREAT: usize = 0x40;
const O_TRUNC: usize = 0x200;

const SYS_READ: usize = 0;
const SYS_WRITE: usize = 1;
const SYS_OPEN: usize = 2;
const SYS_CLOSE: usize = 3;
const SYS_GETPID: usize = 39;
const SYS_EXIT: usize = 60;
const SYS_EXEC: usize = 59;
const SYS_UNAME: usize = 63;
const SYS_GETCWD: usize = 79;
const SYS_CHDIR: usize = 80;
const SYS_MKDIR: usize = 83;
const SYS_RMDIR: usize = 84;
const SYS_UNLINK: usize = 87;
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
const MAX_ARGS: usize = 32;

#[derive(Clone, Copy)]
struct Arg {
    start: usize,
    len: usize,
}

fn tokenize(input: &str, storage: &mut [u8], args: &mut [Arg; MAX_ARGS]) -> usize {
    let bytes = input.as_bytes();
    let capacity = storage.len().saturating_sub(1);
    let mut index = 0usize;
    let mut out = 0usize;
    let mut count = 0usize;

    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || count >= MAX_ARGS {
            break;
        }
        let start = out;
        let mut quote = 0u8;
        while index < bytes.len() {
            let byte = bytes[index];
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                    index += 1;
                    continue;
                }
                if byte == b'\\' && quote == b'"' && index + 1 < bytes.len() {
                    index += 1;
                    if out < capacity {
                        storage[out] = bytes[index];
                        out += 1;
                    }
                    index += 1;
                    continue;
                }
                if out < capacity {
                    storage[out] = byte;
                    out += 1;
                }
                index += 1;
                continue;
            }
            if byte == b'\'' || byte == b'"' {
                quote = byte;
                index += 1;
                continue;
            }
            if byte == b'\\' && index + 1 < bytes.len() {
                index += 1;
                if out < capacity {
                    storage[out] = bytes[index];
                    out += 1;
                }
                index += 1;
                continue;
            }
            if byte.is_ascii_whitespace() {
                break;
            }
            if out < capacity {
                storage[out] = byte;
                out += 1;
            }
            index += 1;
        }
        args[count] = Arg {
            start,
            len: out - start,
        };
        count += 1;
        if out < storage.len() {
            storage[out] = 0;
            out += 1;
        }
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
    }
    count
}

const NEOFETCH_ART: &str = r#"
 _____   _   _  ____  _____
|__  /  | | | |/ ___|| ____|
  / /   | | | |\___ \|  _|
 / /_   | |_| | ___) | |___
/____|   \___/ |____/|_____|
"#;

fn syscall1(number: usize, first: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") number as isize => result,
            in("rdi") first,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

fn syscall2(number: usize, first: usize, second: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") number as isize => result,
            in("rdi") first,
            in("rsi") second,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

fn syscall3(number: usize, first: usize, second: usize, third: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "int 0x80",
            inlateout("rax") number as isize => result,
            in("rdi") first,
            in("rsi") second,
            in("rdx") third,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

fn write(fd: usize, data: &[u8]) {
    let mut done = 0;
    while done < data.len() {
        let count = syscall3(
            SYS_WRITE,
            fd,
            data[done..].as_ptr() as usize,
            data.len() - done,
        );
        if count <= 0 {
            return;
        }
        done += count as usize;
    }
}

fn puts(text: &str) {
    write(1, text.as_bytes());
}

fn open(path: &[u8], flags: usize) -> isize {
    syscall3(SYS_OPEN, path.as_ptr() as usize, flags, 0o644)
}

fn read(fd: usize, buffer: &mut [u8]) -> isize {
    syscall3(SYS_READ, fd, buffer.as_mut_ptr() as usize, buffer.len())
}

fn close(fd: usize) {
    syscall1(SYS_CLOSE, fd);
}

fn cwd(buffer: &mut [u8]) -> usize {
    let result = syscall2(SYS_GETCWD, buffer.as_mut_ptr() as usize, buffer.len());
    if result <= 0 {
        buffer[0] = b'/';
        return 1;
    }
    let mut end = result as usize - 1;
    if end > buffer.len() {
        end = buffer.len();
    }
    end
}

fn print_uint(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut count = 0;
    if value == 0 {
        puts("0");
        return;
    }
    while value > 0 {
        digits[count] = b'0' + (value % 10) as u8;
        value /= 10;
        count += 1;
    }
    while count > 0 {
        count -= 1;
        write(1, &digits[count..count + 1]);
    }
}

fn read_line(buffer: &mut [u8]) -> usize {
    let mut len = 0;
    let mut byte = [0u8; 1];
    loop {
        let result = read(0, &mut byte);
        if result <= 0 {
            continue;
        }
        match byte[0] {
            b'\n' | b'\r' => {
                puts("\n");
                return len;
            }
            0x7f | 0x08 => {
                if len > 0 {
                    len -= 1;
                    puts("\x08 \x08");
                }
            }
            byte if (0x20..0x7f).contains(&byte) && len < buffer.len() => {
                buffer[len] = byte;
                len += 1;
                write(1, &[byte]);
            }
            _ => {}
        }
    }
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split_whitespace()
}

fn rest_after<'a>(line: &'a str, command: &str) -> &'a str {
    match line.strip_prefix(command) {
        Some(rest) => rest.trim_start(),
        None => "",
    }
}

fn prepare<'a>(buffer: &'a mut [u8], text: &str) -> &'a [u8] {
    let bytes = text.as_bytes();
    let len = bytes.len().min(buffer.len() - 1);
    buffer[..len].copy_from_slice(&bytes[..len]);
    buffer[len] = 0;
    &buffer[..len + 1]
}

fn cat(path: &[u8]) {
    let fd = open(path, 0);
    if fd < 0 {
        puts("cat: cannot open file\n");
        return;
    }
    let mut buffer = [0u8; CHUNK];
    loop {
        let count = read(fd as usize, &mut buffer);
        if count <= 0 {
            break;
        }
        write(1, &buffer[..count as usize]);
    }
    close(fd as usize);
}

fn run(line: &str) -> bool {
    let mut parts = words(line);
    let command = parts.next().unwrap_or("");
    let mut path_buffer = [0u8; MAX_PATH];

    match command {
        "" => {}
        "help" => {
            puts("help              show this text\n");
            puts("echo <text>       print text back\n");
            puts("neofetch          show system information\n");
            puts("uname             system name and version\n");
            puts("pid               print the process id\n");
            puts("ppid              print the parent process id\n");
            puts("ps                list processes\n");
            puts("uptime            time since boot\n");
            puts("sleep <seconds>   wait for a while\n");
            puts("run <path> [&]    run another program\n");
            puts("python [args]     run python\n");
            puts("wait [pid]        wait for a child to exit\n");
            puts("exec <path>       replace this shell with a program\n");
            puts("date              read the hardware clock\n");
            puts("pwd               print the working directory\n");
            puts("ls [path]         list a directory\n");
            puts("cd [path]         change directory\n");
            puts("mkdir <path>      make a directory\n");
            puts("rmdir <path>      remove an empty directory\n");
            puts("touch <path>      create an empty file\n");
            puts("write <path> <t>  write text to a file\n");
            puts("cat <path>        print a file\n");
            puts("rm <path>         remove a file or empty directory\n");
            puts("clear             clear the screen\n");
            puts("reboot            reset the machine\n");
            puts("shutdown          power the machine off\n");
            puts("exit              leave the user shell\n");
        }
        "echo" => {
            puts(rest_after(line, "echo"));
            puts("\n");
        }
        "neofetch" => {
            puts(NEOFETCH_ART);
            puts("\n");
            puts("        user@zuse\n");
            puts("        OS: Zuse 0.1.1\n");
            puts("        Kernel: zuse\n");
            puts("        Shell: zuse-shell\n");
            puts("        Terminal: framebuffer\n");
            let total = syscall1(SYS_UPTIME, 0) as u64 / 1000;
            puts("        Uptime: ");
            print_uint(total / 3600);
            puts(":");
            let minutes = total % 3600 / 60;
            if minutes < 10 {
                puts("0");
            }
            print_uint(minutes);
            puts(":");
            let seconds = total % 60;
            if seconds < 10 {
                puts("0");
            }
            print_uint(seconds);
            puts("\n");
        }
        "uname" => {
            let mut buffer = [0u8; 390];
            if syscall1(SYS_UNAME, buffer.as_mut_ptr() as usize) == 0 {
                let mut first = true;
                for field in buffer.chunks(65) {
                    let end = field
                        .iter()
                        .position(|&byte| byte == 0)
                        .unwrap_or(field.len());
                    if end == 0 {
                        continue;
                    }
                    if !first {
                        puts(" ");
                    }
                    first = false;
                    if let Ok(text) = core::str::from_utf8(&field[..end]) {
                        puts(text);
                    }
                }
                puts("\n");
            }
        }
        "pid" => {
            puts("pid ");
            print_uint(syscall1(SYS_GETPID, 0) as u64);
            puts("\n");
        }
        "ppid" => {
            puts("ppid ");
            print_uint(syscall1(SYS_GETPPID, 0) as u64);
            puts("\n");
        }
        "ps" => {
            let mut buffer = [0u8; 1024];
            let count = syscall2(SYS_PS, buffer.as_mut_ptr() as usize, buffer.len());
            if count > 0 {
                write(1, &buffer[..count as usize]);
            }
        }
        "sleep" => {
            let seconds = parts.next().unwrap_or("1").parse::<u64>().unwrap_or(1);
            syscall1(SYS_SLEEP, seconds.saturating_mul(1000) as usize);
        }
        "exec" => {
            let Some(text) = parts.next() else {
                puts("usage: exec <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            if syscall1(SYS_EXEC, path.as_ptr() as usize) < 0 {
                puts("exec: cannot load ");
                puts(text);
                puts("\n");
            }
        }
        "run" => {
            let Some(text) = parts.next() else {
                puts("usage: run <path> [&]\n");
                return true;
            };
            let background = matches!(parts.next(), Some("&"));
            let path = prepare(&mut path_buffer, text);
            let pid = syscall1(SYS_SPAWN, path.as_ptr() as usize);
            if pid < 0 {
                puts("run: cannot load ");
                puts(text);
                puts("\n");
            } else if background {
                puts("started pid ");
                print_uint(pid as u64);
                puts("\n");
            } else {
                let code = syscall1(SYS_WAIT, pid as usize);
                puts("exit status ");
                print_uint(code as u64);
                puts("\n");
            }
        }
        "python" => {
            let mut storage = [0u8; MAX_LINE];
            let mut argv = [Arg { start: 0, len: 0 }; MAX_ARGS];
            let count = tokenize(line, &mut storage, &mut argv);
            let mut used = count;
            let mut background = false;
            if used > 0 {
                let last = argv[used - 1];
                if last.len == 1 && storage[last.start] == b'&' {
                    background = true;
                    used -= 1;
                }
            }
            if used == 0 {
                return true;
            }
            let mut pointers = [0usize; MAX_ARGS + 1];
            for index in 0..used {
                pointers[index] = storage.as_ptr() as usize + argv[index].start;
            }
            pointers[used] = 0;
            let path = prepare(&mut path_buffer, "/bin/python");
            let pid = syscall3(
                SYS_SPAWN_ARGS,
                path.as_ptr() as usize,
                pointers.as_ptr() as usize,
                0,
            );
            if pid < 0 {
                puts("python: cannot load /bin/python\n");
            } else if background {
                puts("started pid ");
                print_uint(pid as u64);
                puts("\n");
            } else {
                let code = syscall1(SYS_WAIT, pid as usize);
                puts("exit status ");
                print_uint(code as u64);
                puts("\n");
            }
        }
        "wait" => {
            let target = parts.next().unwrap_or("0").parse::<isize>().unwrap_or(0);
            let code = syscall1(SYS_WAIT, target as usize);
            if code < 0 {
                puts("wait: no child\n");
            } else {
                puts("exit status ");
                print_uint(code as u64);
                puts("\n");
            }
        }
        "uptime" => {
            let total = syscall1(SYS_UPTIME, 0) as u64 / 1000;
            puts("up ");
            print_uint(total / 3600);
            puts(":");
            let minutes = total % 3600 / 60;
            if minutes < 10 {
                puts("0");
            }
            print_uint(minutes);
            puts(":");
            let seconds = total % 60;
            if seconds < 10 {
                puts("0");
            }
            print_uint(seconds);
            puts("\n");
        }
        "date" => {
            let mut buffer = [0u8; 64];
            let count = syscall2(SYS_DATE, buffer.as_mut_ptr() as usize, buffer.len());
            if count > 0 {
                write(1, &buffer[..count as usize]);
            } else {
                puts("date: clock unavailable\n");
            }
        }
        "pwd" => {
            let mut buffer = [0u8; MAX_PATH];
            let end = cwd(&mut buffer);
            write(1, &buffer[..end]);
            puts("\n");
        }
        "ls" => {
            let text = parts.next().unwrap_or(".");
            let path = prepare(&mut path_buffer, text);
            let mut buffer = [0u8; 1024];
            let count = syscall3(
                SYS_LIST,
                path.as_ptr() as usize,
                buffer.as_mut_ptr() as usize,
                buffer.len(),
            );
            if count < 0 {
                puts("ls: ");
                puts(text);
                puts(": no such directory\n");
            } else {
                write(1, &buffer[..count as usize]);
            }
        }
        "cd" => {
            let text = parts.next().unwrap_or("/");
            let path = prepare(&mut path_buffer, text);
            if syscall1(SYS_CHDIR, path.as_ptr() as usize) < 0 {
                puts("cd: ");
                puts(text);
                puts(": not a directory\n");
            }
        }
        "mkdir" => {
            let Some(text) = parts.next() else {
                puts("usage: mkdir <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            if syscall1(SYS_MKDIR, path.as_ptr() as usize) < 0 {
                puts("mkdir: cannot create ");
                puts(text);
                puts("\n");
            }
        }
        "touch" => {
            let Some(text) = parts.next() else {
                puts("usage: touch <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            let fd = open(path, O_CREAT);
            if fd >= 0 {
                close(fd as usize);
            }
        }
        "write" => {
            let rest = rest_after(line, "write");
            let mut split = rest.splitn(2, char::is_whitespace);
            let text = split.next().unwrap_or("");
            let body = split.next().unwrap_or("");
            if text.is_empty() {
                puts("usage: write <path> <text>\n");
                return true;
            }
            let path = prepare(&mut path_buffer, text);
            let fd = open(path, O_WRITE | O_CREAT | O_TRUNC);
            if fd < 0 {
                puts("write: cannot open ");
                puts(text);
                puts("\n");
                return true;
            }
            write(fd as usize, body.as_bytes());
            write(fd as usize, b"\n");
            close(fd as usize);
        }
        "cat" => {
            let Some(text) = parts.next() else {
                puts("usage: cat <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            cat(path);
        }
        "rm" => {
            let Some(text) = parts.next() else {
                puts("usage: rm <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            if syscall1(SYS_UNLINK, path.as_ptr() as usize) < 0 {
                puts("rm: cannot remove ");
                puts(text);
                puts("\n");
            }
        }
        "rmdir" => {
            let Some(text) = parts.next() else {
                puts("usage: rmdir <path>\n");
                return true;
            };
            let path = prepare(&mut path_buffer, text);
            if syscall1(SYS_RMDIR, path.as_ptr() as usize) < 0 {
                puts("rmdir: cannot remove ");
                puts(text);
                puts("\n");
            }
        }
        "clear" => {
            syscall1(SYS_CLEAR, 0);
        }
        "reboot" => {
            puts("restarting\n");
            syscall1(SYS_REBOOT, 0);
        }
        "shutdown" => {
            puts("powering off\n");
            syscall1(SYS_HALT, 0);
        }
        "exit" => return false,
        other => {
            puts(other);
            puts(": command not found\n");
        }
    }

    true
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    puts("\nzuse user shell\n");
    puts("type help for a list of commands\n\n");

    let mut buffer = [0u8; MAX_LINE];
    let mut path = [0u8; MAX_PATH];

    loop {
        puts("zuse:");
        let end = cwd(&mut path);
        write(1, &path[..end]);
        puts("> ");

        let len = read_line(&mut buffer);
        let line = match core::str::from_utf8(&buffer[..len]) {
            Ok(line) => line,
            Err(_) => continue,
        };
        if !run(line) {
            break;
        }
    }

    syscall1(SYS_EXIT, 0);
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    puts("user panic\n");
    syscall1(SYS_EXIT, 1);
    loop {
        core::hint::spin_loop();
    }
}
