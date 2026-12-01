use alloc::vec::Vec;

use crate::mem::{frames, paging};

const PT_LOAD: u32 = 1;
const PF_WRITE: u32 = 2;
const PAGE: u64 = 4096;

pub const USER_LIMIT: u64 = paging::USER_BASE + 0x0040_0000;

pub fn load(image: &[u8], root: u64) -> Option<u64> {
    if image.len() < 64 || &image[0..4] != b"\x7fELF" {
        return None;
    }
    if image[4] != 2 || image[5] != 1 {
        return None;
    }

    let machine = read16(image, 18)?;
    if machine != 62 {
        return None;
    }

    let entry = read64(image, 24)?;
    let phoff = read64(image, 32)? as usize;
    let phentsize = read16(image, 54)? as usize;
    let phnum = read16(image, 56)? as usize;
    if phentsize < 56 {
        return None;
    }

    let mut pages: Vec<(u64, u64, u64)> = Vec::new();

    for index in 0..phnum {
        let base = phoff.checked_add(index.checked_mul(phentsize)?)?;
        let header = image.get(base..base + 56)?;
        let kind = read32(header, 0)?;
        if kind != PT_LOAD {
            continue;
        }
        let flags = read32(header, 4)?;
        let offset = read64(header, 8)? as usize;
        let vaddr = read64(header, 16)?;
        let filesz = read64(header, 32)? as usize;
        let memsz = read64(header, 40)? as usize;

        if filesz > memsz || offset.checked_add(filesz)? > image.len() {
            return None;
        }
        let end = vaddr.checked_add(memsz as u64)?;
        if vaddr < paging::USER_BASE || end > USER_LIMIT {
            return None;
        }

        let mut page = vaddr & !(PAGE - 1);
        while page < end {
            let slot = match pages.iter().position(|(mapped, _, _)| *mapped == page) {
                Some(existing) => existing,
                None => {
                    let frame = frames::alloc_frame()?;
                    pages.push((page, frame, paging::PRESENT | paging::USER));
                    pages.len() - 1
                }
            };

            if flags & PF_WRITE != 0 {
                pages[slot].2 |= paging::WRITE;
            }

            let frame = pages[slot].1;
            let copy_start = page.max(vaddr);
            let copy_end = (page + PAGE).min(vaddr + filesz as u64);
            if copy_start < copy_end {
                let from = offset + (copy_start - vaddr) as usize;
                let to = frame + (copy_start - page);
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        image.as_ptr().add(from),
                        to as *mut u8,
                        (copy_end - copy_start) as usize,
                    );
                }
            }

            page += PAGE;
        }
    }

    for (virt, frame, flags) in pages {
        if !paging::map_page_in(root, virt, frame, flags) {
            return None;
        }
    }

    Some(entry)
}

fn read16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read64(data: &[u8], offset: usize) -> Option<u64> {
    let bytes = data.get(offset..offset + 8)?;
    Some(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}
