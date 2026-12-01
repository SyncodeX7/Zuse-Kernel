use super::io::{inb, outb};

#[derive(Clone, Copy)]
pub struct Time {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn read(register: u8) -> u8 {
    unsafe {
        outb(0x70, register);
        inb(0x71)
    }
}

fn updating() -> bool {
    read(0x0a) & 0x80 != 0
}

fn bcd(value: u8) -> u8 {
    (value & 0x0f) + (value >> 4) * 10
}

pub fn now() -> Option<Time> {
    for _ in 0..100_000 {
        if !updating() {
            break;
        }
    }

    let second = read(0x00);
    let minute = read(0x02);
    let hour = read(0x04);
    let day = read(0x07);
    let month = read(0x08);
    let year = read(0x09);
    let status = read(0x0b);

    if second == 0xff || year == 0xff {
        return None;
    }

    let binary = status & 0x04 != 0;
    let (mut hour, mut minute, mut second, day, month, year) = if binary {
        (hour, minute, second, day, month, year)
    } else {
        (
            bcd(hour & 0x7f) | (hour & 0x80),
            bcd(minute),
            bcd(second),
            bcd(day),
            bcd(month),
            bcd(year),
        )
    };

    if status & 0x02 == 0 && hour & 0x80 != 0 {
        hour = ((hour & 0x7f) + 12) % 24;
    }
    hour &= 0x7f;
    minute &= 0x7f;
    second &= 0x7f;

    Some(Time {
        year: 2000 + year as u16,
        month,
        day,
        hour,
        minute,
        second,
    })
}
