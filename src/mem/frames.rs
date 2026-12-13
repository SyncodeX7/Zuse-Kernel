use crate::sync::SpinLock;

const PAGE_SIZE: u64 = 4096;
const MAX_REGIONS: usize = 64;
const MAX_FREE: usize = 4096;
const LOW_MEMORY: u64 = 0x10_0000;

struct Allocator {
    regions: [(u64, u64); MAX_REGIONS],
    count: usize,
    index: usize,
    next: u64,
}

struct FreeList {
    frames: [u64; MAX_FREE],
    count: usize,
}

static ALLOCATOR: SpinLock<Allocator> = SpinLock::new(Allocator {
    regions: [(0, 0); MAX_REGIONS],
    count: 0,
    index: 0,
    next: 0,
});

static FREE_LIST: SpinLock<FreeList> = SpinLock::new(FreeList {
    frames: [0; MAX_FREE],
    count: 0,
});

pub fn init() {
    let mut allocator = ALLOCATOR.lock();
    allocator.count = 0;
    allocator.index = 0;
    allocator.next = 0;

    crate::mem::map::for_each(|descriptor| {
        if descriptor.kind != 7 || allocator.count >= MAX_REGIONS {
            return;
        }
        let raw_start = descriptor.physical_start;
        let raw_end = raw_start + descriptor.number_of_pages * PAGE_SIZE;
        let start = align_up(raw_start.max(LOW_MEMORY), PAGE_SIZE);
        let end = align_down(raw_end, PAGE_SIZE);
        if start < end {
            let index = allocator.count;
            allocator.regions[index] = (start, end);
            allocator.count += 1;
        }
    });

    if allocator.count > 0 {
        allocator.next = allocator.regions[0].0;
    }
}

pub fn alloc_frame() -> Option<u64> {
    {
        let mut free = FREE_LIST.lock();
        if free.count > 0 {
            free.count -= 1;
            let frame = free.frames[free.count];
            unsafe {
                core::ptr::write_bytes(frame as *mut u8, 0, PAGE_SIZE as usize);
            }
            return Some(frame);
        }
    }

    let mut allocator = ALLOCATOR.lock();

    loop {
        if allocator.index >= allocator.count {
            return None;
        }

        let end = allocator.regions[allocator.index].1;
        if allocator.next >= end {
            allocator.index += 1;
            if allocator.index < allocator.count {
                allocator.next = allocator.regions[allocator.index].0;
            }
            continue;
        }

        let frame = allocator.next;
        allocator.next += PAGE_SIZE;
        unsafe {
            core::ptr::write_bytes(frame as *mut u8, 0, PAGE_SIZE as usize);
        }
        return Some(frame);
    }
}

pub fn free_frame(frame: u64) {
    let mut free = FREE_LIST.lock();
    if free.count < MAX_FREE {
        let index = free.count;
        free.count += 1;
        free.frames[index] = frame;
    }
}

pub fn stats() -> (u64, usize) {
    let allocator = ALLOCATOR.lock();
    let mut bytes = 0u64;
    let mut regions = 0usize;

    for index in allocator.index..allocator.count {
        let start = if index == allocator.index {
            allocator.next
        } else {
            allocator.regions[index].0
        };
        let end = allocator.regions[index].1;
        if start < end {
            bytes += end - start;
            regions += 1;
        }
    }

    (bytes, regions)
}

fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}

fn align_down(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}
