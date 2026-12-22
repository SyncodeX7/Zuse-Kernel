use alloc::string::String;
use alloc::vec::Vec;

use crate::elf::Loaded;
use crate::mem::{frames, paging};
use crate::random;

const PAGE: u64 = 4096;

pub const PROT_READ: u64 = 1;
pub const PROT_WRITE: u64 = 2;
pub const PROT_EXEC: u64 = 4;

const MAP_FIXED: u64 = 0x10;
const MAP_ANONYMOUS: u64 = 0x20;

const MREMAP_MAYMOVE: u64 = 1;
const MREMAP_FIXED: u64 = 2;

pub const EINVAL: isize = -22;
pub const ENOMEM: isize = -12;
pub const ENODEV: isize = -19;

#[derive(Clone, Copy)]
pub struct Vma {
    pub start: u64,
    pub end: u64,
    pub prot: u64,
}

pub struct Memory {
    pub brk_start: u64,
    pub brk_end: u64,
    pub vmaps: Vec<Vma>,
    pub fs_base: u64,
    pub gs_base: u64,
    pub tid_address: u64,
}

impl Memory {
    pub fn new(end: u64) -> Self {
        let start = align_up(end);
        Self {
            brk_start: start,
            brk_end: start,
            vmaps: Vec::new(),
            fs_base: 0,
            gs_base: 0,
            tid_address: 0,
        }
    }
}

pub fn align_up(value: u64) -> u64 {
    (value + PAGE - 1) & !(PAGE - 1)
}

fn align_up_checked(value: u64) -> Option<u64> {
    value.checked_add(PAGE - 1).map(|value| value & !(PAGE - 1))
}

fn page_flags(prot: u64) -> Option<u64> {
    if prot & !7 != 0 {
        return None;
    }
    if prot & PROT_WRITE != 0 && prot & PROT_EXEC != 0 {
        return None;
    }
    if prot == 0 {
        return Some(paging::PRESENT | paging::NO_EXECUTE);
    }
    let mut flags = paging::PRESENT | paging::USER;
    if prot & PROT_WRITE != 0 {
        flags |= paging::WRITE;
    }
    if prot & PROT_EXEC == 0 {
        flags |= paging::NO_EXECUTE;
    }
    Some(flags)
}

fn map_range(root: u64, start: u64, end: u64, prot: u64) -> bool {
    let Some(flags) = page_flags(prot) else {
        return false;
    };
    let mut page = start;
    while page < end {
        if paging::translate_in(root, page).is_some() {
            if !paging::protect_page_in(root, page, flags) {
                return false;
            }
        } else {
            let Some(frame) = frames::alloc_frame() else {
                return false;
            };
            if !paging::map_page_in(root, page, frame, flags) {
                frames::free_frame(frame);
                return false;
            }
        }
        page += PAGE;
    }
    true
}

fn unmap_range(root: u64, start: u64, end: u64) {
    let mut page = start;
    while page < end {
        if let Some(frame) = paging::take_page_in(root, page) {
            frames::free_frame(frame);
        }
        page += PAGE;
    }
}

fn set_prot_range(root: u64, start: u64, end: u64, prot: u64) -> bool {
    map_range(root, start, end, prot)
}

fn vma_clear_range(memory: &mut Memory, start: u64, end: u64) {
    let mut kept = Vec::new();
    for vma in memory.vmaps.drain(..) {
        if vma.end <= start || vma.start >= end {
            kept.push(vma);
        } else {
            if vma.start < start {
                kept.push(Vma {
                    start: vma.start,
                    end: start,
                    prot: vma.prot,
                });
            }
            if vma.end > end {
                kept.push(Vma {
                    start: end,
                    end: vma.end,
                    prot: vma.prot,
                });
            }
        }
    }
    memory.vmaps = kept;
}

fn merge_vmas(memory: &mut Memory) {
    let mut index = 0usize;
    while index + 1 < memory.vmaps.len() {
        if memory.vmaps[index].end == memory.vmaps[index + 1].start
            && memory.vmaps[index].prot == memory.vmaps[index + 1].prot
        {
            let next = memory.vmaps.remove(index + 1);
            memory.vmaps[index].end = next.end;
        } else {
            index += 1;
        }
    }
}

fn vma_add(memory: &mut Memory, start: u64, end: u64, prot: u64) {
    if start >= end {
        return;
    }
    let mut index = 0usize;
    while index < memory.vmaps.len() && memory.vmaps[index].start < start {
        index += 1;
    }
    memory.vmaps.insert(index, Vma { start, end, prot });
    merge_vmas(memory);
}

