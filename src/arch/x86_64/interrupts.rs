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

    if vector == 0x81 {
        return crate::syscall::handle_linux(registers);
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
    .global isr_common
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
        test byte ptr [rsp + 8], 3
        jz 2f
        jmp trampoline_leave_frame
    2:
        iretq
    "#
);
