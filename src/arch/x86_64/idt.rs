use core::arch::asm;
use core::mem::size_of;

#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    flags: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl Entry {
    const fn zero() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            flags: 0,
            offset_mid: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    fn set(&mut self, handler: u64, selector: u16, flags: u8, ist: u8) {
        self.offset_low = handler as u16;
        self.selector = selector;
        self.ist = ist & 7;
        self.flags = flags;
        self.offset_mid = (handler >> 16) as u16;
        self.offset_high = (handler >> 32) as u32;
    }
}

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

static mut IDT: [Entry; 256] = [Entry::zero(); 256];

pub fn init() {
    unsafe {
        let table = &raw mut IDT as *mut Entry;
        for (vector, handler) in trampoline_stub_table.iter().enumerate() {
            let ist = matches!(vector, 2 | 8 | 18) as u8;
            (*table.add(vector)).set(*handler, 0x08, 0x8e, ist);
        }
        (*table.add(0x80)).set(trampoline_syscall as *const () as u64, 0x08, 0xef, 0);
        (*table.add(0x81)).set(trampoline_int81 as *const () as u64, 0x08, 0xef, 0);

        let pointer = Pointer {
            limit: (size_of::<[Entry; 256]>() - 1) as u16,
            base: table as u64,
        };
        asm!("lidt [{}]", in(reg) &pointer, options(readonly, nostack, preserves_flags));
    }
}

unsafe extern "C" {
    static trampoline_stub_table: [u64; 48];
    fn trampoline_syscall();
    fn trampoline_int81();
}

pub fn map_into(root: u64) -> bool {
    let start = core::ptr::addr_of!(IDT) as u64;
    let end = start + core::mem::size_of::<[Entry; 256]>() as u64;
    crate::mem::paging::map_supervisor_range(root, start, end, false)
}
