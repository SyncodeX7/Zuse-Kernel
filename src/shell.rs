use alloc::string::String;

use crate::arch::x86_64::{cpu, rtc, timer};
use crate::mem;
use crate::vfs::{Error, FileSystem, Kind};

const ADITYA_ASCII: &str = r#"
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%%#***#####%%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%****##%%%%%%%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%***#%%%%%%%%%%%%%%%%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%***%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%*+*%%%%%**%%###%%%%%%%%%%%%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#+*#%%%%****#%%%%%%@%%%%%%%%%%%%%%%%%%#@@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*+#%%%%#**#%%%%@@@@@@@@@@@@@@%%%%%%%%%%%#%@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#=*#####*%%%%%@@@@@@@@@@@@@@@@@@@@%%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%++##***%##%%%@@@@@@@@%#@@@@@@@@@@@@@@@%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#=**+*###%%%%#%%%%%#*%%#*%@%%@@@%%@@@@@@@@%%%%%%#%@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@@%+-=+*##%%%%#***##*********%%**%%*#%@@%@@@@@@@@@%%##@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@@@#:=*#%%%@####%%%%#*=+++++++*******+*%%##@@%@@@@@%%%%#%@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@@@*:=*#%@@@@%*%%%%%%%%%%%*+++++++++++++++++*#%%%@@@@@%%%%#%@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@@@#-+*%@@@@@@#****+----=*#%@%*+++++++++++++++++###@@@@@@%%@%#%@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@@%==#%@@@@@@@@***+==--==+******=+++++*#%@@@@@@%#*#%%#@@@@@@%%%#@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@@#:*%@@@@@@@@@%*+++**=*=%%#+****==++++*%%%%%%%%%%@%###%@@@@@@%@%%@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@@==%@@@@@@%##%@*+==--  **%%==+=**===+*######***+++*%%%%%@@@@@%%@%%@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@%=*%@%%@@@@*%#%%+=:::::::==:.:====-==+####*#%%%#****##%#%@@@@@%%%%%@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@%+*%%%%%@@@*#*#%#:::::::::--==---:--==****+:+%%@%%%%#####%@@@@@%%@%#@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@*+%%%%%@@@%**#%#=.::::::::::--::::--=+**+*+==#%#=:*%#####%@@@@@%%@%%@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@%=%%%%%@@@@@**%#*:.:::::::::::::::---=+**++************##%@@@@@%%@%%@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@=*%%%%@@@@@@%*#%#:.::::::::::::::::--==**+++++++++++****#%@@@@%%%@#@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@*+%%%%@@@@@@@@=-=*...:::::::::-:-======*+**++++++++++****%@%#%%%%%%%@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@+#%%%@@@@@@@@@%:-=...::::::::::=+**+**##***++++++++++***#%%%%@%%%%#@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@%+%%%@@@@@@@@@@@@@@...::::::::::::-=****##*++++++++++***##%%%%%%%@#@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@**%%@%@@%@@@@%@@@@@:..::::::::::::--====++++++++++++**####%%%%%%@#%@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@*#%%%%@%%@@@%%@@@@@-..::::=----==-=====++++++++++++**##*%%%%%%%%%%@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@=#%%%@%%%@@%%%%@@@@%..::::::-=======+****+++++*+++**##*###%%%%@%#%@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@-#%%@@%%%@@%%%%@@@@@*..:::::::...:=++********+**++*##*%##%%%%%%#*@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@-*%%@%%%%%%%%%%@@@@@@*..::::::-------==++**+++++**##*%@@@%%%@%%*%@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@=+%%%%%%%%%%%%%@@@@@@@%..:::::-+******+++++++++*###*%@@%%%%%@@##@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@*=%%%%%%%%%%%%%@@@@%%@@%-.::::::-===+++=+++++*###*%@@@%%%%%@@%*@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@%:#%%%%%%%%%%%%%@@%%%%@@*-:::::::---====+++*##*#%@@@@%%%%%@@%*%@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@:*%%%%%%%%%%%%%%@@%%%@@*=+=:::-----===+**##%%%%%@@%%%%%@@@%%*#@@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@==%%%%%%%%%%%%%%%@%%%%@#-=***=---===**#%%%%%%%%@@@%%%%@@@%%@%*%@@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@#:#%%%%%%%%%%%%%%@@%%%@%-=+**##%%%%%%%%%%###%%%@%%%%@@@%%@@@%#*%@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@==#%%%%%%%##%%%%%@@%%@@=-=+***#%%%%%##*###%@@%%%%%@@%%%@@@@%%*%@@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@%--**%%%%%%###%%%@@%@@@*::-+**********##%@@%%%%%@@@%@@@@@%%%***%@@@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@%=-***#%%%####%@@@@@@@%::--+*********%@%%%%%%@@@@%%%%%%%%%%@@%%*%@@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@@@@*:=***#%%###%%@@@@%%#=----=******#%%#%%%%%@@@@%@@%%%@@@@@@@%@%*%@@@@@@@@@@@@@@@@@@@
@@@@@@@@@@@@@@%*=::--+***#%##%%@@@#*%@#:----===+*#*#%%%%%@@@@%@%%%@@@@@@@@%%%@%%#**%@@@@@@@@@@@@@@@@
@@@@@@@@@@@%=::::::+#+=+*##%%%%%@**%%#%-=---==***#%%%%%@@@@@@%%%%@@@@@@@@%%%%%@@@%%%**%@@@@@@@@@@@@@
@@@@@@@@@@=:-+**--***#%#++**#%%%#*##**#===-==+*#%%%%@@@@@@%%%%%%@@@%%@@@@@%%%%%%@@@@%%#*%@@@@@@@@@@@
@@@@@@@@%=:=*********%%%%%*#*##%%*#*==+==+=+*##%%%@@@%@@%%%%%%%@@%%%@@@@%%%%%@@%@%%%%@@%%##%@@@@@@@@
@@@@@@@%-:=*********%%%##%%*#####%#+=====*####%%@@%%%@%%%%%%%@%%%@@@@@%%%%%%%%%%%%%%%%%%#%%%*%@@@@@@
@@@@@@@=-++**#%%#**#%%%##%%=*%%%###%*+*##%%#+#@@%%%%%%%%%%%%%%%%@@@%@%%%%%%%%%%%%%%%%%%%%*#%%%*%@@@@
@@@@@@*:#***#%%%%###%%%###%=*%%@@%%#*%%%@%#=*%%%%%%%%%%%%%%%@@%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%*%@@
@@@@@%:*%###%%#%%####%%###+=#%%%%%%%%%%%%%+*%%%%%%%%%%%%%%%%%%%%%@@%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%#%@
@@@%*=*#%###%###%####%%###==%%###%%%%%%%%*=#@%@%%%%%%%%%%%%%%%@%%@%%%%%%%%%%%%%%%%%%%%%%%%%%%%%@%%#%
@#==++#%%%######%%####%%##=*%#%%####%%%%*=*%%%%%%%%%%%%%%%%%@%%%@%%%%%%%%%@%%%%%%%%%%%%%%%%%%%%@@%%#
-=*%%##%%%######%%#######+=#%##%%%######=*%%%%%%%%%%%%%%%%@%%%%%%%%%%%%%%@%%%%%%%%@%%%%%%%%%%%%%%%%%
=*%%%##%%%######%%#######=+%%####%#####=+%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%@@%%%%%%%%%%%%%%%%%%%%%%%%%%
"#;

