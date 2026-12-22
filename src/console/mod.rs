pub mod framebuffer;

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::x86_64::{keyboard, serial};
use crate::uefi;

static NATIVE: AtomicBool = AtomicBool::new(false);

pub fn _print(args: fmt::Arguments) {
    if !NATIVE.load(Ordering::Acquire) {
        uefi::console::_print(args);
        return;
    }
    let mut writer = Writer;
    let _ = fmt::write(&mut writer, args);
}

pub fn clear() {
    if !NATIVE.load(Ordering::Acquire) {
        uefi::console::clear();
        return;
    }
    serial::write_str("\x1b[2J\x1b[H");
    framebuffer::clear();
}

pub fn write_bytes(bytes: &[u8]) {
    if !NATIVE.load(Ordering::Acquire) {
        for &byte in bytes {
            uefi::console::_print(format_args!("{}", byte as char));
        }
        return;
    }
    serial::write_bytes(bytes);
    framebuffer::write_bytes(bytes);
}

pub fn init_native(info: uefi::GraphicsInfo) {
    if let Some(info) = framebuffer::Info::from_uefi(info) {
        framebuffer::init(info);
    }
    NATIVE.store(true, Ordering::Release);
}

pub fn init_serial() {
    NATIVE.store(true, Ordering::Release);
}

pub fn screen() -> Option<(usize, usize)> {
    if !NATIVE.load(Ordering::Acquire) {
        return None;
    }
    framebuffer::dimensions()
}

pub fn try_read_key() -> Option<u16> {
    if !NATIVE.load(Ordering::Acquire) {
        return Some(uefi::input::read_key());
    }
    if let Some(key) = keyboard::poll() {
        return Some(key as u16);
    }
    if let Some(byte) = serial::try_read_byte() {
        return Some(match byte {
            b'\r' | b'\n' => 0x000d,
            0x7f => 0x0008,
            other => other as u16,
        });
    }
    None
}

pub fn read_key() -> u16 {
    loop {
        if let Some(key) = try_read_key() {
            return key;
        }
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}

struct Writer;

impl Write for Writer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        serial::write_str(text);
        framebuffer::write_str(text);
        Ok(())
    }
}
