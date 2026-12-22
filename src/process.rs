use alloc::alloc::{Layout, alloc_zeroed};
use alloc::string::String;
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use crate::arch::x86_64::interrupts::Registers;
use crate::arch::x86_64::trampoline;
use crate::arch::x86_64::{disable_interrupts, enable_interrupts, timer};
use crate::elf;
use crate::mem::{frames, paging};
use crate::sync::SpinLock;
use crate::vfs;

const STACK_TOP: u64 = paging::USER_BASE + 0x0080_0000;
const STACK_SIZE: u64 = 64 * 1024;
const KERNEL_STACK_SIZE: usize = 16384;
const MAX_FREE_STACKS: usize = 32;
const MAX_PROCESSES: usize = 16;
const FRAME_WORDS: u64 = 22;
const CS_USER: u64 = 0x23;
const SS_USER: u64 = 0x1b;
const RFLAGS_USER: u64 = 0x202;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Running,
    Blocked,
    Zombie,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            State::Ready => "ready",
            State::Running => "running",
            State::Blocked => "blocked",
            State::Zombie => "zombie",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wait {
    None,
    Child(i32),
    Wake(u64),
}

pub struct Fd {
    pub node: vfs::NodeRef,
    pub offset: usize,
    pub writable: bool,
    pub append: bool,
}

pub struct Files {
    pub descriptors: [Option<Fd>; 32],
    pub cwd: String,
}

impl Files {
    fn new() -> Self {
        Self {
            descriptors: [const { None }; 32],
            cwd: String::from("/"),
        }
    }
}

struct Process {
    pid: i32,
    parent: i32,
    root: u64,
    stack_top: u64,
    context: u64,
    state: State,
    exit_code: i32,
    waiting: Wait,
    files: Files,
}

struct StackPool {
    tops: [u64; MAX_FREE_STACKS],
    count: usize,
}

static PROCESSES: SpinLock<[Option<Process>; MAX_PROCESSES]> =
    SpinLock::new([const { None }; MAX_PROCESSES]);
static FREE_STACKS: SpinLock<StackPool> = SpinLock::new(StackPool {
    tops: [0; MAX_FREE_STACKS],
    count: 0,
});
static CURRENT: AtomicI32 = AtomicI32::new(0);
static NEXT_PID: AtomicI32 = AtomicI32::new(1);
static MAIN_PID: AtomicI32 = AtomicI32::new(0);
static MAIN_CODE: AtomicI32 = AtomicI32::new(0);
static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);

global_asm!(
    r#"
    .section .text
    .global zuse_start_scheduler
    zuse_start_scheduler:
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + zuse_sched_rsp], rsp
        lea rax, [rip + zuse_sched_resume]
        mov [rip + zuse_sched_rip], rax
        mov rsp, rdi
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
        jmp trampoline_leave_frame

    zuse_sched_resume:
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        ret

    .section .bss
    .align 8
    zuse_sched_rsp:
        .quad 0
    zuse_sched_rip:
        .quad 0
    "#
);

unsafe extern "sysv64" {
    fn zuse_start_scheduler(context: u64);
}

unsafe extern "C" {
    static zuse_sched_rsp: u64;
    static zuse_sched_rip: u64;
}

pub fn current_pid() -> i32 {
    CURRENT.load(Ordering::Acquire)
}

pub fn with_files<R>(function: impl FnOnce(&mut Files) -> R) -> Option<R> {
    let pid = current_pid();
    let mut table = PROCESSES.lock();
    let process = table
        .iter_mut()
        .flatten()
        .find(|process| process.pid == pid)?;
    Some(function(&mut process.files))
}

pub fn parent_pid() -> i32 {
    let pid = current_pid();
    let table = PROCESSES.lock();
    table
        .iter()
        .flatten()
        .find(|process| process.pid == pid)
        .map(|process| process.parent)
        .unwrap_or(0)
}

pub fn listing() -> String {
    let table = PROCESSES.lock();
    let mut out = String::from("pid ppid state\n");
    for process in table.iter().flatten() {
        out.push_str(&alloc::format!(
            "{} {} {}\n",
            process.pid,
            process.parent,
            process.state.label()
        ));
    }
    out
}

pub fn run_path(path: &str) -> Result<i32, ()> {
    let pid = spawn_path(path)?;
    start(pid)
}

pub fn spawn_path(path: &str) -> Result<i32, ()> {
    let fs = vfs::get().ok_or(())?;
    let image = fs.read("/", path).map_err(|_| ())?;
    create(&image, current_pid())
}

