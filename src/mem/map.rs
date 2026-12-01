use core::sync::atomic::{AtomicUsize, Ordering};

use crate::uefi::{self, MemoryDescriptor};

const PAGE_SIZE: u64 = 4096;
const MAP_WORDS: usize = 4096;

static mut MAP: [u64; MAP_WORDS] = [0; MAP_WORDS];
static MAP_SIZE: AtomicUsize = AtomicUsize::new(0);
static MAP_DESCRIPTOR_SIZE: AtomicUsize = AtomicUsize::new(0);

pub fn capture() -> Option<usize> {
    let bs = uefi::boot_services();
    if bs.is_null() {
        return None;
    }

    unsafe {
        let mut size = MAP_WORDS * 8;
        let mut key = 0usize;
        let mut descriptor_size = 0usize;
        let mut version = 0u32;
        let buffer = &raw mut MAP as *mut MemoryDescriptor;
        let status = ((*bs).get_memory_map)(
            &mut size,
            buffer,
            &mut key,
            &mut descriptor_size,
            &mut version,
        );
        if uefi::is_error(status) || descriptor_size == 0 {
            return None;
        }
        MAP_SIZE.store(size, Ordering::Release);
        MAP_DESCRIPTOR_SIZE.store(descriptor_size, Ordering::Release);
        Some(key)
    }
}

pub fn for_each(mut visit: impl FnMut(&MemoryDescriptor)) {
    let size = MAP_SIZE.load(Ordering::Acquire);
    let descriptor_size = MAP_DESCRIPTOR_SIZE.load(Ordering::Acquire);
    if size == 0 || descriptor_size == 0 {
        return;
    }

    unsafe {
        let base = &raw const MAP as *const u8;
        let mut offset = 0usize;
        while offset + descriptor_size <= size {
            let descriptor = &*(base.add(offset) as *const MemoryDescriptor);
            visit(descriptor);
            offset += descriptor_size;
        }
    }
}

pub fn print_summary() {
    let mut usable = 0u64;
    let mut mapped = 0u64;
    let mut regions = 0usize;

    for_each(|descriptor| {
        let bytes = descriptor.number_of_pages * PAGE_SIZE;
        mapped += bytes;
        match descriptor.kind {
            1 | 2 | 3 | 4 | 7 => usable += bytes,
            _ => {}
        }
        regions += 1;
    });

    if regions == 0 {
        println!("memory: no firmware map");
        return;
    }

    println!(
        "memory: {} MiB usable of {} MiB mapped in {} regions",
        usable / (1024 * 1024),
        mapped / (1024 * 1024),
        regions
    );
}
