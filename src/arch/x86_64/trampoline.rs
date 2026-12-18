use core::arch::global_asm;

use crate::mem::paging;

unsafe extern "C" {
    static __trampoline_start: u8;
    static __trampoline_end: u8;
    static __trampoline_data_start: u8;
    static __trampoline_data_end: u8;
    static tramp_entry_top: u8;
    static mut tramp_kernel_cr3: u64;
    static mut tramp_user_cr3: u64;
    static mut tramp_kernel_rsp: u64;
}

global_asm!(
    r#"
    .section .text
    .p2align 12
    .global __trampoline_start
__trampoline_start:
    .macro trap_noerr num
    trampoline_\num:
        cli
        push 0
        push \num
        jmp trampoline_enter
    .endm

    .macro trap_err num
    trampoline_\num:
        cli
        push \num
        jmp trampoline_enter
    .endm

    trap_noerr 0
    trap_noerr 1
    trap_noerr 2
    trap_noerr 3
    trap_noerr 4
    trap_noerr 5
    trap_noerr 6
    trap_noerr 7
    trap_err 8
    trap_noerr 9
    trap_err 10
    trap_err 11
    trap_err 12
    trap_err 13
    trap_err 14
    trap_noerr 15
    trap_noerr 16
    trap_err 17
    trap_noerr 18
    trap_noerr 19
    trap_noerr 20
    trap_err 21
    trap_noerr 22
    trap_noerr 23
    trap_noerr 24
    trap_noerr 25
    trap_noerr 26
    trap_noerr 27
    trap_noerr 28
    trap_err 29
    trap_err 30
    trap_noerr 31
    trap_noerr 32
    trap_noerr 33
    trap_noerr 34
    trap_noerr 35
    trap_noerr 36
    trap_noerr 37
    trap_noerr 38
    trap_noerr 39
    trap_noerr 40
    trap_noerr 41
    trap_noerr 42
    trap_noerr 43
    trap_noerr 44
    trap_noerr 45
    trap_noerr 46
    trap_noerr 47

    .global trampoline_syscall
trampoline_syscall:
    cli
    push 0
    push 0x80
    jmp trampoline_enter

    .global trampoline_int81
trampoline_int81:
    cli
    push 0
    push 0x81
    jmp trampoline_enter

    .global trampoline_nmi
trampoline_nmi:
    iretq

trampoline_enter:
    test byte ptr [rsp + 24], 3
    jz trampoline_kernel_entry
    cld
    mov [rip + scratch_rax], rax
    mov rax, [rip + tramp_kernel_cr3]
    mov cr3, rax
    mov rax, [rip + scratch_rax]
    mov [rip + scratch_rsi], rsi
    mov [rip + scratch_rdi], rdi
    mov [rip + scratch_rcx], rcx
    mov rsi, rsp
    mov rdi, [rip + tramp_kernel_rsp]
    sub rdi, 56
    mov rcx, 7
    rep movsq
    mov rsp, rdi
    sub rsp, 56
    mov rsi, [rip + scratch_rsi]
    mov rdi, [rip + scratch_rdi]
    mov rcx, [rip + scratch_rcx]
    cmp qword ptr [rsp], 0x80
    jne 1f
    sti
1:
    jmp isr_common

trampoline_kernel_entry:
    mov [rip + scratch_rax], rax
    mov [rip + scratch_rsi], rsi
    mov rax, [rip + tramp_kernel_cr3]
    mov rsi, cr3
    test rax, rax
    jz 1f
    cmp rsi, rax
    je 1f
    mov cr3, rax
1:
    mov rax, [rip + scratch_rax]
    mov rsi, [rip + scratch_rsi]
    jmp isr_common

    .global trampoline_leave_frame
trampoline_leave_frame:
    cli
    cld
    mov [rip + scratch_rax], rax
    mov [rip + scratch_rcx], rcx
    mov [rip + scratch_rsi], rsi
    mov [rip + scratch_rdi], rdi
    mov rsi, rsp
    lea rdi, [rip + tramp_entry_top]
    sub rdi, 40
    mov rcx, 5
    rep movsq
    mov rsp, rdi
    sub rsp, 40
    mov rsi, [rip + scratch_rsi]
    mov rdi, [rip + scratch_rdi]
    mov rcx, [rip + scratch_rcx]
    mov rax, [rip + tramp_user_cr3]
    mov cr3, rax
    mov rax, [rip + scratch_rax]
    iretq

    .p2align 12
    .global __trampoline_end
__trampoline_end:

    .section .data
    .p2align 3
    .global trampoline_stub_table
trampoline_stub_table:
    .quad trampoline_0, trampoline_1, trampoline_nmi, trampoline_3
    .quad trampoline_4, trampoline_5, trampoline_6, trampoline_7
    .quad trampoline_8, trampoline_9, trampoline_10, trampoline_11
    .quad trampoline_12, trampoline_13, trampoline_14, trampoline_15
    .quad trampoline_16, trampoline_17, trampoline_18, trampoline_19
    .quad trampoline_20, trampoline_21, trampoline_22, trampoline_23
    .quad trampoline_24, trampoline_25, trampoline_26, trampoline_27
    .quad trampoline_28, trampoline_29, trampoline_30, trampoline_31
    .quad trampoline_32, trampoline_33, trampoline_34, trampoline_35
    .quad trampoline_36, trampoline_37, trampoline_38, trampoline_39
    .quad trampoline_40, trampoline_41, trampoline_42, trampoline_43
    .quad trampoline_44, trampoline_45, trampoline_46, trampoline_47

    .section .bss
    .p2align 12
    .global __trampoline_data_start
__trampoline_data_start:
tramp_entry_stack:
    .space 4096
    .global tramp_entry_top
tramp_entry_top:
    .global tramp_kernel_cr3
tramp_kernel_cr3:
    .quad 0
    .global tramp_user_cr3
tramp_user_cr3:
    .quad 0
    .global tramp_kernel_rsp
tramp_kernel_rsp:
    .quad 0
scratch_rax:
    .quad 0
scratch_rsi:
    .quad 0
scratch_rdi:
    .quad 0
scratch_rcx:
    .quad 0
    .p2align 3
    .global tramp_syscall_rax
tramp_syscall_rax:
    .quad 0
    .global tramp_syscall_rsp
tramp_syscall_rsp:
    .quad 0
    .global tramp_syscall_rcx
tramp_syscall_rcx:
    .quad 0
    .global tramp_syscall_r11
tramp_syscall_r11:
    .quad 0
    .p2align 12
    .global __trampoline_data_end
__trampoline_data_end:

    .section .text
    "#
);

pub fn init() {
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_kernel_cr3), 0);
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_user_cr3), 0);
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_kernel_rsp), 0);
    }
    crate::arch::x86_64::gdt::set_kernel_stack(entry_top());
}

pub fn entry_top() -> u64 {
    core::ptr::addr_of!(tramp_entry_top) as u64
}

pub fn set_kernel_cr3(root: u64) {
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_kernel_cr3), root);
    }
}

pub fn set_user_cr3(root: u64) {
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_user_cr3), root);
    }
}

pub fn set_kernel_rsp(top: u64) {
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(tramp_kernel_rsp), top);
    }
}

pub fn map_into(root: u64) -> bool {
    let code_start = core::ptr::addr_of!(__trampoline_start) as u64;
    let code_end = core::ptr::addr_of!(__trampoline_end) as u64;
    let data_start = core::ptr::addr_of!(__trampoline_data_start) as u64;
    let data_end = core::ptr::addr_of!(__trampoline_data_end) as u64;
    paging::map_supervisor_range(root, code_start, code_end, true)
        && paging::map_supervisor_range(root, data_start, data_end, false)
}
