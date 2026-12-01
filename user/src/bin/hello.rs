#![no_std]
#![no_main]

use core::arch::asm;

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

fn print_number(mut value: usize) {
    let mut digits = [0u8; 20];
    let mut count = 0;
    if value == 0 {
        write(b"0");
        return;
    }
    while value > 0 {
        digits[count] = b'0' + (value % 10) as u8;
        value /= 10;
        count += 1;
    }
    while count > 0 {
        count -= 1;
        write(&digits[count..count + 1]);
    }
}

fn write(data: &[u8]) {
    syscall3(1, 1, data.as_ptr() as usize, data.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    write(b"hello from a spawned program, pid ");
    print_number(syscall1(39, 0) as usize);
    write(b", ppid ");
    print_number(syscall1(110, 0) as usize);
    write(b"\n");
    syscall1(60, 7);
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
