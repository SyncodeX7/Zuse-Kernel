use core::cell::UnsafeCell;
use core::ptr;

use crate::uefi::GraphicsInfo;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Rgb,
    Bgr,
    BitMask,
}

#[derive(Clone, Copy)]
pub struct Info {
    pub base: usize,
    pub size: usize,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub format: Format,
    pub masks: [u32; 3],
}

impl Info {
    pub fn from_uefi(info: GraphicsInfo) -> Option<Self> {
        let format = match info.pixel_format {
            0 => Format::Rgb,
            1 => Format::Bgr,
            2 => Format::BitMask,
            _ => return None,
        };
        if info.base == 0 || info.width == 0 || info.height == 0 {
            return None;
        }
        if info.stride < info.width {
            return None;
        }
        let needed = info.stride.checked_mul(info.height)?.checked_mul(4)?;
        if info.size < needed {
            return None;
        }
        Some(Self {
            base: info.base,
            size: info.size,
            width: info.width,
            height: info.height,
            stride: info.stride,
            format,
            masks: [info.red_mask, info.green_mask, info.blue_mask],
        })
    }
}

struct State {
    info: Info,
    scale: usize,
    cell: usize,
    cols: usize,
    rows: usize,
    x: usize,
    y: usize,
}

struct ScreenCell(UnsafeCell<Option<State>>);

unsafe impl Sync for ScreenCell {}

static SCREEN: ScreenCell = ScreenCell(UnsafeCell::new(None));

pub fn init(info: Info) {
    let scale = if info.width >= 1024 { 2 } else { 1 };
    let cell = 8 * scale;
    let cols = info.width / cell;
    let rows = info.height / cell;
    if cols == 0 || rows == 0 {
        return;
    }
    unsafe {
        *SCREEN.0.get() = Some(State {
            info,
            scale,
            cell,
            cols,
            rows,
            x: 0,
            y: 0,
        });
    }
    clear();
}

pub fn ready() -> bool {
    unsafe { (*SCREEN.0.get()).is_some() }
}

pub fn dimensions() -> Option<(usize, usize)> {
    if !ready() {
        return None;
    }
    unsafe {
        (*SCREEN.0.get())
            .as_ref()
            .map(|state| (state.info.width, state.info.height))
    }
}

pub fn clear() {
    with(|state| {
        fill(state, background(state));
        state.x = 0;
        state.y = 0;
    });
}

pub fn write_str(text: &str) {
    with(|state| {
        for ch in text.chars() {
            put(state, ch);
        }
    });
}

pub fn write_bytes(bytes: &[u8]) {
    with(|state| {
        for &byte in bytes {
            if byte.is_ascii() {
                put(state, byte as char);
            } else {
                put(state, '?');
            }
        }
    });
}

fn with(draw: impl FnOnce(&mut State)) {
    if let Some(state) = unsafe { (*SCREEN.0.get()).as_mut() } {
        draw(state);
    }
}

fn put(state: &mut State, ch: char) {
    match ch {
        '\n' => newline(state),
        '\r' => state.x = 0,
        '\u{8}' => backspace(state),
        '\t' => {
            for _ in 0..4 {
                put(state, ' ');
            }
        }
        other => {
            let glyph = if other.is_ascii() && other >= ' ' {
                other
            } else {
                '?'
            };
            draw_glyph(state, state.x, state.y, glyph);
            state.x += 1;
            if state.x >= state.cols {
                newline(state);
            }
        }
    }
}

fn newline(state: &mut State) {
    state.x = 0;
    if state.y + 1 >= state.rows {
        scroll(state);
    } else {
        state.y += 1;
    }
}

fn backspace(state: &mut State) {
    if state.x > 0 {
        state.x -= 1;
    } else if state.y > 0 {
        state.y -= 1;
        state.x = state.cols - 1;
    } else {
        return;
    }
    draw_glyph(state, state.x, state.y, ' ');
}

fn draw_glyph(state: &mut State, col: usize, row: usize, ch: char) {
    if col >= state.cols || row >= state.rows {
        return;
    }

    let glyph = if (ch as u32) < 128 {
        font8x8::legacy::BASIC_LEGACY[ch as usize]
    } else {
        font8x8::legacy::BASIC_LEGACY[b'?' as usize]
    };

    let fg = foreground(state);
    let bg = background(state);
    let scale = state.scale;
    let left = col * state.cell;
    let top = row * state.cell;

    for (py, bits) in glyph.iter().enumerate() {
        let bits = *bits;
        for px in 0..8 {
            let color = if bits & (1 << px) != 0 { fg } else { bg };
            for dy in 0..scale {
                for dx in 0..scale {
                    put_pixel(state, left + px * scale + dx, top + py * scale + dy, color);
                }
            }
        }
    }
}

fn scroll(state: &mut State) {
    let row_bytes = state.info.stride * 4;
    let shift = state.cell * row_bytes;
    let total = row_bytes * state.info.height;
    unsafe {
        let base = state.info.base as *mut u8;
        ptr::copy(base.add(shift), base, total - shift);
    }
    let bg = background(state);
    let start = state.info.stride * (state.info.height - state.cell);
    let end = state.info.stride * state.info.height;
    let buffer = state.info.base as *mut u32;
    for index in start..end {
        unsafe {
            buffer.add(index).write_volatile(bg);
        }
    }
    state.y = state.rows - 1;
}

fn fill(state: &State, color: u32) {
    let pixels = state.info.stride * state.info.height;
    let buffer = state.info.base as *mut u32;
    for index in 0..pixels {
        unsafe {
            buffer.add(index).write_volatile(color);
        }
    }
}

fn put_pixel(state: &State, x: usize, y: usize, color: u32) {
    if x >= state.info.width || y >= state.info.height {
        return;
    }
    let index = y * state.info.stride + x;
    if (index + 1) * 4 > state.info.size {
        return;
    }
    unsafe {
        (state.info.base as *mut u32)
            .add(index)
            .write_volatile(color);
    }
}

fn background(state: &State) -> u32 {
    color(state, 13, 17, 23)
}

fn foreground(state: &State) -> u32 {
    color(state, 214, 222, 233)
}

fn color(state: &State, red: u8, green: u8, blue: u8) -> u32 {
    match state.info.format {
        Format::Rgb => red as u32 | (green as u32) << 8 | (blue as u32) << 16,
        Format::Bgr => blue as u32 | (green as u32) << 8 | (red as u32) << 16,
        Format::BitMask => {
            channel(red, state.info.masks[0])
                | channel(green, state.info.masks[1])
                | channel(blue, state.info.masks[2])
        }
    }
}

fn channel(value: u8, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let width = (mask >> shift).count_ones();
    let scaled = if width >= 8 {
        (value as u32) << (width - 8)
    } else if width == 0 {
        0
    } else {
        (value as u32) >> (8 - width)
    };
    (scaled << shift) & mask
}
