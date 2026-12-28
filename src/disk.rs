use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};

use crate::arch::x86_64::io::{inl, outl};
use crate::mem::frames;
use crate::sync::SpinLock;

const PCI_ADDRESS: u16 = 0xcf8;
const PCI_DATA: u16 = 0xcfc;

const HBA_GHC: u64 = 0x04;
const HBA_PI: u64 = 0x0c;
const HBA_AE: u32 = 1 << 31;

const PORT_BASE: u64 = 0x100;
const PORT_STRIDE: u64 = 0x80;

const PORT_CLB: u64 = 0x00;
const PORT_CLBU: u64 = 0x04;
const PORT_FB: u64 = 0x08;
const PORT_FBU: u64 = 0x0c;
const PORT_IS: u64 = 0x10;
const PORT_IE: u64 = 0x14;
const PORT_CMD: u64 = 0x18;
const PORT_TFD: u64 = 0x20;
const PORT_SIG: u64 = 0x24;
const PORT_SSTS: u64 = 0x28;
const PORT_SERR: u64 = 0x30;
const PORT_CI: u64 = 0x38;

const CMD_ST: u32 = 1 << 0;
const CMD_FRE: u32 = 1 << 4;
const CMD_FR: u32 = 1 << 14;
const CMD_CR: u32 = 1 << 15;

const SATA_SIG_ATA: u32 = 0x0000_0101;

const ATA_READ_DMA_EXT: u8 = 0x25;
const ATA_WRITE_DMA_EXT: u8 = 0x35;
const ATA_FLUSH_CACHE_EXT: u8 = 0xea;
const ATA_IDENTIFY: u8 = 0xec;

const SECTOR_SIZE: usize = 512;
const MAX_DMA_SECTORS: u16 = 8;

struct Device {
    abar: u64,
    port: u64,
    cmdlist: u64,
    table: u64,
    data: u64,
    sectors: u64,
}

static DEVICE: SpinLock<Option<Device>> = SpinLock::new(None);

fn config_address(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    0x8000_0000
        | (bus as u32) << 16
        | (device as u32) << 11
        | (function as u32) << 8
        | (offset as u32 & 0xfc)
}

unsafe fn config_read(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    unsafe {
        outl(PCI_ADDRESS, config_address(bus, device, function, offset));
        inl(PCI_DATA)
    }
}

unsafe fn config_write(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    unsafe {
        outl(PCI_ADDRESS, config_address(bus, device, function, offset));
        outl(PCI_DATA, value);
    }
}

fn find_controller() -> Option<(u8, u8, u8)> {
    for bus in 0u16..256 {
        let bus = bus as u8;
        for device in 0..32u8 {
            let vendor = unsafe { config_read(bus, device, 0, 0) as u16 };
            if vendor == 0xffff {
                continue;
            }
            let header = unsafe { config_read(bus, device, 0, 0x0c) };
            let functions = if header & (1 << 23) != 0 { 8 } else { 1 };
            for function in 0..functions {
                let vendor = unsafe { config_read(bus, device, function, 0) as u16 };
                if vendor == 0xffff {
                    continue;
                }
                let class = unsafe { config_read(bus, device, function, 0x08) };
                let base = ((class >> 24) & 0xff) as u8;
                let subclass = ((class >> 16) & 0xff) as u8;
                let interface = ((class >> 8) & 0xff) as u8;
                if base == 0x01 && subclass == 0x06 && interface == 0x01 {
                    return Some((bus, device, function));
                }
            }
        }
    }
    None
}

unsafe fn map_bar(bus: u8, device: u8, function: u8) -> Option<u64> {
    let command = unsafe { config_read(bus, device, function, 0x04) };
    unsafe {
        config_write(bus, device, function, 0x04, command | 0x7);
    }
    let bar = unsafe { config_read(bus, device, function, 0x24) };
    if bar & 1 != 0 {
        return None;
    }
    let mut address = (bar & !0xf) as u64;
    if (bar >> 1) & 3 == 2 {
        let high = unsafe { config_read(bus, device, function, 0x28) };
        address |= (high as u64) << 32;
    }
    if address == 0 || address >= 16 * 1024 * 1024 * 1024 {
        return None;
    }
    Some(address)
}

unsafe fn mmio_read(base: u64, offset: u64) -> u32 {
    unsafe { read_volatile((base + offset) as *const u32) }
}

unsafe fn mmio_write(base: u64, offset: u64, value: u32) {
    unsafe {
        write_volatile((base + offset) as *mut u32, value);
    }
}

fn port_offset(port: u64, register: u64) -> u64 {
    PORT_BASE + port * PORT_STRIDE + register
}

