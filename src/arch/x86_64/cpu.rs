use core::arch::asm;
use core::arch::x86_64::{__cpuid, __cpuid_count, CpuidResult};
use core::sync::atomic::{AtomicBool, Ordering};

const CR0_WP: u64 = 1 << 16;
const CR4_SMEP: u64 = 1 << 20;
const CR4_SMAP: u64 = 1 << 21;
const EFER_NX: u64 = 1 << 11;
const MSR_EFER: u32 = 0xc000_0080;

static SMAP_ACTIVE: AtomicBool = AtomicBool::new(false);

fn max_basic_leaf() -> u32 {
    __cpuid(0).eax
}

fn leaf7() -> Option<CpuidResult> {
    if max_basic_leaf() < 7 {
        return None;
    }
    Some(__cpuid_count(7, 0))
}

pub fn has_smep() -> bool {
    leaf7()
        .map(|info| info.ebx & (1 << 7) != 0)
        .unwrap_or(false)
}

pub fn has_smap() -> bool {
    leaf7()
        .map(|info| info.ebx & (1 << 20) != 0)
        .unwrap_or(false)
}

pub fn has_nx() -> bool {
    __cpuid(0x8000_0000).eax >= 0x8000_0001 && __cpuid(0x8000_0001).edx & (1 << 20) != 0
}

unsafe fn read_cr0() -> u64 {
    let value: u64;
    unsafe {
        asm!("mov {}, cr0", out(reg) value, options(nomem, nostack, preserves_flags));
    }
    value
}

unsafe fn write_cr0(value: u64) {
    unsafe {
        asm!("mov cr0, {}", in(reg) value, options(nomem, nostack, preserves_flags));
    }
}

unsafe fn read_cr4() -> u64 {
    let value: u64;
    unsafe {
        asm!("mov {}, cr4", out(reg) value, options(nomem, nostack, preserves_flags));
    }
    value
}

unsafe fn write_cr4(value: u64) {
    unsafe {
        asm!("mov cr4, {}", in(reg) value, options(nomem, nostack, preserves_flags));
    }
}

pub struct Features {
    pub nx: bool,
    pub wp: bool,
    pub smep: bool,
    pub smap: bool,
}

pub fn harden() -> Features {
    let mut features = Features {
        nx: has_nx() && unsafe { super::io::rdmsr(MSR_EFER) & EFER_NX != 0 },
        wp: unsafe { read_cr0() } & CR0_WP != 0,
        smep: has_smep(),
        smap: has_smap(),
    };

    unsafe {
        write_cr0(read_cr0() | CR0_WP);
        let mut cr4 = read_cr4();
        if features.smep {
            cr4 |= CR4_SMEP;
        }
        if features.smap {
            cr4 |= CR4_SMAP;
        }
        write_cr4(cr4);
    }

    features.wp = true;
    SMAP_ACTIVE.store(features.smap, Ordering::Release);
    features
}

pub struct UserAccess {
    active: bool,
}

impl UserAccess {
    pub fn begin() -> Self {
        let active = SMAP_ACTIVE.load(Ordering::Acquire);
        if active {
            unsafe {
                asm!("stac", options(nomem, nostack, preserves_flags));
            }
        }
        Self { active }
    }
}

impl Drop for UserAccess {
    fn drop(&mut self) {
        if self.active {
            unsafe {
                asm!("clac", options(nomem, nostack, preserves_flags));
            }
        }
    }
}

pub fn vendor() -> [u8; 12] {
    let info = __cpuid(0);
    let mut out = [0u8; 12];
    out[0..4].copy_from_slice(&info.ebx.to_le_bytes());
    out[4..8].copy_from_slice(&info.edx.to_le_bytes());
    out[8..12].copy_from_slice(&info.ecx.to_le_bytes());
    out
}

pub fn brand() -> [u8; 48] {
    let mut out = [0u8; 48];
    let highest = __cpuid(0x8000_0000).eax;
    if highest < 0x8000_0004 {
        return out;
    }

    for index in 0..3 {
        let info = __cpuid(0x8000_0002 + index);
        let base = index as usize * 16;
        out[base..base + 4].copy_from_slice(&info.eax.to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&info.ebx.to_le_bytes());
        out[base + 8..base + 12].copy_from_slice(&info.ecx.to_le_bytes());
        out[base + 12..base + 16].copy_from_slice(&info.edx.to_le_bytes());
    }

    out
}
