use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::io::{rdmsr, wrmsr};

use super::frames;

const PAGE: u64 = 4096;
const GIB: u64 = 1024 * 1024 * 1024;
const ENTRY_COUNT: u64 = 512;
const DIRECT_GIB: u64 = 16;
const EFER: u32 = 0xc000_0080;
const EFER_NX: u64 = 1 << 11;

pub const PRESENT: u64 = 1 << 0;
pub const WRITE: u64 = 1 << 1;
pub const USER: u64 = 1 << 2;
pub const NO_EXECUTE: u64 = 1 << 63;
const HUGE: u64 = 1 << 7;

const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

static KERNEL: AtomicU64 = AtomicU64::new(0);
static CURRENT: AtomicU64 = AtomicU64::new(0);

pub const USER_BASE: u64 = 0x0000_4000_0000_0000;
pub const USER_TOP: u64 = USER_BASE + 0x2000_0000;
pub const USER_STACK_SIZE: u64 = 0x0040_0000;
pub const USER_STACK_TOP: u64 = USER_TOP;
pub const USER_MMAP_BASE: u64 = USER_BASE + 0x1000_0000;
pub const USER_MMAP_LIMIT: u64 = USER_STACK_TOP - USER_STACK_SIZE - 0x0010_0000;
const USER_INDEX: usize = (USER_BASE >> 39) as usize & 0x1ff;

pub fn direct_gib() -> u64 {
    DIRECT_GIB
}

pub fn current_root() -> u64 {
    CURRENT.load(Ordering::Acquire)
}

pub fn new_space() -> Option<u64> {
    let kernel = KERNEL.load(Ordering::Acquire);
    if kernel == 0 {
        return None;
    }
    let root = frames::alloc_frame()?;
    if !crate::arch::x86_64::map_entry_pages(root) {
        return None;
    }
    if !isolated(root) {
        return None;
    }
    Some(root)
}

fn isolated(root: u64) -> bool {
    translate_in(root, 0).is_none()
}

pub fn map_supervisor_range(root: u64, start: u64, end: u64, executable: bool) -> bool {
    let mut page = start & !(PAGE - 1);
    let end = (end + PAGE - 1) & !(PAGE - 1);
    while page < end {
        let flags = if executable {
            PRESENT
        } else {
            PRESENT | WRITE | NO_EXECUTE
        };
        if !map_page_in(root, page, page, flags) {
            return false;
        }
        page += PAGE;
    }
    true
}

pub fn switch_user(root: u64) -> bool {
    if root == 0 {
        return false;
    }
    let kernel = KERNEL.load(Ordering::Acquire);
    if kernel == 0 {
        return false;
    }
    unsafe {
        *entry(kernel, USER_INDEX) = *entry(root, USER_INDEX);
        asm!("mov cr3, {}", in(reg) kernel, options(nostack, preserves_flags));
    }
    CURRENT.store(root, Ordering::Release);
    crate::arch::x86_64::trampoline::set_user_cr3(root);
    true
}

pub fn activate(root: u64) {
    if root == 0 {
        return;
    }
    CURRENT.store(root, Ordering::Release);
    unsafe {
        asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags));
    }
}

pub fn init() -> bool {
    unsafe {
        let efer = rdmsr(EFER);
        if efer & EFER_NX == 0 {
            wrmsr(EFER, efer | EFER_NX);
        }
    }

    let Some(pml4) = frames::alloc_frame() else {
        return false;
    };
    let Some(pdpt) = frames::alloc_frame() else {
        return false;
    };

    for gib in 0..DIRECT_GIB {
        let Some(pd) = frames::alloc_frame() else {
            return false;
        };
        for index in 0..ENTRY_COUNT {
            let phys = gib * GIB + index * 2 * 1024 * 1024;
            unsafe {
                *entry(pd, index as usize) = phys | PRESENT | WRITE | HUGE;
            }
        }
        unsafe {
            *entry(pdpt, gib as usize) = pd | PRESENT | WRITE;
        }
    }

    unsafe {
        *entry(pml4, 0) = pdpt | PRESENT | WRITE;
    }
    KERNEL.store(pml4, Ordering::Release);
    crate::arch::x86_64::trampoline::set_kernel_cr3(pml4);
    activate(pml4);
    selftest()
}

