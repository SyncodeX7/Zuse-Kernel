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

fn write(data: &[u8]) {
    syscall3(1, 1, data.as_ptr() as usize, data.len());
}

fn print_number(value: isize) {
    let mut digits = [0u8; 20];
    let mut count = 0;
    let mut magnitude = if value < 0 {
        write(b"-");
        value.unsigned_abs()
    } else {
        value as usize
    };

    if magnitude == 0 {
        write(b"0");
        return;
    }
    while magnitude > 0 {
        digits[count] = b'0' + (magnitude % 10) as u8;
        magnitude /= 10;
        count += 1;
    }
    while count > 0 {
        count -= 1;
        write(&digits[count..count + 1]);
    }
}

fn report(name: &[u8], result: isize) {
    write(name);
    print_number(result);
    write(b"\n");
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    report(b"null pointer: ", syscall3(1, 1, 0, 4));
    report(b"low pointer: ", syscall3(1, 1, 0x1000, 4));
    report(b"high pointer: ", syscall3(1, 1, usize::MAX - 8, 8));

    write(b"touching the guard page now\n");
    let stack: usize;
    unsafe {
        asm!("mov {}, rsp", out(reg) stack, options(nomem, nostack, preserves_flags));
        let guard = (stack - 0x10000) as *mut u8;
        guard.write_volatile(1);
    }

    write(b"the guard page let me through\n");
    syscall3(60, 0, 0, 0);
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
