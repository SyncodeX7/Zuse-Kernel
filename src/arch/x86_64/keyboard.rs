use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::io::{inb, outb};

const QUEUE_SIZE: usize = 256;

struct Queue {
    data: UnsafeCell<[u8; QUEUE_SIZE]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

unsafe impl Sync for Queue {}

static QUEUE: Queue = Queue {
    data: UnsafeCell::new([0; QUEUE_SIZE]),
    head: AtomicUsize::new(0),
    tail: AtomicUsize::new(0),
};

static SHIFT: AtomicBool = AtomicBool::new(false);
static CAPS: AtomicBool = AtomicBool::new(false);
static EXTENDED: AtomicBool = AtomicBool::new(false);

const NORMAL: [u8; 0x3a] = {
    let mut map = [0u8; 0x3a];
    map[0x01] = 0x1b;
    map[0x02] = b'1';
    map[0x03] = b'2';
    map[0x04] = b'3';
    map[0x05] = b'4';
    map[0x06] = b'5';
    map[0x07] = b'6';
    map[0x08] = b'7';
    map[0x09] = b'8';
    map[0x0a] = b'9';
    map[0x0b] = b'0';
    map[0x0c] = b'-';
    map[0x0d] = b'=';
    map[0x0e] = 0x08;
    map[0x0f] = b'\t';
    map[0x10] = b'q';
    map[0x11] = b'w';
    map[0x12] = b'e';
    map[0x13] = b'r';
    map[0x14] = b't';
    map[0x15] = b'y';
    map[0x16] = b'u';
    map[0x17] = b'i';
    map[0x18] = b'o';
    map[0x19] = b'p';
    map[0x1a] = b'[';
    map[0x1b] = b']';
    map[0x1c] = 0x0d;
    map[0x1e] = b'a';
    map[0x1f] = b's';
    map[0x20] = b'd';
    map[0x21] = b'f';
    map[0x22] = b'g';
    map[0x23] = b'h';
    map[0x24] = b'j';
    map[0x25] = b'k';
    map[0x26] = b'l';
    map[0x27] = b';';
    map[0x28] = b'\'';
    map[0x29] = b'`';
    map[0x2b] = b'\\';
    map[0x2c] = b'z';
    map[0x2d] = b'x';
    map[0x2e] = b'c';
    map[0x2f] = b'v';
    map[0x30] = b'b';
    map[0x31] = b'n';
    map[0x32] = b'm';
    map[0x33] = b',';
    map[0x34] = b'.';
    map[0x35] = b'/';
    map[0x39] = b' ';
    map
};

const SHIFTED: [u8; 0x3a] = {
    let mut map = [0u8; 0x3a];
    map[0x02] = b'!';
    map[0x03] = b'@';
    map[0x04] = b'#';
    map[0x05] = b'$';
    map[0x06] = b'%';
    map[0x07] = b'^';
    map[0x08] = b'&';
    map[0x09] = b'*';
    map[0x0a] = b'(';
    map[0x0b] = b')';
    map[0x0c] = b'_';
    map[0x0d] = b'+';
    map[0x0e] = 0x08;
    map[0x0f] = b'\t';
    map[0x10] = b'Q';
    map[0x11] = b'W';
    map[0x12] = b'E';
    map[0x13] = b'R';
    map[0x14] = b'T';
    map[0x15] = b'Y';
    map[0x16] = b'U';
    map[0x17] = b'I';
    map[0x18] = b'O';
    map[0x19] = b'P';
    map[0x1a] = b'{';
    map[0x1b] = b'}';
    map[0x1c] = 0x0d;
    map[0x1e] = b'A';
    map[0x1f] = b'S';
    map[0x20] = b'D';
    map[0x21] = b'F';
    map[0x22] = b'G';
    map[0x23] = b'H';
    map[0x24] = b'J';
    map[0x25] = b'K';
    map[0x26] = b'L';
    map[0x27] = b':';
    map[0x28] = b'"';
    map[0x29] = b'~';
    map[0x2b] = b'|';
    map[0x2c] = b'Z';
    map[0x2d] = b'X';
    map[0x2e] = b'C';
    map[0x2f] = b'V';
    map[0x30] = b'B';
    map[0x31] = b'N';
    map[0x32] = b'M';
    map[0x33] = b'<';
    map[0x34] = b'>';
    map[0x35] = b'?';
    map[0x39] = b' ';
    map
};

pub fn init() {
    unsafe {
        outb(0x64, 0xAE);
        flush();
        wait_write();
        outb(0x64, 0x20);
        wait_read();
        let mut config = inb(0x60);
        config &= !0x01;
        config &= !0x10;
        wait_write();
        outb(0x64, 0x60);
        wait_write();
        outb(0x60, config);
        flush();
    }
}

pub fn service() {
    for _ in 0..8 {
        let status = unsafe { inb(0x64) };
        if status & 1 == 0 {
            break;
        }
        let code = unsafe { inb(0x60) };
        handle(code);
    }
}

pub fn poll() -> Option<u8> {
    service();
    pop()
}

fn handle(code: u8) {
    if code == 0xE0 {
        EXTENDED.store(true, Ordering::Relaxed);
        return;
    }

    if EXTENDED.swap(false, Ordering::Relaxed) {
        if code == 0x1C {
            push(0x0d);
        } else if code == 0x35 {
            push(b'/');
        }
        return;
    }

    if code & 0x80 != 0 {
        let released = code & 0x7f;
        if released == 0x2A || released == 0x36 {
            SHIFT.store(false, Ordering::Relaxed);
        }
        return;
    }

    match code {
        0x2A | 0x36 => {
            SHIFT.store(true, Ordering::Relaxed);
            return;
        }
        0x3A => {
            CAPS.fetch_xor(true, Ordering::Relaxed);
            return;
        }
        _ => {}
    }

    let index = code as usize;
    if index >= NORMAL.len() {
        return;
    }
    let base = NORMAL[index];
    if base == 0 {
        return;
    }

    let mut shifted = SHIFT.load(Ordering::Relaxed);
    if CAPS.load(Ordering::Relaxed) && base.is_ascii_alphabetic() {
        shifted = !shifted;
    }
    let ch = if shifted { SHIFTED[index] } else { base };
    if ch != 0 {
        push(ch);
    }
}

fn push(byte: u8) {
    let head = QUEUE.head.load(Ordering::Relaxed);
    let next = (head + 1) % QUEUE_SIZE;
    if next == QUEUE.tail.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        (*QUEUE.data.get())[head] = byte;
    }
    QUEUE.head.store(next, Ordering::Release);
}

fn pop() -> Option<u8> {
    let tail = QUEUE.tail.load(Ordering::Relaxed);
    if tail == QUEUE.head.load(Ordering::Acquire) {
        return None;
    }
    let byte = unsafe { (*QUEUE.data.get())[tail] };
    QUEUE.tail.store((tail + 1) % QUEUE_SIZE, Ordering::Release);
    Some(byte)
}

unsafe fn wait_write() {
    for _ in 0..100_000 {
        if unsafe { inb(0x64) } & 0x02 == 0 {
            return;
        }
    }
}

unsafe fn wait_read() {
    for _ in 0..100_000 {
        if unsafe { inb(0x64) } & 0x01 != 0 {
            return;
        }
    }
}

unsafe fn flush() {
    for _ in 0..16 {
        if unsafe { inb(0x64) } & 0x01 == 0 {
            return;
        }
        unsafe {
            inb(0x60);
        }
    }
}