const MAX_LINE: usize = 256;

const NEOFETCH_ART: &str = r#"
 _____   _   _  ____  _____
|__  /  | | | |/ ___|| ____|
  / /   | | | |\___ \|  _|
 / /_   | |_| | ___) | |___
/____|   \___/ |____/|_____|
"#;

pub fn run(fs: &FileSystem) -> ! {
    println!();
    println!("For a list of commands, please use help");
    println!();

    let mut cwd = String::from("/");
    let mut buffer = [0u8; MAX_LINE];

    loop {
        print!("zuse:{}> ", cwd);
        if let Some(line) = read_line(&mut buffer) {
            execute(fs, &mut cwd, line);
        }
    }
}

fn read_line(buffer: &mut [u8]) -> Option<&str> {
    let mut len = 0usize;

    loop {
        let key = crate::console::read_key();
        match key {
            0x000d | 0x000a => {
                println!();
                return core::str::from_utf8(&buffer[..len]).ok();
            }
            0x0008 | 0x007f => {
                if len > 0 {
                    len -= 1;
                    print!("\u{8} \u{8}");
                }
            }
            other if (0x20..0x7f).contains(&other) && len < buffer.len() => {
                buffer[len] = other as u8;
                len += 1;
                print!("{}", other as u8 as char);
            }
            _ => {}
        }
    }
}

