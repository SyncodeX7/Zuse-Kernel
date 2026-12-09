use core::arch::asm;

use super::{keyboard, pic, timer};

#[repr(C)]
pub struct Registers {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

#[unsafe(no_mangle)]
pub extern "sysv64" fn isr_dispatch(registers: *mut Registers) -> u64 {
    let registers = unsafe { &mut *registers };
    let vector = registers.vector as usize;

    if vector == 0x80 {
        return crate::syscall::handle(registers);
    }

    if vector >= 32 {
        match vector {
            32 => timer::tick(),
            33 => keyboard::service(),
            _ => {}
        }
        pic::eoi(vector);
        if vector == 32 {
            return crate::process::preempt(registers);
        }
        return 0;
    }

    let from_user = registers.cs & 3 == 3;

    print!(
        "cpu exception {} error {:#x} at {:#x}",
        vector, registers.error, registers.rip
    );
    if vector == 14 {
        let address: u64;
        unsafe {
            asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags));
        }
        print!(", fault address {:#x}", address);
    }
    println!();

    if from_user {
        let signal = match vector {
            0 => 8,
            1 | 3 => 5,
            4 | 6 => 4,
            _ => 11,
        };
        return crate::process::fault_current(128 + signal);
    }

    println!(
        "cs {:#x} rflags {:#x} rsp {:#x} ss {:#x}",
        registers.cs, registers.rflags, registers.rsp, registers.ss
    );
    crate::arch::x86_64::halt();
}

core::arch::global_asm!(
    r#"
    .section .text
    .macro isr_noerr num
    isr_\num:
        push 0
        push \num
        jmp isr_common
    .endm

    .macro isr_err num
    isr_\num:
        push \num
        jmp isr_common
    .endm

    isr_noerr 0
    isr_noerr 1
    isr_noerr 2
    isr_noerr 3
    isr_noerr 4
    isr_noerr 5
    isr_noerr 6
    isr_noerr 7
    isr_err 8
    isr_noerr 9
    isr_err 10
    isr_err 11
    isr_err 12
    isr_err 13
    isr_err 14
    isr_noerr 15
    isr_noerr 16
    isr_err 17
    isr_noerr 18
    isr_noerr 19
    isr_noerr 20
    isr_err 21
    isr_noerr 22
    isr_noerr 23
    isr_noerr 24
    isr_noerr 25
    isr_noerr 26
    isr_noerr 27
    isr_noerr 28
    isr_err 29
    isr_err 30
    isr_noerr 31
    isr_noerr 32
    isr_noerr 33
    isr_noerr 34
    isr_noerr 35
    isr_noerr 36
    isr_noerr 37
    isr_noerr 38
    isr_noerr 39
    isr_noerr 40
    isr_noerr 41
    isr_noerr 42
    isr_noerr 43
    isr_noerr 44
    isr_noerr 45
    isr_noerr 46
    isr_noerr 47

    .global isr_syscall
    isr_syscall:
        push 0
        push 128
        jmp isr_common

    isr_common:
        cld
        push rax
        push rbx
        push rcx
        push rdx
        push rsi
        push rdi
        push rbp
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15
        mov r12, rsp
        and rsp, -16
        mov rdi, r12
        call isr_dispatch
        test rax, rax
        jz 1f
        mov r12, rax
    1:
        mov rsp, r12
        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rbp
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rbx
        pop rax
        add rsp, 16
        iretq

    .section .data
    .global isr_stub_table
    isr_stub_table:
        .quad isr_0, isr_1, isr_2, isr_3, isr_4, isr_5, isr_6, isr_7
        .quad isr_8, isr_9, isr_10, isr_11, isr_12, isr_13, isr_14, isr_15
        .quad isr_16, isr_17, isr_18, isr_19, isr_20, isr_21, isr_22, isr_23
        .quad isr_24, isr_25, isr_26, isr_27, isr_28, isr_29, isr_30, isr_31
        .quad isr_32, isr_33, isr_34, isr_35, isr_36, isr_37, isr_38, isr_39
        .quad isr_40, isr_41, isr_42, isr_43, isr_44, isr_45, isr_46, isr_47
    "#
);