fn overlaps(memory: &Memory, start: u64, end: u64) -> bool {
    memory
        .vmaps
        .iter()
        .any(|vma| vma.end > start && vma.start < end)
}

fn covered(memory: &Memory, start: u64, end: u64) -> bool {
    let mut cursor = start;
    for vma in &memory.vmaps {
        if vma.end <= cursor {
            continue;
        }
        if vma.start > cursor {
            return false;
        }
        if vma.end > cursor {
            cursor = vma.end;
        }
        if cursor >= end {
            return true;
        }
    }
    cursor >= end
}

fn allocate_gap(memory: &Memory, size: u64) -> Option<u64> {
    if size == 0 || size > paging::USER_MMAP_LIMIT - paging::USER_MMAP_BASE {
        return None;
    }
    let mut end = paging::USER_MMAP_LIMIT;
    for vma in memory.vmaps.iter().rev() {
        if vma.start >= paging::USER_MMAP_LIMIT || vma.end <= paging::USER_MMAP_BASE {
            continue;
        }
        if vma.end <= end {
            let gap_start = vma.end.max(paging::USER_MMAP_BASE);
            if end >= gap_start && end - gap_start >= size {
                return Some(end - size);
            }
            if vma.start < end {
                end = vma.start;
            }
        } else if vma.start < end {
            end = vma.start;
        }
        if end < paging::USER_MMAP_BASE + size {
            return None;
        }
    }
    if end >= paging::USER_MMAP_BASE && end - paging::USER_MMAP_BASE >= size {
        Some(end - size)
    } else {
        None
    }
}

fn below_stack(end: u64) -> bool {
    end <= paging::USER_STACK_TOP - paging::USER_STACK_SIZE
}

pub fn mmap(
    root: u64,
    memory: &mut Memory,
    address: u64,
    length: u64,
    prot: u64,
    flags: u64,
) -> isize {
    if length == 0 || prot & !7 != 0 {
        return EINVAL;
    }
    if prot & PROT_WRITE != 0 && prot & PROT_EXEC != 0 {
        return EINVAL;
    }
    if flags & MAP_ANONYMOUS == 0 {
        return ENODEV;
    }
    let Some(size) = align_up_checked(length) else {
        return EINVAL;
    };
    let target = if flags & MAP_FIXED != 0 {
        if address == 0 || address & (PAGE - 1) != 0 {
            return EINVAL;
        }
        let Some(end) = address.checked_add(size) else {
            return EINVAL;
        };
        if address < paging::USER_BASE || !below_stack(end) {
            return EINVAL;
        }
        unmap_range(root, address, end);
        vma_clear_range(memory, address, end);
        address
    } else {
        match allocate_gap(memory, size) {
            Some(address) => address,
            None => return ENOMEM,
        }
    };
    let Some(end) = target.checked_add(size) else {
        return EINVAL;
    };
    if !map_range(root, target, end, prot) {
        unmap_range(root, target, end);
        return ENOMEM;
    }
    vma_add(memory, target, end, prot);
    target as isize
}

pub fn munmap(root: u64, memory: &mut Memory, address: u64, length: u64) -> isize {
    if address & (PAGE - 1) != 0 || length == 0 {
        return EINVAL;
    }
    let Some(size) = align_up_checked(length) else {
        return EINVAL;
    };
    let Some(end) = address.checked_add(size) else {
        return EINVAL;
    };
    if address < paging::USER_BASE || end > paging::USER_TOP {
        return EINVAL;
    }
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for vma in &memory.vmaps {
        let start = vma.start.max(address);
        let stop = vma.end.min(end);
        if start < stop {
            ranges.push((start, stop));
        }
    }
    for (start, stop) in ranges {
        unmap_range(root, start, stop);
    }
    vma_clear_range(memory, address, end);
    0
}