fn create(image: &[u8], parent: i32) -> Result<i32, ()> {
    let (root, entry) = build(image)?;
    let stack_top = alloc_kernel_stack().ok_or(())?;
    let context = prepare_frame(stack_top, entry, STACK_TOP - 16);
    let pid = NEXT_PID.fetch_add(1, Ordering::AcqRel);

    let process = Process {
        pid,
        parent,
        root,
        stack_top,
        context,
        state: State::Ready,
        exit_code: 0,
        waiting: Wait::None,
        files: Files::new(),
    };

    let mut table = PROCESSES.lock();
    let Some(slot) = table.iter().position(|slot| slot.is_none()) else {
        return Err(());
    };
    table[slot] = Some(process);
    Ok(pid)
}

fn build(image: &[u8]) -> Result<(u64, u64), ()> {
    let root = paging::new_space().ok_or(())?;
    let entry = elf::load(image, root).ok_or(())?;

    let mut page = STACK_TOP - STACK_SIZE + 4096;
    while page < STACK_TOP {
        let frame = frames::alloc_frame().ok_or(())?;
        let flags = paging::PRESENT | paging::WRITE | paging::USER | paging::NO_EXECUTE;
        if !paging::map_page_in(root, page, frame, flags) {
            return Err(());
        }
        page += 4096;
    }

    Ok((root, entry))
}

pub fn exec_path(path: &str) -> Result<(u64, u64), ()> {
    let fs = vfs::get().ok_or(())?;
    let image = fs.read("/", path).map_err(|_| ())?;
    let (root, entry) = build(&image)?;

    let pid = CURRENT.load(Ordering::Acquire);
    let old_root = {
        let mut table = PROCESSES.lock();
        let Some(process) = table
            .iter_mut()
            .flatten()
            .find(|process| process.pid == pid)
        else {
            return Err(());
        };
        let old = process.root;
        process.root = root;
        old
    };
    paging::free_space(old_root);

    paging::switch_user(root);
    Ok((entry, STACK_TOP - 16))
}

fn alloc_kernel_stack() -> Option<u64> {
    {
        let mut pool = FREE_STACKS.lock();
        if pool.count > 0 {
            pool.count -= 1;
            let top = pool.tops[pool.count];
            let base = top - KERNEL_STACK_SIZE as u64;
            unsafe {
                core::ptr::write_bytes(base as *mut u8, 0, KERNEL_STACK_SIZE);
            }
            return Some(top);
        }
    }

    let layout = Layout::from_size_align(KERNEL_STACK_SIZE, 4096).ok()?;
    let pointer = unsafe { alloc_zeroed(layout) };
    if pointer.is_null() {
        None
    } else {
        Some(pointer as u64 + KERNEL_STACK_SIZE as u64)
    }
}

fn free_kernel_stack(top: u64) {
    let mut pool = FREE_STACKS.lock();
    if pool.count < MAX_FREE_STACKS {
        let index = pool.count;
        pool.tops[index] = top;
        pool.count = index + 1;
    }
}

fn prepare_frame(stack_top: u64, entry: u64, user_stack: u64) -> u64 {
    let frame = stack_top - FRAME_WORDS * 8;
    let words = frame as *mut u64;
    unsafe {
        for index in 0..FRAME_WORDS as usize {
            *words.add(index) = 0;
        }
        *words.add(17) = entry;
        *words.add(18) = CS_USER;
        *words.add(19) = RFLAGS_USER;
        *words.add(20) = user_stack;
        *words.add(21) = SS_USER;
    }
    frame
}

fn start(pid: i32) -> Result<i32, ()> {
    let (root, stack_top, context) = {
        let mut table = PROCESSES.lock();
        let Some(process) = table
            .iter_mut()
            .flatten()
            .find(|process| process.pid == pid)
        else {
            return Err(());
        };
        process.state = State::Running;
        (process.root, process.stack_top, process.context)
    };

    KERNEL_ROOT.store(paging::current_root(), Ordering::Release);
    MAIN_PID.store(pid, Ordering::Release);
    MAIN_CODE.store(0, Ordering::Release);
    CURRENT.store(pid, Ordering::Release);
    trampoline::set_kernel_rsp(stack_top);
    paging::switch_user(root);

    disable_interrupts();
    unsafe {
        zuse_start_scheduler(context);
    }

    Ok(MAIN_CODE.load(Ordering::Acquire))
}

