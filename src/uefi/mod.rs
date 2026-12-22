pub mod console;
pub mod fs;
pub mod input;

use alloc::string::String;
use core::ffi::c_void;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

pub type Handle = *mut c_void;
pub type Status = usize;

#[repr(C)]
pub struct TableHeader {
    pub signature: u64,
    pub revision: u32,
    pub header_size: u32,
    pub crc32: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

pub const LOADED_IMAGE_GUID: Guid = Guid {
    data1: 0x5b1b31a1,
    data2: 0x9562,
    data3: 0x11d2,
    data4: [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

pub const GRAPHICS_OUTPUT_GUID: Guid = Guid {
    data1: 0x9042a9de,
    data2: 0x23dc,
    data3: 0x4a38,
    data4: [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
};

#[repr(C)]
pub struct MemoryDescriptor {
    pub kind: u32,
    pub physical_start: u64,
    pub virtual_start: u64,
    pub number_of_pages: u64,
    pub attribute: u64,
}

#[repr(C)]
pub struct LoadedImage {
    pub revision: u32,
    pub parent_handle: Handle,
    pub system_table: *mut SystemTable,
    pub device_handle: Handle,
    pub file_path: *mut c_void,
    pub reserved: *mut c_void,
    pub load_options_size: u32,
    pub load_options: *mut c_void,
    pub image_base: *mut c_void,
    pub image_size: u64,
    pub image_code_type: u32,
    pub image_data_type: u32,
    pub unload: *mut c_void,
}

#[repr(C)]
pub struct GraphicsOutputModeInfo {
    pub version: u32,
    pub horizontal_resolution: u32,
    pub vertical_resolution: u32,
    pub pixel_format: u32,
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
    pub reserved_mask: u32,
    pub pixels_per_scan_line: u32,
}

#[repr(C)]
pub struct GraphicsOutputMode {
    pub max_mode: u32,
    pub mode: u32,
    pub info: *mut GraphicsOutputModeInfo,
    pub info_size: usize,
    pub frame_buffer_base: u64,
    pub frame_buffer_size: usize,
}

#[repr(C)]
pub struct GraphicsOutput {
    pub query_mode: *mut c_void,
    pub set_mode: *mut c_void,
    pub blt: *mut c_void,
    pub mode: *mut GraphicsOutputMode,
}

#[derive(Clone, Copy)]
pub struct GraphicsInfo {
    pub base: usize,
    pub size: usize,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub pixel_format: u32,
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
}

#[repr(C)]
pub struct SimpleTextOutputMode {
    pub max_mode: i32,
    pub mode: i32,
    pub attribute: i32,
    pub cursor_column: i32,
    pub cursor_row: i32,
    pub cursor_visible: bool,
}

#[repr(C)]
pub struct SimpleTextOutput {
    pub reset: *mut c_void,
    pub output_string: unsafe extern "efiapi" fn(*mut SimpleTextOutput, *const u16) -> Status,
    pub test_string: *mut c_void,
    pub query_mode: *mut c_void,
    pub set_mode: *mut c_void,
    pub set_attribute: unsafe extern "efiapi" fn(*mut SimpleTextOutput, usize) -> Status,
    pub clear_screen: unsafe extern "efiapi" fn(*mut SimpleTextOutput) -> Status,
    pub set_cursor_position:
        unsafe extern "efiapi" fn(*mut SimpleTextOutput, usize, usize) -> Status,
    pub enable_cursor: *mut c_void,
    pub mode: *mut SimpleTextOutputMode,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InputKey {
    pub scan_code: u16,
    pub unicode_char: u16,
}

#[repr(C)]
pub struct SimpleTextInput {
    pub reset: *mut c_void,
    pub read_key_stroke: unsafe extern "efiapi" fn(*mut SimpleTextInput, *mut InputKey) -> Status,
    pub wait_for_key: *mut c_void,
}

#[repr(C)]
pub struct SystemTable {
    pub hdr: TableHeader,
    pub firmware_vendor: *const u16,
    pub firmware_revision: u32,
    pub console_in_handle: Handle,
    pub con_in: *mut SimpleTextInput,
    pub console_out_handle: Handle,
    pub con_out: *mut SimpleTextOutput,
    pub standard_error_handle: Handle,
    pub std_err: *mut SimpleTextOutput,
    pub runtime_services: *mut RuntimeServices,
    pub boot_services: *mut BootServices,
    pub number_of_table_entries: usize,
    pub configuration_table: *mut c_void,
}

#[repr(C)]
pub struct BootServices {
    pub hdr: TableHeader,
    pub raise_tpl: *mut c_void,
    pub restore_tpl: *mut c_void,
    pub allocate_pages: unsafe extern "efiapi" fn(u32, u32, usize, *mut u64) -> Status,
    pub free_pages: *mut c_void,
    pub get_memory_map: unsafe extern "efiapi" fn(
        *mut usize,
        *mut MemoryDescriptor,
        *mut usize,
        *mut usize,
        *mut u32,
    ) -> Status,
    pub allocate_pool: unsafe extern "efiapi" fn(u32, usize, *mut *mut c_void) -> Status,
    pub free_pool: unsafe extern "efiapi" fn(*mut c_void) -> Status,
    pub create_event: *mut c_void,
    pub set_timer: *mut c_void,
    pub wait_for_event: *mut c_void,
    pub signal_event: *mut c_void,
    pub close_event: *mut c_void,
    pub check_event: *mut c_void,
    pub install_protocol_interface: *mut c_void,
    pub reinstall_protocol_interface: *mut c_void,
    pub uninstall_protocol_interface: *mut c_void,
    pub handle_protocol: unsafe extern "efiapi" fn(Handle, *const Guid, *mut *mut c_void) -> Status,
    pub reserved: *mut c_void,
    pub register_protocol_notify: *mut c_void,
    pub locate_handle: *mut c_void,
    pub locate_device_path: *mut c_void,
    pub install_configuration_table: *mut c_void,
    pub load_image: *mut c_void,
    pub start_image: *mut c_void,
    pub exit: *mut c_void,
    pub unload_image: *mut c_void,
    pub exit_boot_services: unsafe extern "efiapi" fn(Handle, usize) -> Status,
    pub get_next_monotonic_count: *mut c_void,
    pub stall: unsafe extern "efiapi" fn(usize) -> Status,
    pub set_watchdog_timer: unsafe extern "efiapi" fn(usize, u64, usize, *mut c_void) -> Status,
    pub connect_controller: *mut c_void,
    pub disconnect_controller: *mut c_void,
    pub open_protocol: *mut c_void,
    pub close_protocol: *mut c_void,
    pub open_protocol_information: *mut c_void,
    pub protocols_per_handle: *mut c_void,
    pub locate_handle_buffer: *mut c_void,
    pub locate_protocol:
        unsafe extern "efiapi" fn(*const Guid, *mut c_void, *mut *mut c_void) -> Status,
}

#[repr(C)]
pub struct RuntimeServices {
    pub hdr: TableHeader,
    pub get_time: *mut c_void,
    pub set_time: *mut c_void,
    pub get_wakeup_time: *mut c_void,
    pub set_wakeup_time: *mut c_void,
    pub set_virtual_address_map: *mut c_void,
    pub convert_pointer: *mut c_void,
    pub get_variable: *mut c_void,
    pub get_next_variable_name: *mut c_void,
    pub set_variable: *mut c_void,
    pub get_next_high_monotonic_count: *mut c_void,
    pub reset_system: unsafe extern "efiapi" fn(u32, Status, usize, *mut c_void),
}

static IMAGE_HANDLE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static CON_OUT: AtomicPtr<SimpleTextOutput> = AtomicPtr::new(null_mut());
static CON_IN: AtomicPtr<SimpleTextInput> = AtomicPtr::new(null_mut());
static BOOT_SERVICES: AtomicPtr<BootServices> = AtomicPtr::new(null_mut());
static RUNTIME_SERVICES: AtomicPtr<RuntimeServices> = AtomicPtr::new(null_mut());
static IMAGE_BASE: AtomicU64 = AtomicU64::new(0);
static IMAGE_SIZE: AtomicU64 = AtomicU64::new(0);

pub fn init(image: Handle, st: *mut SystemTable) {
    IMAGE_HANDLE.store(image, Ordering::Release);
    unsafe {
        CON_IN.store((*st).con_in, Ordering::Release);
        CON_OUT.store((*st).con_out, Ordering::Release);
        BOOT_SERVICES.store((*st).boot_services, Ordering::Release);
        RUNTIME_SERVICES.store((*st).runtime_services, Ordering::Release);
        let bs = (*st).boot_services;
        if !bs.is_null() {
            let mut ptr: *mut c_void = null_mut();
            let status = ((*bs).handle_protocol)(image, &LOADED_IMAGE_GUID, &mut ptr);
            if !is_error(status) && !ptr.is_null() {
                let loaded = ptr as *const LoadedImage;
                IMAGE_BASE.store((*loaded).image_base as u64, Ordering::Release);
                IMAGE_SIZE.store((*loaded).image_size, Ordering::Release);
            }
        }
    }
}

pub fn boot_services() -> *mut BootServices {
    BOOT_SERVICES.load(Ordering::Acquire)
}

pub fn image_handle() -> Handle {
    IMAGE_HANDLE.load(Ordering::Acquire)
}

pub fn is_error(status: Status) -> bool {
    status & (1 << 63) != 0
}

pub fn stall_us(microseconds: usize) {
    let bs = boot_services();
    if !bs.is_null() {
        unsafe {
            ((*bs).stall)(microseconds);
        }
    }
}

pub fn disable_watchdog() {
    let bs = boot_services();
    if !bs.is_null() {
        unsafe {
            ((*bs).set_watchdog_timer)(0, 0, 0, null_mut());
        }
    }
}

pub fn exit_boot_services(key: usize) -> Status {
    let bs = boot_services();
    let image = IMAGE_HANDLE.load(Ordering::Acquire);
    if bs.is_null() {
        return usize::MAX;
    }
    unsafe { ((*bs).exit_boot_services)(image, key) }
}

pub fn graphics() -> Option<GraphicsInfo> {
    let bs = boot_services();
    if bs.is_null() {
        return None;
    }

    let mut interface: *mut c_void = null_mut();
    let status =
        unsafe { ((*bs).locate_protocol)(&GRAPHICS_OUTPUT_GUID, null_mut(), &mut interface) };
    if is_error(status) || interface.is_null() {
        return None;
    }

    unsafe {
        let gop = interface as *const GraphicsOutput;
        let mode = (*gop).mode;
        if mode.is_null() {
            return None;
        }
        let info = (*mode).info;
        if info.is_null() {
            return None;
        }
        Some(GraphicsInfo {
            base: (*mode).frame_buffer_base as usize,
            size: (*mode).frame_buffer_size,
            width: (*info).horizontal_resolution as usize,
            height: (*info).vertical_resolution as usize,
            stride: (*info).pixels_per_scan_line as usize,
            pixel_format: (*info).pixel_format,
            red_mask: (*info).red_mask,
            green_mask: (*info).green_mask,
            blue_mask: (*info).blue_mask,
        })
    }
}

pub fn load_options() -> Option<String> {
    let image = IMAGE_HANDLE.load(Ordering::Acquire);
    let bs = boot_services();
    if image.is_null() || bs.is_null() {
        return None;
    }

    let mut ptr: *mut c_void = null_mut();
    let status = unsafe { ((*bs).handle_protocol)(image, &LOADED_IMAGE_GUID, &mut ptr) };
    if is_error(status) || ptr.is_null() {
        return None;
    }

    unsafe {
        let loaded = ptr as *const LoadedImage;
        let size = (*loaded).load_options_size as usize;
        let raw = (*loaded).load_options as *const u16;
        if size == 0 || raw.is_null() {
            return None;
        }

        let mut out = String::new();
        for index in 0..size / 2 {
            let unit = *raw.add(index);
            if unit == 0 {
                break;
            }
            out.push(char::from_u32(unit as u32).unwrap_or('?'));
        }

        if out.is_empty() { None } else { Some(out) }
    }
}

pub fn loaded_image() -> Option<(u64, u64)> {
    let base = IMAGE_BASE.load(Ordering::Acquire);
    let size = IMAGE_SIZE.load(Ordering::Acquire);
    if base == 0 || size == 0 {
        None
    } else {
        Some((base, size))
    }
}

pub fn reset() -> ! {
    let rt = RUNTIME_SERVICES.load(Ordering::Acquire);
    if !rt.is_null() {
        unsafe {
            ((*rt).reset_system)(0, 0, 0, null_mut());
        }
    }
    crate::arch::x86_64::halt();
}