fn wait_for(mut condition: impl FnMut() -> bool) -> bool {
    for _ in 0..5_000_000u32 {
        if condition() {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn start_port(abar: u64, port: u64, cmdlist: u64, fis: u64) -> bool {
    unsafe {
        let base = port_offset(port, 0);
        let mut command = mmio_read(abar, base + PORT_CMD);
        command &= !(CMD_ST | CMD_FRE);
        mmio_write(abar, base + PORT_CMD, command);
        if !wait_for(|| mmio_read(abar, base + PORT_CMD) & (CMD_CR | CMD_FR) == 0) {
            return false;
        }

        mmio_write(abar, base + PORT_CLB, cmdlist as u32);
        mmio_write(abar, base + PORT_CLBU, (cmdlist >> 32) as u32);
        mmio_write(abar, base + PORT_FB, fis as u32);
        mmio_write(abar, base + PORT_FBU, (fis >> 32) as u32);
        mmio_write(abar, base + PORT_IE, 0);
        mmio_write(abar, base + PORT_IS, 0xffff_ffff);
        mmio_write(abar, base + PORT_SERR, 0xffff_ffff);

        command = mmio_read(abar, base + PORT_CMD);
        command |= CMD_FRE;
        mmio_write(abar, base + PORT_CMD, command);
        if !wait_for(|| mmio_read(abar, base + PORT_CMD) & CMD_FR != 0) {
            return false;
        }
        command |= CMD_ST;
        mmio_write(abar, base + PORT_CMD, command);
        wait_for(|| mmio_read(abar, base + PORT_CMD) & CMD_CR != 0)
    }
}

fn execute(device: &Device, command: u8, lba: u64, count: u16, write: bool, bytes: usize) -> bool {
    let base = port_offset(device.port, 0);
    let abar = device.abar;
    unsafe {
        if !wait_for(|| mmio_read(abar, base + PORT_CI) & 1 == 0) {
            return false;
        }
        mmio_write(abar, base + PORT_IS, 0xffff_ffff);
        mmio_write(abar, base + PORT_SERR, 0xffff_ffff);

        let header = device.cmdlist as *mut u8;
        core::ptr::write_bytes(header, 0, 32);
        let table = device.table as *mut u8;
        core::ptr::write_bytes(table, 0, 128);

        *table = 0x27;
        *table.add(1) = 0x80;
        *table.add(2) = command;
        *table.add(4) = lba as u8;
        *table.add(5) = (lba >> 8) as u8;
        *table.add(6) = (lba >> 16) as u8;
        *table.add(7) = 0x40;
        *table.add(8) = (lba >> 24) as u8;
        *table.add(9) = (lba >> 32) as u8;
        *table.add(10) = (lba >> 40) as u8;
        *table.add(12) = count as u8;
        *table.add(13) = (count >> 8) as u8;

        let prdtl = if bytes > 0 {
            let prdt = table.add(128);
            let data = device.data;
            write_volatile(prdt as *mut u32, data as u32);
            write_volatile(prdt.add(4) as *mut u32, (data >> 32) as u32);
            write_volatile(prdt.add(8) as *mut u32, 0);
            write_volatile(prdt.add(12) as *mut u32, (bytes - 1) as u32);
            1u32
        } else {
            0u32
        };

        let dw0 = 5u32 | if write { 1 << 6 } else { 0 } | (prdtl << 16);
        write_volatile(header as *mut u32, dw0);
        write_volatile(header.add(4) as *mut u32, 0);
        write_volatile(header.add(8) as *mut u32, device.table as u32);
        write_volatile(header.add(12) as *mut u32, (device.table >> 32) as u32);

        fence(Ordering::SeqCst);
        mmio_write(abar, base + PORT_CI, 1);

        if !wait_for(|| mmio_read(abar, base + PORT_CI) & 1 == 0) {
            return false;
        }
        fence(Ordering::SeqCst);

        let status = mmio_read(abar, base + PORT_IS);
        let task = mmio_read(abar, base + PORT_TFD);
        mmio_write(abar, base + PORT_IS, 0xffff_ffff);

        let error_status = (1 << 27) | (1 << 28) | (1 << 29) | (1 << 30);
        if status & error_status != 0 || task & 0x21 != 0 {
            return false;
        }
        true
    }
}

fn identify(device: &Device) -> Option<u64> {
    if !execute(device, ATA_IDENTIFY, 0, 1, false, 512) {
        return None;
    }
    fence(Ordering::SeqCst);
    let mut words = [0u16; 256];
    unsafe {
        let source = device.data as *const u16;
        for (index, word) in words.iter_mut().enumerate() {
            *word = read_volatile(source.add(index));
        }
    }
    let lba48 = (words[100] as u64)
        | ((words[101] as u64) << 16)
        | ((words[102] as u64) << 32)
        | ((words[103] as u64) << 48);
    let lba28 = (words[60] as u64) | ((words[61] as u64) << 16);
    let sectors = if lba48 != 0 { lba48 } else { lba28 };
    if sectors == 0 { None } else { Some(sectors) }
}

pub fn init() -> Option<u64> {
    let (bus, pci_device, function) = find_controller()?;
    let abar = unsafe { map_bar(bus, pci_device, function)? };
    unsafe {
        let ghc = mmio_read(abar, HBA_GHC);
        mmio_write(abar, HBA_GHC, ghc | HBA_AE);
    }

    let ports = unsafe { mmio_read(abar, HBA_PI) };
    let mut selected = None;
    for port in 0..32u64 {
        if ports & (1 << port) == 0 {
            continue;
        }
        let base = port_offset(port, 0);
        let ssts = unsafe { mmio_read(abar, base + PORT_SSTS) };
        if ssts & 0xf != 3 || (ssts >> 8) & 0xf != 1 {
            continue;
        }
        let signature = unsafe { mmio_read(abar, base + PORT_SIG) };
        if signature == SATA_SIG_ATA {
            selected = Some(port);
            break;
        }
    }
    let port = selected?;

    let cmdlist = frames::alloc_frame()?;
    let fis = frames::alloc_frame()?;
    let table = frames::alloc_frame()?;
    let data = frames::alloc_frame()?;

    if !start_port(abar, port, cmdlist, fis) {
        return None;
    }

    let mut device = Device {
        abar,
        port,
        cmdlist,
        table,
        data,
        sectors: 0,
    };
    let sectors = identify(&device)?;
    device.sectors = sectors;

    *DEVICE.lock() = Some(device);
    Some(sectors)
}

fn read_chunk(device: &Device, lba: u64, count: u16, out: &mut [u8]) -> bool {
    if !execute(device, ATA_READ_DMA_EXT, lba, count, false, out.len()) {
        return false;
    }
    fence(Ordering::SeqCst);
    unsafe {
        core::ptr::copy_nonoverlapping(device.data as *const u8, out.as_mut_ptr(), out.len());
    }
    true
}

fn write_chunk(device: &Device, lba: u64, count: u16, input: &[u8]) -> bool {
    unsafe {
        core::ptr::copy_nonoverlapping(input.as_ptr(), device.data as *mut u8, input.len());
    }
    fence(Ordering::SeqCst);
    execute(device, ATA_WRITE_DMA_EXT, lba, count, true, input.len())
}

pub fn read_sectors(lba: u64, buffer: &mut [u8]) -> bool {
    if buffer.is_empty() {
        return true;
    }
    if !buffer.len().is_multiple_of(SECTOR_SIZE) {
        return false;
    }
    let mut guard = DEVICE.lock();
    let Some(device) = guard.as_mut() else {
        return false;
    };
    let count = (buffer.len() / SECTOR_SIZE) as u64;
    if lba
        .checked_add(count)
        .is_none_or(|end| end > device.sectors)
    {
        return false;
    }
    let mut offset = 0usize;
    while offset < buffer.len() {
        let sectors = ((buffer.len() - offset) / SECTOR_SIZE).min(MAX_DMA_SECTORS as usize);
        let end = offset + sectors * SECTOR_SIZE;
        if !read_chunk(
            device,
            lba + (offset / SECTOR_SIZE) as u64,
            sectors as u16,
            &mut buffer[offset..end],
        ) {
            return false;
        }
        offset = end;
    }
    true
}

pub fn write_sectors(lba: u64, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    if !data.len().is_multiple_of(SECTOR_SIZE) {
        return false;
    }
    let mut guard = DEVICE.lock();
    let Some(device) = guard.as_mut() else {
        return false;
    };
    let count = (data.len() / SECTOR_SIZE) as u64;
    if lba
        .checked_add(count)
        .is_none_or(|end| end > device.sectors)
    {
        return false;
    }
    let mut offset = 0usize;
    while offset < data.len() {
        let sectors = ((data.len() - offset) / SECTOR_SIZE).min(MAX_DMA_SECTORS as usize);
        let end = offset + sectors * SECTOR_SIZE;
        if !write_chunk(
            device,
            lba + (offset / SECTOR_SIZE) as u64,
            sectors as u16,
            &data[offset..end],
        ) {
            return false;
        }
        offset = end;
    }
    true
}

pub fn flush() -> bool {
    let mut guard = DEVICE.lock();
    let Some(device) = guard.as_mut() else {
        return false;
    };
    execute(device, ATA_FLUSH_CACHE_EXT, 0, 0, false, 0)
}
