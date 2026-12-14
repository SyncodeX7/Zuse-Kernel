pub mod cpu;
pub mod gdt;
pub mod idt;
pub mod interrupts;
pub mod io;
pub mod keyboard;
pub mod pic;
pub mod rtc;
pub mod serial;
pub mod syscall_entry;
pub mod timer;
pub mod trampoline;

use core::arch::asm;

use io::outw;

pub fn init() {
    gdt::init();
    trampoline::init();
    idt::init();
    syscall_entry::init();
    pic::init();
    timer::init();
    keyboard::init();
    unsafe {
        asm!("sti");
    }
}

pub fn map_entry_pages(root: u64) -> bool {
    gdt::map_into(root)
        && idt::map_into(root)
        && trampoline::map_into(root)
        && syscall_entry::map_into(root)
}

pub fn disable_interrupts() {
    unsafe {
        asm!("cli", options(nomem, nostack));
    }
}

pub fn enable_interrupts() {
    unsafe {
        asm!("sti", options(nomem, nostack));
    }
}

pub fn halt() -> ! {
    unsafe {
        asm!("cli");
    }
    loop {
        unsafe {
            asm!("hlt");
        }
    }
}

pub fn shutdown() -> ! {
    unsafe {
        outw(0x604, 0x2000);
        outw(0xb004, 0x2000);
    }
    halt()
}
