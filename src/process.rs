use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicI32, Ordering};

use crate::elf;
use crate::mem::{frames, paging};

const STACK_TOP: u64 = paging::USER_BASE + 0x0080_0000;
const STACK_SIZE: u64 = 64 * 1024;

static EXIT_CODE: AtomicI32 = AtomicI32::new(0);
static INIT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/init.elf"));

global_asm!(
    r#"
    .section .text
    .global phronix_enter_user
    phronix_enter_user:
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + phronix_saved_rsp], rsp
        push 0x1b
        push rsi
        push 0x202
        push 0x23
        push rdi
        iretq

    .section .bss
    .align 8
    phronix_saved_rsp:
        .quad 0
    "#
);

unsafe extern "sysv64" {
    fn phronix_enter_user(entry: u64, stack: u64);
}

unsafe extern "C" {
    static phronix_saved_rsp: u64;
}

pub fn run_init() -> Result<i32, ()> {
    run(INIT)
}

pub fn run(image: &[u8]) -> Result<i32, ()> {
    let root = paging::new_space().ok_or(())?;
    let entry = elf::load(image, root).ok_or(())?;

    let mut page = STACK_TOP - STACK_SIZE;
    while page < STACK_TOP {
        let frame = frames::alloc_frame().ok_or(())?;
        let flags = paging::PRESENT | paging::WRITE | paging::USER;
        if !paging::map_page_in(root, page, frame, flags) {
            return Err(());
        }
        page += 4096;
    }

    let kernel = paging::kernel_root();
    paging::activate(root);
    unsafe {
        phronix_enter_user(entry, STACK_TOP - 16);
    }
    paging::activate(kernel);
    Ok(EXIT_CODE.load(Ordering::Acquire))
}

pub fn exit_to_kernel(code: i32) -> ! {
    EXIT_CODE.store(code, Ordering::Release);
    paging::activate(paging::kernel_root());

    let stack = unsafe { phronix_saved_rsp };
    unsafe {
        asm!(
            "mov rsp, {stack}",
            "pop r15",
            "pop r14",
            "pop r13",
            "pop r12",
            "pop rbp",
            "pop rbx",
            "ret",
            stack = in(reg) stack,
            options(noreturn)
        );
    }
}
