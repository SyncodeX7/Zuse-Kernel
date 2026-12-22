use core::sync::atomic::{AtomicU64, Ordering};

static STATE: AtomicU64 = AtomicU64::new(0);

fn next() -> u64 {
    let mut current = STATE.load(Ordering::Acquire);
    loop {
        let mut value = if current == 0 {
            (unsafe { core::arch::x86_64::_rdtsc() }) ^ 0x9e37_79b9_7f4a_7c15
        } else {
            current
        };
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        if value == 0 {
            value = 0x9e37_79b9_7f4a_7c15;
        }
        match STATE.compare_exchange_weak(current, value, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return value,
            Err(actual) => current = actual,
        }
    }
}

pub fn fill(buffer: &mut [u8]) {
    let mut index = 0usize;
    while index < buffer.len() {
        let value = next().to_le_bytes();
        let count = (buffer.len() - index).min(8);
        buffer[index..index + count].copy_from_slice(&value[..count]);
        index += count;
    }
}
