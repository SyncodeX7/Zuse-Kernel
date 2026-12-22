use core::sync::atomic::{AtomicU64, Ordering};

use super::io::outb;

const PIT_FREQUENCY: u64 = 1_193_182;
const TICK_HZ: u64 = 100;

static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn init() {
    let divisor = (PIT_FREQUENCY / TICK_HZ) as u16;
    unsafe {
        outb(0x43, 0x36);
        outb(0x40, (divisor & 0xff) as u8);
        outb(0x40, (divisor >> 8) as u8);
    }
}

pub fn tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn uptime_ms() -> u64 {
    ticks() * (1000 / TICK_HZ)
}

pub fn ticks_for_ms(milliseconds: u64) -> u64 {
    (milliseconds * TICK_HZ).div_ceil(1000)
}

pub fn sleep_ms(milliseconds: u64) {
    let target = ticks() + ticks_for_ms(milliseconds);
    while ticks() < target {
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}
