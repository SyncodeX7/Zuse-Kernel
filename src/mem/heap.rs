use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::uefi::{self, Status};

const HEAP_PAGES: usize = 16384;
const HEADER: usize = 16;
const RESERVE: usize = 32;
const MIN_BLOCK: usize = 32;

#[repr(C)]
struct Block {
    size: usize,
    free: usize,
}

pub struct Heap;

impl Heap {
    pub const fn new() -> Self {
        Self
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicUsize = AtomicUsize::new(0);
static LOCK: AtomicBool = AtomicBool::new(false);

pub fn init() -> Result<usize, Status> {
    let bs = uefi::boot_services();
    if bs.is_null() {
        return Err(usize::MAX);
    }

    let mut address: u64 = 0;
    let status = unsafe { ((*bs).allocate_pages)(0, 2, HEAP_PAGES, &mut address) };
    if uefi::is_error(status) {
        return Err(status);
    }

    let bytes = HEAP_PAGES * 4096;
    let base = address as usize;
    unsafe {
        let first = base as *mut Block;
        (*first).size = bytes;
        (*first).free = 1;
    }

    BASE.store(base, Ordering::Release);
    SIZE.store(bytes, Ordering::Release);
    Ok(bytes)
}

pub fn base() -> usize {
    BASE.load(Ordering::Acquire)
}

pub fn size() -> usize {
    SIZE.load(Ordering::Acquire)
}

pub fn used() -> usize {
    lock();
    let mut used = 0usize;
    let mut offset = 0usize;
    let base = BASE.load(Ordering::Relaxed);
    let size = SIZE.load(Ordering::Relaxed);

    while offset + HEADER <= size {
        let block = unsafe { &*((base + offset) as *const Block) };
        if block.size < HEADER || !block.size.is_multiple_of(16) || offset + block.size > size {
            break;
        }
        if block.free == 0 {
            used += block.size;
        }
        offset += block.size;
    }

    unlock();
    used
}

fn lock() {
    while LOCK
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock() {
    LOCK.store(false, Ordering::Release);
}

fn align_up(value: usize, align: usize) -> Option<usize> {
    value
        .checked_add(align - 1)
        .map(|value| value & !(align - 1))
}

unsafe fn coalesce(base: usize, size: usize) {
    let mut offset = 0usize;

    while offset + HEADER <= size {
        let block = unsafe { &mut *((base + offset) as *mut Block) };
        if block.size < HEADER || !block.size.is_multiple_of(16) || offset + block.size > size {
            return;
        }

        if block.free != 0 {
            let mut next = offset + block.size;
            while next + HEADER <= size {
                let neighbour = unsafe { &mut *((base + next) as *mut Block) };
                if neighbour.size < HEADER || neighbour.free == 0 {
                    break;
                }
                block.size += neighbour.size;
                next = offset + block.size;
            }
        }

        offset += block.size;
    }
}

unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == 0 {
            return null_mut();
        }

        lock();

        let base = BASE.load(Ordering::Relaxed);
        let size = SIZE.load(Ordering::Relaxed);
        if base == 0 || size == 0 {
            unlock();
            return null_mut();
        }

        let mut offset = 0usize;
        while offset + HEADER <= size {
            let block = unsafe { &mut *((base + offset) as *mut Block) };
            if block.size < HEADER || !block.size.is_multiple_of(16) || offset + block.size > size {
                break;
            }

            if block.free != 0 {
                let start = base + offset;
                let data = match align_up(start + RESERVE, layout.align()) {
                    Some(value) => value,
                    None => break,
                };
                let needed = match (data - start).checked_add(layout.size()) {
                    Some(value) => value,
                    None => break,
                };
                let used = match align_up(needed, 16) {
                    Some(value) => value,
                    None => break,
                };

                if used >= MIN_BLOCK && used <= block.size {
                    if block.size - used >= MIN_BLOCK {
                        let rest = unsafe { &mut *((start + used) as *mut Block) };
                        rest.size = block.size - used;
                        rest.free = 1;
                        block.size = used;
                    }
                    block.free = 0;
                    unsafe {
                        *((data - 16) as *mut usize) = start;
                    }
                    unlock();
                    return data as *mut u8;
                }
            }

            offset += block.size;
        }

        unlock();
        null_mut()
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        if ptr.is_null() {
            return;
        }

        lock();

        let base = BASE.load(Ordering::Relaxed);
        let size = SIZE.load(Ordering::Relaxed);
        if base == 0 || size == 0 {
            unlock();
            return;
        }

        let start = unsafe { *((ptr as *mut usize).sub(2)) };
        if start < base || start >= base + size || !(start - base).is_multiple_of(16) {
            unlock();
            return;
        }

        let header = unsafe { &mut *(start as *mut Block) };
        if header.size < HEADER || !header.size.is_multiple_of(16) {
            unlock();
            return;
        }

        header.free = 1;
        unsafe {
            coalesce(base, size);
        }
        unlock();
    }
}