pub fn mprotect(root: u64, memory: &mut Memory, address: u64, length: u64, prot: u64) -> isize {
    if address & (PAGE - 1) != 0 || length == 0 || prot & !7 != 0 {
        return EINVAL;
    }
    if prot & PROT_WRITE != 0 && prot & PROT_EXEC != 0 {
        return EINVAL;
    }
    let Some(size) = align_up_checked(length) else {
        return EINVAL;
    };
    let Some(end) = address.checked_add(size) else {
        return EINVAL;
    };
    if address < paging::USER_BASE || end > paging::USER_TOP {
        return EINVAL;
    }
    if !covered(memory, address, end) {
        return ENOMEM;
    }
    let mut updated = Vec::new();
    for vma in memory.vmaps.drain(..) {
        if vma.end <= address || vma.start >= end {
            updated.push(vma);
        } else {
            if vma.start < address {
                updated.push(Vma {
                    start: vma.start,
                    end: address,
                    prot: vma.prot,
                });
            }
            let start = vma.start.max(address);
            let stop = vma.end.min(end);
            if start < stop {
                updated.push(Vma {
                    start,
                    end: stop,
                    prot,
                });
            }
            if vma.end > end {
                updated.push(Vma {
                    start: end,
                    end: vma.end,
                    prot: vma.prot,
                });
            }
        }
    }
    memory.vmaps = updated;
    merge_vmas(memory);
    if !set_prot_range(root, address, end, prot) {
        return ENOMEM;
    }
    0
}

pub fn mremap(
    root: u64,
    memory: &mut Memory,
    old_address: u64,
    old_length: u64,
    new_length: u64,
    flags: u64,
    new_address: u64,
) -> isize {
    if old_address & (PAGE - 1) != 0 || old_length == 0 || new_length == 0 {
        return EINVAL;
    }
    if flags & !(MREMAP_MAYMOVE | MREMAP_FIXED) != 0 {
        return EINVAL;
    }
    if flags & MREMAP_FIXED != 0 && flags & MREMAP_MAYMOVE == 0 {
        return EINVAL;
    }
    let Some(old_size) = align_up_checked(old_length) else {
        return EINVAL;
    };
    let Some(new_size) = align_up_checked(new_length) else {
        return EINVAL;
    };
    let Some(old_end) = old_address.checked_add(old_size) else {
        return EINVAL;
    };
    let Some(index) = memory
        .vmaps
        .iter()
        .position(|vma| vma.start <= old_address && old_end <= vma.end)
    else {
        return ENOMEM;
    };
    let prot = memory.vmaps[index].prot;

    if new_size <= old_size {
        let keep_end = old_address + new_size;
        unmap_range(root, keep_end, old_end);
        vma_clear_range(memory, keep_end, old_end);
        return old_address as isize;
    }

    let extra = new_size - old_size;
    let Some(grow_end) = old_end.checked_add(extra) else {
        return ENOMEM;
    };
    let can_grow = grow_end <= paging::USER_STACK_TOP - paging::USER_STACK_SIZE
        && !overlaps(memory, old_end, grow_end);
    if can_grow {
        if !map_range(root, old_end, grow_end, prot) {
            unmap_range(root, old_end, grow_end);
            return ENOMEM;
        }
        vma_add(memory, old_end, grow_end, prot);
        return old_address as isize;
    }

    if flags & MREMAP_MAYMOVE == 0 {
        return ENOMEM;
    }

    let destination = if flags & MREMAP_FIXED != 0 {
        if new_address == 0 || new_address & (PAGE - 1) != 0 {
            return EINVAL;
        }
        let Some(end) = new_address.checked_add(new_size) else {
            return EINVAL;
        };
        if new_address < paging::USER_BASE || !below_stack(end) {
            return EINVAL;
        }
        if new_address < old_end && old_address < end {
            return EINVAL;
        }
        unmap_range(root, new_address, end);
        vma_clear_range(memory, new_address, end);
        new_address
    } else {
        match allocate_gap(memory, new_size) {
            Some(address) => address,
            None => return ENOMEM,
        }
    };

    if !map_range(root, destination, destination + new_size, prot) {
        unmap_range(root, destination, destination + new_size);
        return ENOMEM;
    }
    let mut offset = 0u64;
    while offset < old_size {
        if let Some(old_phys) = paging::translate_in(root, old_address + offset)
            && let Some(new_phys) = paging::translate_in(root, destination + offset)
        {
            unsafe {
                core::ptr::copy_nonoverlapping(
                    old_phys as *const u8,
                    new_phys as *mut u8,
                    PAGE as usize,
                );
            }
        }
        offset += PAGE;
    }
    vma_add(memory, destination, destination + new_size, prot);
    unmap_range(root, old_address, old_end);
    vma_clear_range(memory, old_address, old_end);
    destination as isize
}

