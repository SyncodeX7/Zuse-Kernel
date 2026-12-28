#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod macros;

mod arch;
mod console;
mod disk;
mod elf;
mod mem;
mod process;
mod random;
mod shell;
mod sync;
mod syscall;
mod uefi;
mod vfs;

use core::panic::PanicInfo;

use uefi::{Handle, Status, SystemTable};

static INIT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/init.elf"));
static HELLO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hello.elf"));
static PROBE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/probe.elf"));
static LINUX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/linux.elf"));

#[global_allocator]
static ALLOCATOR: mem::heap::Heap = mem::heap::Heap::new();

#[unsafe(no_mangle)]
pub extern "efiapi" fn efi_main(image: Handle, st: *mut SystemTable) -> Status {
    uefi::init(image, st);
    arch::x86_64::serial::init();
    uefi::console::clear();
    uefi::disable_watchdog();

    println!("zuse kernel 0.1.1");
    println!("booting on x86_64");
    println!();

    match mem::heap::init() {
        Ok(bytes) => println!("heap: {} KiB at {:#x}", bytes / 1024, mem::heap::base()),
        Err(status) => {
            println!("heap setup failed: {:#x}", status);
            uefi::reset();
        }
    }

    let python = uefi::fs::load_file("EFI\\Zuse\\PYTHON.ELF");
    match python {
        Some(image) => println!("python: {} KiB staged", image.len() / 1024),
        None => println!("python: not staged"),
    }

    match uefi::load_options() {
        Some(cmdline) => println!("cmdline: {}", cmdline),
        None => println!("cmdline: (none)"),
    }

    if mem::map::capture().is_none() {
        println!("memory map unavailable");
    }

    mem::frames::init();

    let graphics = uefi::graphics();

    println!("releasing firmware services");

    if release_boot_services() {
        match graphics {
            Some(info) => console::init_native(info),
            None => console::init_serial(),
        }
        println!();
        println!("zuse kernel 0.1.1");
        println!("firmware services released");
    } else {
        println!("could not leave boot services, staying on firmware console");
    }

    arch::x86_64::init();

    if mem::paging::init() {
        println!("paging: direct map of {} GiB", mem::paging::direct_gib());
    } else {
        println!("paging: could not build page tables");
    }

    mem::kernel_wx::apply();

    let guards = arch::x86_64::cpu::harden();
    match (guards.nx, guards.wp, guards.smep, guards.smap) {
        (true, true, true, true) => println!("cpu guards: nx, write-protect, smep, smap"),
        _ => println!(
            "cpu guards: nx {} write-protect {} smep {} smap {}",
            on_off(guards.nx),
            on_off(guards.wp),
            on_off(guards.smep),
            on_off(guards.smap)
        ),
    }
    if !(guards.nx && guards.wp && guards.smep && guards.smap) {
        println!("warning: this cpu does not enforce every guard");
    }

    println!("interrupts: enabled");
    mem::report();

    match disk::init() {
        Some(sectors) => println!("disk: {} MiB on ahci", sectors / 2048),
        None => println!("disk: none"),
    }

    let fs: &'static vfs::FileSystem =
        alloc::boxed::Box::leak(alloc::boxed::Box::new(vfs::FileSystem::new()));
    vfs::install(fs);
    let mount = fs.mount();
    let _ = fs.write("/", "bin/init", INIT);
    let _ = fs.write("/", "bin/hello", HELLO);
    let _ = fs.write("/", "bin/probe", PROBE);
    let _ = fs.write("/", "bin/linux", LINUX);
    if let Some(image) = python {
        let _ = fs.add_static("/", "bin/python", image);
    }
    fs.enable_persistence();
    match mount {
        vfs::MountStatus::Memory => println!("filesystem: memory only"),
        vfs::MountStatus::Formatted => println!("filesystem: formatted persistent disk"),
        vfs::MountStatus::Mounted(records) => {
            println!("filesystem: persistent ({} records)", records)
        }
    }

    println!("starting init");
    match process::run_path("/bin/init") {
        Ok(code) => println!("init exited with status {}", code),
        Err(()) => println!("could not load the init program"),
    }

    shell::run(fs);
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn release_boot_services() -> bool {
    for _ in 0..4 {
        let Some(key) = mem::map::capture() else {
            return false;
        };
        let status = uefi::exit_boot_services(key);
        if !uefi::is_error(status) {
            return true;
        }
    }
    false
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    println!();
    println!("panic: {}", info);
    crate::arch::x86_64::halt();
}
