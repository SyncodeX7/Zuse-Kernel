use crate::mem::paging;
use crate::uefi;

const PAGE: u64 = 4096;

const MEM_EXECUTE: u32 = 0x2000_0000;
const MEM_WRITE: u32 = 0x8000_0000;

fn read_u16(addr: u64) -> u16 {
    unsafe {
        let bytes = core::slice::from_raw_parts(addr as *const u8, 2);
        u16::from_le_bytes([bytes[0], bytes[1]])
    }
}

fn read_u32(addr: u64) -> u32 {
    unsafe {
        let bytes = core::slice::from_raw_parts(addr as *const u8, 4);
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }
}

pub fn apply() {
    let Some((base, size)) = uefi::loaded_image() else {
        return;
    };
    if base == 0 || size < 64 {
        return;
    }

    let e_lfanew = read_u32(base + 0x3c) as usize;
    if e_lfanew < 64 || base + e_lfanew as u64 + 240 > base + size {
        return;
    }

    let pe = base + e_lfanew as u64;
    if read_u32(pe) != 0x0000_4550 {
        return;
    }

    let coff = pe + 4;
    let num_sections = read_u16(coff + 2) as usize;
    let opt_header_size = read_u16(coff + 16) as usize;

    let opt = coff + 20;
    if read_u16(opt) != 0x20b {
        return;
    }

    let sections_ptr = base + e_lfanew as u64 + 4 + 20 + opt_header_size as u64;
    let kernel = paging::current_root();

    let mut mapped = 0u64;
    for i in 0..num_sections {
        let sec = sections_ptr + i as u64 * 40;
        let vaddr = read_u32(sec + 12) as u64;
        let vsize = read_u32(sec + 8) as u64;
        let chars = read_u32(sec + 36);

        if vaddr >= size {
            continue;
        }
        let exec = chars & MEM_EXECUTE != 0;
        let writable = chars & MEM_WRITE != 0;

        let start = vaddr;
        let end = start + vsize;
        let actual_end = end.min(size);

        let mut page = start & !(PAGE - 1);
        let end_page = (actual_end + PAGE - 1) & !(PAGE - 1);
        while page < end_page {
            let phys = base + page;
            let mut flags = paging::PRESENT;
            if exec {
            } else if writable {
                flags |= paging::WRITE | paging::NO_EXECUTE;
            } else {
                flags |= paging::NO_EXECUTE;
            }
            if paging::map_page_in(kernel, base + page, phys, flags) {
                mapped += 1;
            }
            page += PAGE;
        }
    }

    if mapped > 0 {
        println!("kernel wx: {} pages mapped", mapped);
    }
}
