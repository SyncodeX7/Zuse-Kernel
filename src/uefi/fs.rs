use alloc::vec::Vec;
use core::ffi::c_void;
use core::ptr::null_mut;

use super::{Guid, LOADED_IMAGE_GUID, LoadedImage, Status, boot_services, image_handle, is_error};

const FILE_SYSTEM_GUID: Guid = Guid {
    data1: 0x964e5b22,
    data2: 0x6459,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

const FILE_INFO_GUID: Guid = Guid {
    data1: 0x09576e92,
    data2: 0x6d3f,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

const FILE_MODE_READ: u64 = 1;

#[repr(C)]
struct SimpleFileSystem {
    revision: u64,
    open_volume: unsafe extern "efiapi" fn(*mut SimpleFileSystem, *mut *mut EfiFile) -> Status,
}

#[repr(C)]
struct EfiFile {
    revision: u64,
    open:
        unsafe extern "efiapi" fn(*mut EfiFile, *mut *mut EfiFile, *const u16, u64, u64) -> Status,
    close: unsafe extern "efiapi" fn(*mut EfiFile) -> Status,
    delete: *mut c_void,
    read: unsafe extern "efiapi" fn(*mut EfiFile, *mut usize, *mut c_void) -> Status,
    write: *mut c_void,
    get_position: *mut c_void,
    set_position: *mut c_void,
    get_info:
        unsafe extern "efiapi" fn(*mut EfiFile, *const Guid, *mut usize, *mut c_void) -> Status,
}

#[repr(C, align(8))]
struct InfoBuffer([u8; 1024]);

pub fn load_file(path: &str) -> Option<&'static [u8]> {
    let bs = boot_services();
    let image = image_handle();
    if bs.is_null() || image.is_null() {
        return None;
    }

    let mut loaded: *mut c_void = null_mut();
    let status = unsafe { ((*bs).handle_protocol)(image, &LOADED_IMAGE_GUID, &mut loaded) };
    if is_error(status) || loaded.is_null() {
        return None;
    }
    let device = unsafe { (*(loaded as *const LoadedImage)).device_handle };
    if device.is_null() {
        return None;
    }

    let mut interface: *mut c_void = null_mut();
    let status = unsafe { ((*bs).handle_protocol)(device, &FILE_SYSTEM_GUID, &mut interface) };
    if is_error(status) || interface.is_null() {
        return None;
    }

    let filesystem = interface as *mut SimpleFileSystem;
    let mut root: *mut EfiFile = null_mut();
    let status = unsafe { ((*filesystem).open_volume)(filesystem, &mut root) };
    if is_error(status) || root.is_null() {
        return None;
    }

    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);
    let mut file: *mut EfiFile = null_mut();
    let status = unsafe { ((*root).open)(root, &mut file, wide.as_ptr(), FILE_MODE_READ, 0) };
    unsafe {
        ((*root).close)(root);
    }
    if is_error(status) || file.is_null() {
        return None;
    }

    let mut info = InfoBuffer([0u8; 1024]);
    let mut info_size = 1024usize;
    let status = unsafe {
        ((*file).get_info)(
            file,
            &FILE_INFO_GUID,
            &mut info_size,
            info.0.as_mut_ptr() as *mut c_void,
        )
    };
    if is_error(status) {
        unsafe {
            ((*file).close)(file);
        }
        return None;
    }

    let file_size = u64::from_le_bytes(info.0[8..16].try_into().ok()?);
    if file_size == 0 || file_size > 256 * 1024 * 1024 {
        unsafe {
            ((*file).close)(file);
        }
        return None;
    }

    let pages = file_size.div_ceil(4096) as usize;
    let mut address = 0u64;
    let status = unsafe { ((*bs).allocate_pages)(0, 2, pages, &mut address) };
    if is_error(status) || address == 0 {
        unsafe {
            ((*file).close)(file);
        }
        return None;
    }

    let mut offset = 0usize;
    while offset < file_size as usize {
        let mut count = (file_size as usize - offset).min(1024 * 1024);
        let status = unsafe {
            ((*file).read)(
                file,
                &mut count,
                (address as *mut u8).add(offset) as *mut c_void,
            )
        };
        if is_error(status) || count == 0 {
            break;
        }
        offset += count;
    }
    unsafe {
        ((*file).close)(file);
    }
    if offset != file_size as usize {
        return None;
    }

    Some(unsafe { core::slice::from_raw_parts(address as *const u8, file_size as usize) })
}