pub fn exit_current(code: i32) -> u64 {
    disable_interrupts();
    let pid = CURRENT.load(Ordering::Acquire);
    let mut table = PROCESSES.lock();

    let Some(index) = table
        .iter()
        .position(|slot| matches!(slot, Some(process) if process.pid == pid))
    else {
        drop(table);
        return_to_kernel();
    };

    if pid == MAIN_PID.load(Ordering::Acquire) {
        let root = table[index].as_ref().unwrap().root;
        let stack_top = table[index].as_ref().unwrap().stack_top;
        drop(table);
        paging::free_space(root);
        free_kernel_stack(stack_top);
        MAIN_CODE.store(code, Ordering::Release);
        return_to_kernel();
    }

    {
        let process = table[index].as_mut().unwrap();
        process.state = State::Zombie;
        process.exit_code = code;
        let root = process.root;
        let stack_top = process.stack_top;
        process.root = 0;
        process.stack_top = 0;
        process.context = 0;
        paging::free_space(root);
        free_kernel_stack(stack_top);
    }

    let parent = table[index].as_ref().unwrap().parent;

    if let Some(parent_index) = table
        .iter()
        .position(|slot| matches!(slot, Some(process) if process.pid == parent))
    {
        let waiting = {
            let process = table[parent_index].as_ref().unwrap();
            process.state == State::Blocked
                && matches!(process.waiting, Wait::Child(target) if target <= 0 || target == pid)
        };
        if waiting {
            let context = {
                let process = table[parent_index].as_mut().unwrap();
                process.state = State::Ready;
                process.waiting = Wait::None;
                process.context
            };
            if context != 0 {
                let registers = context as *mut Registers;
                unsafe {
                    (*registers).rax = code as u64;
                }
            }
            table[index] = None;
        }
    }

    let next = pick_next(&mut table, 0);
    drop(table);
    let Some(next) = next.or_else(|| idle_for_next(0)) else {
        return_to_kernel();
    };
    activate(next)
}

pub fn wait_for_child(registers: *mut Registers, child: i32) -> u64 {
    disable_interrupts();
    let pid = CURRENT.load(Ordering::Acquire);
    let mut table = PROCESSES.lock();

    if let Some(index) = table.iter().position(|slot| {
        matches!(slot, Some(process)
            if process.parent == pid
                && process.state == State::Zombie
                && (child <= 0 || process.pid == child))
    }) {
        let code = {
            let process = table[index].as_ref().unwrap();
            process.exit_code
        };
        table[index] = None;
        unsafe {
            (*registers).rax = code as u64;
        }
        return 0;
    }

    let has_child = table
        .iter()
        .flatten()
        .any(|process| process.parent == pid && (child <= 0 || process.pid == child));
    if !has_child {
        unsafe {
            (*registers).rax = (-10i64) as u64;
        }
        return 0;
    }

    let Some(index) = table
        .iter()
        .position(|slot| matches!(slot, Some(process) if process.pid == pid))
    else {
        drop(table);
        return 0;
    };

    {
        let process = table[index].as_mut().unwrap();
        process.state = State::Blocked;
        process.context = registers as u64;
        process.waiting = Wait::Child(child);
    }

    let next = pick_next(&mut table, pid);
    drop(table);
    let Some(next) = next.or_else(|| idle_for_next(pid)) else {
        let mut table = PROCESSES.lock();
        if let Some(index) = table
            .iter()
            .position(|slot| matches!(slot, Some(process) if process.pid == pid))
        {
            let process = table[index].as_mut().unwrap();
            process.state = State::Running;
            process.waiting = Wait::None;
            process.context = 0;
        }
        drop(table);
        unsafe {
            (*registers).rax = (-10i64) as u64;
        }
        return 0;
    };
    activate(next)
}

pub fn block_wake(registers: *mut Registers, delay_ticks: u64, result: isize) -> u64 {
    disable_interrupts();
    let pid = CURRENT.load(Ordering::Acquire);
    let mut table = PROCESSES.lock();

    let Some(index) = table
        .iter()
        .position(|slot| matches!(slot, Some(process) if process.pid == pid))
    else {
        drop(table);
        unsafe {
            (*registers).rax = result as u64;
        }
        return 0;
    };

    unsafe {
        (*registers).rax = result as u64;
    }
    if delay_ticks == 0 {
        drop(table);
        return 0;
    }

    {
        let process = table[index].as_mut().unwrap();
        process.state = State::Blocked;
        process.waiting = Wait::Wake(timer::ticks() + delay_ticks);
        process.context = registers as u64;
    }

    let next = pick_next(&mut table, pid);
    drop(table);
    let Some(next) = next.or_else(|| idle_for_next(pid)) else {
        let mut table = PROCESSES.lock();
        if let Some(index) = table
            .iter()
            .position(|slot| matches!(slot, Some(process) if process.pid == pid))
        {
            let process = table[index].as_mut().unwrap();
            process.state = State::Running;
            process.waiting = Wait::None;
            process.context = 0;
        }
        drop(table);
        return 0;
    };
    activate(next)
}

