#![no_std]
#![no_main]

use core::arch::asm;

fn syscall3(number: usize, first: usize, second: usize, third: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "syscall",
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

fn syscall1(number: usize, first: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as isize => result,
            in("rdi") first,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

fn int81_3(number: usize, first: usize, second: usize, third: usize) -> isize {
    let result: isize;
    unsafe {
        asm!(
            "int 0x81",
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

fn write_syscall(data: &[u8]) {
    syscall3(1, 1, data.as_ptr() as usize, data.len());
}

fn write_int81(data: &[u8]) {
    int81_3(1, 1, data.as_ptr() as usize, data.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    write_syscall(b"hello through the syscall instruction\n");
    write_int81(b"hello through the linux entry\n");
    syscall1(231, 42);
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall1(231, 1);
    loop {
        core::hint::spin_loop();
    }
}
