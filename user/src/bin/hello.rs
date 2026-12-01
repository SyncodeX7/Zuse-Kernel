#![no_std]
#![no_main]

use core::arch::asm;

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

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    let message = b"hello from a spawned program\n";
    syscall3(1, 1, message.as_ptr() as usize, message.len());
    syscall3(60, 7, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall3(60, 1, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}