pub fn map_page(virt: u64, phys: u64, flags: u64) -> bool {
    let root = CURRENT.load(Ordering::Acquire);
    map_page_in(root, virt, phys, flags)
}

pub fn map_page_in(root: u64, virt: u64, phys: u64, flags: u64) -> bool {
    if root == 0 {
        return false;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let slot = unsafe { entry(table, index) };
        let value = unsafe { *slot };

        if value & PRESENT == 0 {
            let Some(frame) = frames::alloc_frame() else {
                return false;
            };
            let mut next = PRESENT | WRITE;
            if flags & USER != 0 {
                next |= USER;
            }
            unsafe {
                *slot = frame | next;
            }
            table = frame;
            continue;
        }

        if flags & USER != 0 {
            unsafe {
                *slot |= USER;
            }
        }

        if level == 2 && value & HUGE != 0 {
            let Some(pt) = (unsafe { split_huge(table, index, value, flags & USER != 0) }) else {
                return false;
            };
            table = pt;
            continue;
        }

        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    unsafe {
        *entry(table, index) = (phys & ADDRESS) | flags;
        asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
    }
    true
}

pub fn unmap_page(virt: u64) -> bool {
    let root = CURRENT.load(Ordering::Acquire);
    unmap_page_in(root, virt)
}

pub fn unmap_page_in(root: u64, virt: u64) -> bool {
    if root == 0 {
        return false;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let value = unsafe { *entry(table, index) };
        if value & PRESENT == 0 || (level == 2 && value & HUGE != 0) {
            return false;
        }
        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    let slot = unsafe { entry(table, index) };
    if unsafe { *slot } & PRESENT == 0 {
        return false;
    }
    unsafe {
        *slot = 0;
        asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
    }
    true
}

pub fn take_page_in(root: u64, virt: u64) -> Option<u64> {
    if root == 0 {
        return None;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let value = unsafe { *entry(table, index) };
        if value & PRESENT == 0 || (level == 2 && value & HUGE != 0) {
            return None;
        }
        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    let slot = unsafe { entry(table, index) };
    let value = unsafe { *slot };
    if value & PRESENT == 0 {
        return None;
    }
    unsafe {
        *slot = 0;
        asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
    }
    Some(value & ADDRESS)
}

pub fn protect_page_in(root: u64, virt: u64, flags: u64) -> bool {
    if root == 0 {
        return false;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let value = unsafe { *entry(table, index) };
        if value & PRESENT == 0 || (level == 2 && value & HUGE != 0) {
            return false;
        }
        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    let slot = unsafe { entry(table, index) };
    let value = unsafe { *slot };
    if value & PRESENT == 0 {
        return false;
    }
    unsafe {
        *slot = (value & ADDRESS) | flags;
        asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
    }
    true
}

pub fn translate(virt: u64) -> Option<u64> {
    translate_in(CURRENT.load(Ordering::Acquire), virt)
}

pub fn translate_user(virt: u64) -> Option<u64> {
    translate_user_in(CURRENT.load(Ordering::Acquire), virt)
}

pub fn translate_user_in(root: u64, virt: u64) -> Option<u64> {
    if root == 0 {
        return None;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let value = unsafe { *entry(table, index) };
        if value & PRESENT == 0 || value & USER == 0 {
            return None;
        }
        if level == 2 && value & HUGE != 0 {
            return None;
        }
        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    let value = unsafe { *entry(table, index) };
    if value & PRESENT == 0 || value & USER == 0 {
        None
    } else {
        Some((value & ADDRESS) + (virt & (PAGE - 1)))
    }
}

pub fn translate_in(root: u64, virt: u64) -> Option<u64> {
    if root == 0 {
        return None;
    }

    let mut table = root;
    for level in 0..3 {
        let bits = 39 - level * 9;
        let index = ((virt >> bits) & 0x1ff) as usize;
        let value = unsafe { *entry(table, index) };
        if value & PRESENT == 0 {
            return None;
        }
        if level == 2 && value & HUGE != 0 {
            let base = value & !(2 * 1024 * 1024 - 1);
            return Some(base + (virt & (2 * 1024 * 1024 - 1)));
        }
        table = value & ADDRESS;
    }

    let index = ((virt >> 12) & 0x1ff) as usize;
    let value = unsafe { *entry(table, index) };
    if value & PRESENT == 0 {
        None
    } else {
        Some((value & ADDRESS) + (virt & (PAGE - 1)))
    }
}

pub fn free_space(root: u64) {
    if root == 0 {
        return;
    }

    for pml4_index in 0..512usize {
        let pml4_val = unsafe { *((root as *const u64).add(pml4_index)) };
        if pml4_val & PRESENT == 0 {
            continue;
        }
        let pdpt = pml4_val & ADDRESS;

        for pdpt_index in 0..512usize {
            let pdpt_val = unsafe { *((pdpt as *const u64).add(pdpt_index)) };
            if pdpt_val & PRESENT == 0 {
                continue;
            }
            let pd = pdpt_val & ADDRESS;

            for pd_index in 0..512usize {
                let pd_val = unsafe { *((pd as *const u64).add(pd_index)) };
                if pd_val & PRESENT == 0 {
                    continue;
                }
                if pd_val & HUGE != 0 {
                    continue;
                }
                let pt = pd_val & ADDRESS;

                for pt_index in 0..512usize {
                    let pt_val = unsafe { *((pt as *const u64).add(pt_index)) };
                    if pt_val & PRESENT == 0 {
                        continue;
                    }
                    let phys = pt_val & ADDRESS;
                    let virt = (pml4_index as u64) << 39
                        | (pdpt_index as u64) << 30
                        | (pd_index as u64) << 21
                        | (pt_index as u64) << 12;
                    if virt != phys {
                        frames::free_frame(phys);
                    }
                }
                frames::free_frame(pt);
            }
            frames::free_frame(pd);
        }
        frames::free_frame(pdpt);
    }
    frames::free_frame(root);
}

pub fn describe() -> (u64, u64) {
    (DIRECT_GIB, CURRENT.load(Ordering::Acquire))
}

fn selftest() -> bool {
    let Some(frame) = frames::alloc_frame() else {
        return false;
    };
    let virt = USER_BASE;
    let flags = PRESENT | WRITE | USER;

    if !map_page(virt, frame, flags) {
        return false;
    }

    unsafe {
        let slot = virt as *mut u64;
        slot.write_volatile(0x5048_524f_4e49_5801);
        if slot.read_volatile() != 0x5048_524f_4e49_5801 {
            return false;
        }
    }

    let mapped = translate(virt) == Some(frame);
    let removed = unmap_page(virt);
    mapped && removed && translate(virt).is_none()
}

unsafe fn entry(table: u64, index: usize) -> *mut u64 {
    unsafe { (table as *mut u64).add(index) }
}

unsafe fn split_huge(pd: u64, index: usize, value: u64, user: bool) -> Option<u64> {
    let pt = frames::alloc_frame()?;
    let base = value & !(2 * 1024 * 1024 - 1);
    let flags = (value & 0xfff) & !HUGE;

    for slot in 0..ENTRY_COUNT {
        unsafe {
            *entry(pt, slot as usize) = (base + slot * PAGE) | flags;
        }
    }

    let mut table_flags = PRESENT | WRITE;
    if user {
        table_flags |= USER;
    }
    unsafe {
        *entry(pd, index) = pt | table_flags;
    }
    Some(pt)
}
