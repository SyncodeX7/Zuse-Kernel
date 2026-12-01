use super::io::{io_wait, outb};

pub fn init() {
    unsafe {
        outb(0x20, 0x11);
        io_wait();
        outb(0xA0, 0x11);
        io_wait();
        outb(0x21, 0x20);
        io_wait();
        outb(0xA1, 0x28);
        io_wait();
        outb(0x21, 0x04);
        io_wait();
        outb(0xA1, 0x02);
        io_wait();
        outb(0x21, 0x01);
        io_wait();
        outb(0xA1, 0x01);
        io_wait();
        outb(0x21, 0xFE);
        outb(0xA1, 0xFF);
    }
}

pub fn eoi(vector: usize) {
    if vector >= 40 {
        unsafe {
            outb(0xA0, 0x20);
        }
    }
    unsafe {
        outb(0x20, 0x20);
    }
}