fn wake_expired(table: &mut [Option<Process>; MAX_PROCESSES], now: u64) {
    for process in table.iter_mut().flatten() {
        if process.state == State::Blocked
            && let Wait::Wake(tick) = process.waiting
            && tick <= now
        {
            process.state = State::Ready;
            process.waiting = Wait::None;
        }
    }
}

fn pick_next(
    table: &mut [Option<Process>; MAX_PROCESSES],
    exclude: i32,
) -> Option<(i32, u64, u64, u64)> {
    wake_expired(table, timer::ticks());
    let index = table.iter().position(|slot| {
        matches!(slot, Some(process) if process.state == State::Ready && process.pid != exclude)
    })?;
    let process = table[index].as_mut()?;
    process.state = State::Running;
    Some((
        process.pid,
        process.root,
        process.stack_top,
        process.context,
    ))
}

fn has_wake_waiters(table: &[Option<Process>; MAX_PROCESSES]) -> bool {
    table
        .iter()
        .flatten()
        .any(|process| process.state == State::Blocked && matches!(process.waiting, Wait::Wake(_)))
}

fn idle_for_next(exclude: i32) -> Option<(i32, u64, u64, u64)> {
    loop {
        {
            let mut table = PROCESSES.lock();
            if let Some(next) = pick_next(&mut table, exclude) {
                drop(table);
                return Some(next);
            }
            if !has_wake_waiters(&table) {
                drop(table);
                return None;
            }
        }
        enable_interrupts();
        unsafe {
            asm!("hlt");
        }
        disable_interrupts();
    }
}

fn activate(next: (i32, u64, u64, u64)) -> u64 {
    let (pid, root, stack_top, context) = next;
    CURRENT.store(pid, Ordering::Release);
    trampoline::set_kernel_rsp(stack_top);
    paging::switch_user(root);
    context
}

pub fn preempt(registers: &Registers) -> u64 {
    if registers.cs & 3 != 3 {
        return 0;
    }

    disable_interrupts();
    let pid = CURRENT.load(Ordering::Acquire);
    let mut table = PROCESSES.lock();

    wake_expired(&mut table, timer::ticks());

    let Some(index) = table
        .iter()
        .position(|slot| matches!(slot, Some(process) if process.pid == pid))
    else {
        return 0;
    };

    let next = table.iter().position(
        |slot| matches!(slot, Some(process) if process.state == State::Ready && process.pid != pid),
    );
    let Some(next) = next else {
        return 0;
    };

    {
        let process = table[index].as_mut().unwrap();
        process.context = registers as *const Registers as u64;
        process.state = State::Ready;
    }

    let (next_pid, root, stack_top, context) = {
        let process = table[next].as_mut().unwrap();
        process.state = State::Running;
        (
            process.pid,
            process.root,
            process.stack_top,
            process.context,
        )
    };
    drop(table);

    CURRENT.store(next_pid, Ordering::Release);
    trampoline::set_kernel_rsp(stack_top);
    paging::switch_user(root);
    context
}

pub fn fault_current(code: i32) -> u64 {
    disable_interrupts();
    let pid = CURRENT.load(Ordering::Acquire);
    println!("process {} killed with status {}", pid, code);
    exit_current(code)
}

fn return_to_kernel() -> ! {
    {
        let mut table = PROCESSES.lock();
        for slot in table.iter_mut() {
            *slot = None;
        }
    }
    CURRENT.store(0, Ordering::Release);
    MAIN_PID.store(0, Ordering::Release);
    paging::activate(KERNEL_ROOT.load(Ordering::Acquire));

    let stack = unsafe { zuse_sched_rsp };
    let resume = unsafe { zuse_sched_rip };
    unsafe {
        asm!(
            "mov rsp, {stack}",
            "sti",
            "jmp {resume}",
            stack = in(reg) stack,
            resume = in(reg) resume,
            options(noreturn)
        );
    }
}
