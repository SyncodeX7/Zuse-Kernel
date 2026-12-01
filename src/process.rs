use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use crate::arch::x86_64::gdt;
use crate::elf;
use crate::mem::{frames, paging};
use crate::vfs;

const STACK_TOP: u64 = paging::USER_BASE + 0x0080_0000;
const STACK_SIZE: u64 = 64 * 1024;

static EXIT_CODE: AtomicI32 = AtomicI32::new(0);
static RETURN_ROOT: AtomicU64 = AtomicU64::new(0);
static NEXT_PID: AtomicI32 = AtomicI32::new(1);
static CURRENT_PID: AtomicI32 = AtomicI32::new(0);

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
    static mut phronix_saved_rsp: u64;
}

pub fn current_pid() -> i32 {
    CURRENT_PID.load(Ordering::Acquire)
}

pub fn run_path(path: &str) -> Result<i32, ()> {
    let fs = vfs::get().ok_or(())?;
    let image = fs.read("/", path).map_err(|_| ())?;
    run(&image)
}

pub fn run(image: &[u8]) -> Result<i32, ()> {
    let parent_root = paging::current_root();
    let parent_rsp = unsafe { phronix_saved_rsp };
    let parent_return = RETURN_ROOT.load(Ordering::Acquire);
    let parent_code = EXIT_CODE.load(Ordering::Acquire);
    let parent_pid = CURRENT_PID.load(Ordering::Acquire);
    let pid = NEXT_PID.fetch_add(1, Ordering::AcqRel);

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

    let (depth, parent_stack) = gdt::acquire_kernel_stack().ok_or(())?;
    EXIT_CODE.store(0, Ordering::Release);
    RETURN_ROOT.store(parent_root, Ordering::Release);
    CURRENT_PID.store(pid, Ordering::Release);
    paging::activate(root);
    unsafe {
        phronix_enter_user(entry, STACK_TOP - 16);
    }

    gdt::release_kernel_stack(depth, parent_stack);
    paging::activate(parent_root);
    let code = EXIT_CODE.load(Ordering::Acquire);
    EXIT_CODE.store(parent_code, Ordering::Release);
    RETURN_ROOT.store(parent_return, Ordering::Release);
    CURRENT_PID.store(parent_pid, Ordering::Release);
    unsafe {
        phronix_saved_rsp = parent_rsp;
    }
    Ok(code)
}

pub fn exit_to_kernel(code: i32) -> ! {
    EXIT_CODE.store(code, Ordering::Release);
    let root = RETURN_ROOT.load(Ordering::Acquire);
    if root != 0 {
        paging::activate(root);
    }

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
