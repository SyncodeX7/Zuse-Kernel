use alloc::vec::Vec;

use crate::mem::{frames, paging};

const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;
const PF_WRITE: u32 = 2;
const PAGE: u64 = 4096;

pub const USER_LIMIT: u64 = paging::USER_MMAP_BASE;

struct Page {
    address: u64,
    frame: u64,
    writable: bool,
    executable: bool,
}

pub struct Loaded {
    pub entry: u64,
    pub phdr: u64,
    pub phentsize: u64,
    pub phnum: u64,
    pub end: u64,
    pub linux: bool,
}

pub fn load(image: &[u8], root: u64) -> Option<Loaded> {
    if image.len() < 64 || &image[0..4] != b"\x7fELF" {
        return None;
    }
    if image[4] != 2 || image[5] != 1 {
        return None;
    }
    let kind = read16(image, 16)?;
    if kind != 2 && kind != 3 {
        return None;
    }
    if read16(image, 18)? != 62 {
        return None;
    }
    if read32(image, 20)? != 1 {
        return None;
    }

    let base = if kind == 3 { paging::USER_BASE } else { 0 };
    let linux = image[7] == 3 || kind == 3;
    let entry = base.checked_add(read64(image, 24)?)?;
    let phoff = read64(image, 32)?;
    let phentsize = read16(image, 54)? as u64;
    let phnum = read16(image, 56)? as usize;
    if phentsize < 56 || phnum == 0 {
        return None;
    }

    let mut pages: Vec<Page> = Vec::new();
    let mut loaded = false;
    let mut phdr = 0u64;
    let mut end = 0u64;

    for index in 0..phnum {
        let header_offset = phoff.checked_add((index as u64).checked_mul(phentsize)?)? as usize;
        let header = image.get(header_offset..header_offset + 56)?;
        if read32(header, 0)? != PT_LOAD {
            continue;
        }
        loaded = true;

        let flags = read32(header, 4)?;
        let offset = read64(header, 8)?;
        let raw_vaddr = read64(header, 16)?;
        let filesz = read64(header, 32)?;
        let memsz = read64(header, 40)?;
        let align = read64(header, 48)?;

        if filesz > memsz || offset.checked_add(filesz)? > image.len() as u64 {
            return None;
        }
        if align > 1 {
            if !align.is_power_of_two() {
                return None;
            }
            if raw_vaddr % align != offset % align {
                return None;
            }
        }

        let vaddr = base.checked_add(raw_vaddr)?;
        let segment_end = vaddr.checked_add(memsz)?;
        if vaddr < paging::USER_BASE || segment_end > USER_LIMIT {
            return None;
        }
        if end < segment_end {
            end = segment_end;
        }
        if phdr == 0
            && phoff >= offset
            && phoff.checked_add(phnum as u64 * phentsize)? <= offset.checked_add(filesz)?
        {
            phdr = vaddr + (phoff - offset);
        }

        let writable = flags & PF_WRITE != 0;
        let executable = flags & PF_X != 0;
        if writable && executable {
            return None;
        }

        let mut page = vaddr & !(PAGE - 1);
        while page < segment_end {
            let slot = match pages.iter().position(|entry| entry.address == page) {
                Some(existing) => existing,
                None => {
                    let frame = frames::alloc_frame()?;
                    pages.push(Page {
                        address: page,
                        frame,
                        writable: false,
                        executable: false,
                    });
                    pages.len() - 1
                }
            };
            pages[slot].writable |= writable;
            pages[slot].executable |= executable;

            let frame = pages[slot].frame;
            let copy_start = page.max(vaddr);
            let copy_end = (page + PAGE).min(vaddr + filesz);
            if copy_start < copy_end {
                let from = (offset + (copy_start - vaddr)) as usize;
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

    if !loaded {
        return None;
    }

    let entry_page = entry & !(PAGE - 1);
    let entry_ok = pages
        .iter()
        .any(|page| page.address == entry_page && page.executable);
    if !entry_ok {
        return None;
    }

    for page in &pages {
        if page.writable && page.executable {
            return None;
        }
    }

    for page in pages {
        let mut flags = paging::PRESENT | paging::USER;
        if page.writable {
            flags |= paging::WRITE;
        }
        if !page.executable {
            flags |= paging::NO_EXECUTE;
        }
        if !paging::map_page_in(root, page.address, page.frame, flags) {
            return None;
        }
    }

    if linux && phdr == 0 {
        return None;
    }

    Some(Loaded {
        entry,
        phdr,
        phentsize,
        phnum: phnum as u64,
        end,
        linux,
    })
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
