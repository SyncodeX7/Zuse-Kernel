use core::arch::global_asm;

use crate::arch::x86_64::io::{rdmsr, wrmsr};
use crate::mem::paging;

const MSR_EFER: u32 = 0xc000_0080;
const EFER_SCE: u64 = 1 << 0;
const MSR_STAR: u32 = 0xc000_0081;
const MSR_LSTAR: u32 = 0xc000_0082;
const MSR_FMASK: u32 = 0xc000_0084;

const STAR_KERNEL_CS: u64 = 0x0008;
const STAR_USER_BASE: u64 = 0x0010;
const SYSCALL_FMASK: u64 = 0x4_7700;

unsafe extern "C" {
    static __linux_syscall_entry_start: u8;
    static __linux_syscall_entry_end: u8;
    fn linux_syscall_entry();
}

global_asm!(
    r#"
    .section .text
    .p2align 12
    .global __linux_syscall_entry_start
__linux_syscall_entry_start:
    .global linux_syscall_entry
linux_syscall_entry:
        cli
        cld
        mov [rip + tramp_syscall_rax], rax
        mov [rip + tramp_syscall_rsp], rsp
        mov [rip + tramp_syscall_rcx], rcx
        mov [rip + tramp_syscall_r11], r11

        mov rax, [rip + tramp_kernel_cr3]
        mov cr3, rax

        mov rsp, [rip + tramp_kernel_rsp]

        push 0x1b
        mov rax, [rip + tramp_syscall_rsp]
        push rax
        mov rax, [rip + tramp_syscall_r11]
        push rax
        push 0x23
        mov rax, [rip + tramp_syscall_rcx]
        push rax
        push 0
        push 0x81

        mov rax, [rip + tramp_syscall_rax]
        jmp isr_common

    .global __linux_syscall_entry_end
__linux_syscall_entry_end:
    "#
);

pub fn init() {
    unsafe {
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | EFER_SCE);

        wrmsr(MSR_STAR, (STAR_USER_BASE << 48) | (STAR_KERNEL_CS << 32));
        wrmsr(MSR_FMASK, SYSCALL_FMASK);
        wrmsr(MSR_LSTAR, linux_syscall_entry as *const () as u64);
    }
}

pub fn map_into(root: u64) -> bool {
    let code_start = core::ptr::addr_of!(__linux_syscall_entry_start) as u64;
    let code_end = core::ptr::addr_of!(__linux_syscall_entry_end) as u64;
    paging::map_supervisor_range(root, code_start, code_end, true)
}
