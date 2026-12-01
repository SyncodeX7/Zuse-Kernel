use core::arch::asm;
use core::mem::size_of;

#[repr(C, packed)]
pub struct Tss {
    reserved0: u32,
    rsp0: u64,
    rsp1: u64,
    rsp2: u64,
    reserved1: u64,
    ist: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    iomap_base: u16,
}

impl Tss {
    const fn zero() -> Self {
        Self {
            reserved0: 0,
            rsp0: 0,
            rsp1: 0,
            rsp2: 0,
            reserved1: 0,
            ist: [0; 7],
            reserved2: 0,
            reserved3: 0,
            iomap_base: 0,
        }
    }
}

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

const STACK_SIZE: usize = 16384;

#[repr(align(16))]
struct Stack([u8; STACK_SIZE]);

static mut GDT: [u64; 7] = [0; 7];
static mut TSS: Tss = Tss::zero();
static mut KERNEL_STACK: Stack = Stack([0; STACK_SIZE]);

pub fn init() {
    unsafe {
        let tss = &raw mut TSS;
        let stack = (&raw mut KERNEL_STACK.0) as *mut u8;
        (*tss).rsp0 = stack.add(16384) as u64;
        (*tss).iomap_base = size_of::<Tss>() as u16;

        let base = tss as u64;
        let limit = (size_of::<Tss>() - 1) as u64;
        let table = &raw mut GDT as *mut u64;
        *table.add(0) = 0;
        *table.add(1) = 0x00af_9a00_0000_ffff;
        *table.add(2) = 0x00cf_9200_0000_ffff;
        *table.add(3) = 0x00cf_f200_0000_ffff;
        *table.add(4) = 0x00af_fa00_0000_ffff;
        *table.add(5) = (limit & 0xffff)
            | ((base & 0x00ff_ffff) << 16)
            | (0x89u64 << 40)
            | (((limit >> 16) & 0x0f) << 48)
            | (((base >> 24) & 0xff) << 56);
        *table.add(6) = base >> 32;

        let pointer = Pointer {
            limit: (size_of::<[u64; 7]>() - 1) as u16,
            base: table as u64,
        };
        asm!(
            "lgdt [{}]",
            in(reg) &pointer,
            options(readonly, nostack, preserves_flags)
        );
        asm!(
            "sub rsp, 128",
            "push 0x08",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "add rsp, 128",
            "mov ax, 0x10",
            "mov ds, ax",
            "mov es, ax",
            "mov ss, ax",
            "mov fs, ax",
            "mov gs, ax",
            out("rax") _,
            options(preserves_flags)
        );
        asm!("ltr ax", in("ax") 0x28u16, options(nomem, nostack, preserves_flags));
    }
}

pub fn set_kernel_stack(top: u64) {
    unsafe {
        let tss = &raw mut TSS;
        (*tss).rsp0 = top;
    }
}

pub fn current_kernel_stack() -> u64 {
    unsafe {
        let tss = &raw const TSS;
        (*tss).rsp0
    }
}