pub fn brk(root: u64, memory: &mut Memory, address: u64) -> u64 {
    if memory.brk_start == 0 {
        return 0;
    }
    if address == 0 || address < memory.brk_start {
        return memory.brk_end;
    }
    if address > paging::USER_MMAP_BASE {
        return memory.brk_end;
    }
    let old_end = align_up(memory.brk_end);
    let new_end = align_up(address);
    if new_end > old_end {
        if !map_range(root, old_end, new_end, PROT_READ | PROT_WRITE) {
            unmap_range(root, old_end, new_end);
            return memory.brk_end;
        }
    } else if new_end < old_end {
        unmap_range(root, new_end, old_end);
    }
    memory.brk_end = address;
    memory.brk_end
}

pub fn write(root: u64, mut address: u64, data: &[u8]) -> bool {
    let mut offset = 0usize;
    while offset < data.len() {
        let page = address & !(PAGE - 1);
        let Some(phys) = paging::translate_in(root, page) else {
            return false;
        };
        let page_offset = (address & (PAGE - 1)) as usize;
        let count = (PAGE as usize - page_offset).min(data.len() - offset);
        unsafe {
            core::ptr::copy_nonoverlapping(
                data.as_ptr().add(offset),
                (phys + page_offset as u64) as *mut u8,
                count,
            );
        }
        offset += count;
        address += count as u64;
    }
    true
}

pub fn write_u64(root: u64, address: u64, value: u64) -> bool {
    write(root, address, &value.to_le_bytes())
}

pub fn map_stack(root: u64, top: u64, size: u64) -> bool {
    let start = top - size + PAGE;
    map_range(root, start, top, PROT_READ | PROT_WRITE)
}

pub fn build_linux_stack(
    root: u64,
    loaded: &Loaded,
    argv: &[String],
    path: &str,
    stack_size: u64,
) -> Option<u64> {
    let floor = paging::USER_STACK_TOP - stack_size + PAGE;
    let mut cursor = paging::USER_STACK_TOP - 16;
    let mut pointers = Vec::new();

    for arg in argv {
        let bytes = arg.as_bytes();
        let length = bytes.len() as u64 + 1;
        let start = cursor.checked_sub(length)?;
        if start < floor
            || !write(root, start, bytes)
            || !write(root, start + bytes.len() as u64, &[0])
        {
            return None;
        }
        pointers.push(start);
        cursor = start;
    }

    let platform = b"x86_64";
    let platform_start = cursor.checked_sub(platform.len() as u64 + 1)?;
    if platform_start < floor
        || !write(root, platform_start, platform)
        || !write(root, platform_start + platform.len() as u64, &[0])
    {
        return None;
    }
    cursor = platform_start;

    let execfn = path.as_bytes();
    let execfn_start = cursor.checked_sub(execfn.len() as u64 + 1)?;
    if execfn_start < floor
        || !write(root, execfn_start, execfn)
        || !write(root, execfn_start + execfn.len() as u64, &[0])
    {
        return None;
    }
    cursor = execfn_start;

    cursor &= !15;
    cursor = cursor.checked_sub(16)?;
    if cursor < floor {
        return None;
    }
    let mut random_bytes = [0u8; 16];
    random::fill(&mut random_bytes);
    if !write(root, cursor, &random_bytes) {
        return None;
    }
    let random_address = cursor;

    let auxv: [(u64, u64); 18] = [
        (3, loaded.phdr),
        (4, loaded.phentsize),
        (5, loaded.phnum),
        (6, PAGE),
        (7, 0),
        (8, 0),
        (9, loaded.entry),
        (11, 0),
        (12, 0),
        (13, 0),
        (14, 0),
        (15, platform_start),
        (16, 0),
        (17, 100),
        (23, 0),
        (25, random_address),
        (31, execfn_start),
        (0, 0),
    ];
    let total_words = 1 + pointers.len() + 1 + 1 + auxv.len() * 2;
    let total_bytes = (total_words * 8) as u64;
    let stack_pointer = cursor.checked_sub(total_bytes)? & !15;
    if stack_pointer < floor {
        return None;
    }

    let mut position = stack_pointer;
    if !write_u64(root, position, pointers.len() as u64) {
        return None;
    }
    position += 8;
    for pointer in pointers {
        if !write_u64(root, position, pointer) {
            return None;
        }
        position += 8;
    }
    if !write_u64(root, position, 0) || !write_u64(root, position + 8, 0) {
        return None;
    }
    position += 16;
    for (kind, value) in auxv {
        if !write_u64(root, position, kind) || !write_u64(root, position + 8, value) {
            return None;
        }
        position += 16;
    }
    Some(stack_pointer)
}