fn execute(fs: &FileSystem, cwd: &mut String, line: &str) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }

    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or("");

    match command {
        "help" => {
            println!("help              show this text");
            println!("echo <text>       print text back");
            println!("neofetch          you know, the most important command in UNIX");
            println!("uname             system name and version");
            println!("cpu               processor vendor and model");
            println!("mem               heap and firmware memory report");
            println!("uptime            time since the timer started");
            println!("date              read the hardware clock");
            println!("sleep <seconds>   wait for a while");
            println!("init              run the user space init");
            println!("run <path>        run a user program");
            println!("ps                list processes");
            println!("pwd               print the working directory");
            println!("ls [path]         list a directory");
            println!("cd [path]         change directory");
            println!("mkdir <path>      make a directory");
            println!("touch <path>      create an empty file");
            println!("write <path> <t>  write text to a file");
            println!("cat <path>        print a file");
            println!("rm <path>         remove a file or empty directory");
            println!("clear             clear the screen");
            println!("reboot            reset the machine");
            println!("shutdown          power the machine off");
            println!("halt              stop the cpu");
            println!("panic             crash on purpose");
            println!("python            launch rustpython REPL. (This is barely functional. Takes ages to load)")
        }
        "echo" => {
            let rest = line.strip_prefix("echo").unwrap_or("").trim_start();
            println!("{}", rest);
        }
        "neofetch" => {
            println!("{}", NEOFETCH_ART);
            println!();
            println!("        user@zuse");
            println!("        OS: Zuse 0.1.1");
            println!("        Kernel: zuse");
            println!("        Shell: zuse-shell");
            println!("        Terminal: framebuffer");
            println!("        Announcement: Networking coming soon")
            let total = timer::uptime_ms() / 1000;
            println!(
                "        Uptime: {}:{:02}:{:02}",
                total / 3600,
                total % 3600 / 60,
                total % 60
            );
        }
        "uname" => println!("Zuse zuse 0.1.1 x86_64"),
        "cpu" => {
            let vendor_bytes = cpu::vendor();
            let vendor = core::str::from_utf8(&vendor_bytes).unwrap_or("unknown");
            let brand_bytes = cpu::brand();
            let end = brand_bytes
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(brand_bytes.len());
            let brand = core::str::from_utf8(&brand_bytes[..end])
                .unwrap_or("")
                .trim();
            if brand.is_empty() {
                println!("cpu: {}", vendor);
            } else {
                println!("cpu: {} {}", vendor, brand);
            }
        }
        "mem" => mem::report(),
        "ps" => print!("{}", crate::process::listing()),
        "uptime" => {
            let total = timer::uptime_ms() / 1000;
            let hours = total / 3600;
            let minutes = total % 3600 / 60;
            let seconds = total % 60;
            println!("up {}:{:02}:{:02}", hours, minutes, seconds);
        }
        "date" => match rtc::now() {
            Some(now) => println!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                now.year, now.month, now.day, now.hour, now.minute, now.second
            ),
            None => println!("date: clock unavailable"),
        },
        "sleep" => {
            let seconds = words.next().unwrap_or("1").parse::<u64>().unwrap_or(1);
            timer::sleep_ms(seconds.saturating_mul(1000));
        }
        "init" => {
            println!("starting user init");
            match crate::process::run_path("/bin/init") {
                Ok(code) => println!("init exited with status {}", code),
                Err(()) => println!("could not load the init program"),
            }
        }
        "run" => {
            let path = words.next().unwrap_or("");
            if path.is_empty() {
                println!("usage: run <path>");
                return;
            }
            match crate::process::run_path(path) {
                Ok(code) => println!("{} exited with status {}", path, code),
                Err(()) => println!("run: {}: could not load the program", path),
            }
        }
        "pwd" => println!("{}", cwd),
        "ls" => {
            let path = words.next().unwrap_or(".");
            match fs.list(cwd, path) {
                Ok(entries) => {
                    let mut first = true;
                    for (name, kind) in entries {
                        if !first {
                            print!("  ");
                        }
                        first = false;
                        if kind == Kind::Dir {
                            print!("{}/", name);
                        } else {
                            print!("{}", name);
                        }
                    }
                    if !first {
                        println!();
                    }
                }
                Err(error) => println!("ls: {}: {}", path, error.message()),
            }
        }
        "cd" => {
            let path = words.next().unwrap_or("/");
            match fs.resolve(cwd, path) {
                Ok(node) => {
                    if node.lock().kind() == Kind::Dir {
                        *cwd = fs.normalize(cwd, path);
                    } else {
                        println!("cd: {}: {}", path, Error::NotDir.message());
                    }
                }
                Err(error) => println!("cd: {}: {}", path, error.message()),
            }
        }
        "mkdir" => {
            let Some(path) = words.next() else {
                println!("usage: mkdir <path>");
                return;
            };
            if let Err(error) = fs.mkdir(cwd, path) {
                println!("mkdir: {}: {}", path, error.message());
            }
        }
        "touch" => {
            let Some(path) = words.next() else {
                println!("usage: touch <path>");
                return;
            };
            match fs.create_file(cwd, path) {
                Ok(()) | Err(Error::Exists) => {}
                Err(error) => println!("touch: {}: {}", path, error.message()),
            }
        }
        "write" => {
            let rest = line.strip_prefix("write").unwrap_or("").trim_start();
            let mut split = rest.splitn(2, char::is_whitespace);
            let path = split.next().unwrap_or("");
            let text = split.next().unwrap_or("");
            if path.is_empty() {
                println!("usage: write <path> <text>");
                return;
            }
            let mut data = String::from(text);
            data.push('\n');
            if let Err(error) = fs.write(cwd, path, data.as_bytes()) {
                println!("write: {}: {}", path, error.message());
            }
        }
        "cat" => {
            let Some(path) = words.next() else {
                println!("usage: cat <path>");
                return;
            };
            match fs.read(cwd, path) {
                Ok(data) => match core::str::from_utf8(&data) {
                    Ok(text) => {
                        print!("{}", text);
                        if !text.ends_with('\n') {
                            println!();
                        }
                    }
                    Err(_) => println!("cat: {}: not text", path),
                },
                Err(error) => println!("cat: {}: {}", path, error.message()),
            }
        }
        "rm" => {
            let Some(path) = words.next() else {
                println!("usage: rm <path>");
                return;
            };
            if let Err(error) = fs.remove(cwd, path) {
                println!("rm: {}: {}", path, error.message());
            }
        }
        "clear" => crate::console::clear(),
        "reboot" => {
            println!("See you in a sec!");
            crate::uefi::reset();
        }
        "shutdown" => {
            println!("Bye!");
            crate::arch::x86_64::shutdown();
        }
        "halt" => {
            println!("I'm stuck!");
            crate::arch::x86_64::halt();
        }
        "panic" => panic!("asked nicely"),
        other => println!("{}: command not found", other),

        "aditya" => {
        println!("{}", ADITYA_ASCII);
        println!()
        println!("Well that's me in a hoodie!")
        }

    }
}
