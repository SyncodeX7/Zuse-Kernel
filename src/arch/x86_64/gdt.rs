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

const IST_SIZE: usize = 16384;

#[repr(C, align(4096))]
struct Stack([u8; IST_SIZE]);

static mut GDT: [u64; 7] = [0; 7];
static mut TSS: Tss = Tss::zero();
static mut IST_STACK: Stack = Stack([0; IST_SIZE]);

pub fn init() {
    unsafe {
        let tss = &raw mut TSS;
        (*tss).rsp0 = 0;
        (*tss).ist[0] = core::ptr::addr_of_mut!(IST_STACK) as u64 + IST_SIZE as u64;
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

pub fn map_into(root: u64) -> bool {
    let gdt = core::ptr::addr_of!(GDT) as u64;
    let tss = core::ptr::addr_of!(TSS) as u64;
    let ist = core::ptr::addr_of!(IST_STACK) as u64;
    crate::mem::paging::map_supervisor_range(
        root,
        gdt,
        gdt + size_of::<[u64; 7]>() as u64,
        false,
    ) && crate::mem::paging::map_supervisor_range(
        root,
        tss,
        tss + size_of::<Tss>() as u64,
        false,
    ) && crate::mem::paging::map_supervisor_range(
        root,
        ist,
        ist + IST_SIZE as u64,
        false,
    )
}
