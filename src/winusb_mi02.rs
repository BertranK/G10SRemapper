//! `MI_02` 키보드 인터페이스 전용 Windows 내장 `WinUSB` 직결 분리,
//! 비동기 Overlapped 리더, HID 키보드 리포트 파서 및 원클릭 드라이버 전환 CLI.
//!
//! - 순수 Rust `std` + Win32 FFI (`LoadLibraryW("winusb.dll")`, `setupapi.dll`, `newdev.dll`)
//! - `WinUSB` 미설치 환경이나 `winusb.dll` 부재 시에도 크래시 없이 기존 무드라이버 모드로 100% 폴백
//! - 유휴 상태에서는 Overlapped `WaitForMultipleObjects` / 이벤트 `INFINITE` 대기로 CPU `0.00%` 유지

#![allow(non_snake_case, non_camel_case_types)]

use std::collections::{BTreeSet, HashSet};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::actions::{self, RawCodeLabel, WorkerMsg};
use crate::buttons::ButtonId;
use crate::device_match::{extract_vid_pid_from_path, VidPid};
use crate::state::AppState;
use crate::trigger_engine::{dispatch_trigger_outputs, NativeReplay, TriggerInput};
use crate::win32::{
    self, from_wide_slice, to_wide, CancelIoEx, CloseHandle, CreateEventW, CreateFileW,
    GetExitCodeProcess, GetLastError, GetProcAddress, LoadLibraryW, RegCloseKey, RegDeleteValueW,
    RegQueryValueExW, RegSetValueExW, ResetEvent, SetEvent, ShellExecuteExW, WaitForMultipleObjects,
    WaitForSingleObject, BOOL, ERROR_CANCELLED, ERROR_IO_PENDING, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ, GENERIC_WRITE, Guid, HANDLE, HKEY, HWND,
    INFINITE, INVALID_HANDLE_VALUE, KEY_QUERY_VALUE, KEY_SET_VALUE, OPEN_EXISTING, REG_MULTI_SZ,
    REG_SZ, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SW_HIDE, ShellExecuteInfoW, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};

/// G10S `MI_02` WinUSB 직결 인터페이스용 전용 GUID.
pub const MI02_INTERFACE_GUID_STR: &str = "{8B4C6D2E-4A31-4F7A-9E12-473130530002}";
pub const MI02_INTERFACE_GUID: Guid = Guid {
    data1: 0x8B4C_6D2E,
    data2: 0x4A31,
    data3: 0x4F7A,
    data4: [0x9E, 0x12, 0x47, 0x31, 0x30, 0x53, 0x00, 0x02],
};

const MAX_DEV_PATH_CHARS: usize = 512;
const READ_BUF_SIZE: usize = 64;
const TYPEMATIC_INITIAL_DELAY: Duration = Duration::from_millis(450);
const TYPEMATIC_REPEAT_INTERVAL: Duration = Duration::from_millis(33);

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_GEN_FAILURE: u32 = 31;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_OPERATION_ABORTED: u32 = 995;
const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const ERROR_BAD_COMMAND: u32 = 22;

const USBD_PIPE_TYPE_INTERRUPT: u32 = 3;

const DIGCF_PRESENT: u32 = 0x0000_0002;
const DIGCF_ALLCLASSES: u32 = 0x0000_0004;
const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;

const DIOD_INHERIT_CLASSDRVS: u32 = 0x0000_0002;
const SPDRP_SERVICE: u32 = 0x0000_0004;

const DICS_FLAG_GLOBAL: u32 = 0x0000_0001;
const DICS_FLAG_CONFIGSPECIFIC: u32 = 0x0000_0002;
const DIREG_DEV: u32 = 0x0000_0001;

const DI_ENUMSINGLEINF: u32 = 0x0001_0000;
const DI_FLAGSEX_ALLOWEXCLUDEDDRVS: u32 = 0x0000_0800;

const SPDIT_CLASSDRIVER: u32 = 0x0000_0001;
const SPDIT_COMPATDRIVER: u32 = 0x0000_0002;

const DIF_PROPERTYCHANGE: u32 = 0x0000_0012;
const DICS_ENABLE: u32 = 0x0000_0001;
const DICS_DISABLE: u32 = 0x0000_0002;
const DICS_PROPCHANGE: u32 = 0x0000_0003;

type HDEVINFO = *mut c_void;
type WINUSB_INTERFACE_HANDLE = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: HANDLE,
}

impl Default for Overlapped {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct UsbInterfaceDescriptor {
    b_length: u8,
    b_descriptor_type: u8,
    b_interface_number: u8,
    b_alternate_setting: u8,
    b_num_endpoints: u8,
    b_interface_class: u8,
    b_interface_sub_class: u8,
    b_interface_protocol: u8,
    i_interface: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct WinUsbPipeInformation {
    pipe_type: u32,
    pipe_id: u8,
    maximum_packet_size: u16,
    interval: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct FileTime {
    low_date_time: u32,
    high_date_time: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct SpDevInfoData {
    cb_size: u32,
    class_guid: Guid,
    dev_inst: u32,
    reserved: usize,
}

impl Default for SpDevInfoData {
    fn default() -> Self {
        let mut s: Self = unsafe { std::mem::zeroed() };
        s.cb_size = std::mem::size_of::<Self>() as u32;
        s
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: Guid,
    flags: u32,
    reserved: usize,
}

impl Default for SpDeviceInterfaceData {
    fn default() -> Self {
        let mut s: Self = unsafe { std::mem::zeroed() };
        s.cb_size = std::mem::size_of::<Self>() as u32;
        s
    }
}

#[repr(C)]
struct SpDeviceInterfaceDetailDataW {
    cb_size: u32,
    device_path: [u16; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SpDevInstallParamsW {
    cb_size: u32,
    flags: u32,
    flags_ex: u32,
    hwnd_parent: HWND,
    install_msg_handler: *const c_void,
    install_msg_handler_context: *const c_void,
    file_queue: HANDLE,
    class_install_reserved: usize,
    reserved: u32,
    driver_path: [u16; 260],
}

impl Default for SpDevInstallParamsW {
    fn default() -> Self {
        let mut s: Self = unsafe { std::mem::zeroed() };
        s.cb_size = std::mem::size_of::<Self>() as u32;
        s
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SpDrvInfoDataW {
    cb_size: u32,
    driver_type: u32,
    reserved: usize,
    description: [u16; 256],
    mfg_name: [u16; 256],
    provider_name: [u16; 256],
    driver_date: FileTime,
    driver_version: u64,
}

impl Default for SpDrvInfoDataW {
    fn default() -> Self {
        let mut s: Self = unsafe { std::mem::zeroed() };
        s.cb_size = std::mem::size_of::<Self>() as u32;
        s
    }
}

#[repr(C)]
struct SpDrvInfoDetailDataW {
    cb_size: u32,
    inf_date: FileTime,
    compat_ids_offset: u32,
    compat_ids_length: u32,
    reserved: usize,
    section_name: [u16; 256],
    inf_file_name: [u16; 260],
    drv_description: [u16; 256],
    hardware_id: [u16; 1],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SpClassInstallHeader {
    cb_size: u32,
    install_function: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SpPropChangeParams {
    class_install_header: SpClassInstallHeader,
    state_change: u32,
    scope: u32,
    hw_profile: u32,
}

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const Guid,
        enumerator: *const u16,
        hwnd_parent: HWND,
        flags: u32,
    ) -> HDEVINFO;
    fn SetupDiCreateDeviceInfoList(class_guid: *const Guid, hwnd_parent: HWND) -> HDEVINFO;
    fn SetupDiOpenDeviceInfoW(
        device_info_set: HDEVINFO,
        device_instance_id: *const u16,
        hwnd_parent: HWND,
        open_flags: u32,
        device_info_data: *mut SpDevInfoData,
    ) -> BOOL;
    fn SetupDiEnumDeviceInfo(
        device_info_set: HDEVINFO,
        member_index: u32,
        device_info_data: *mut SpDevInfoData,
    ) -> BOOL;
    fn SetupDiGetDeviceInstanceIdW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        device_instance_id: *mut u16,
        device_instance_id_size: u32,
        required_size: *mut u32,
    ) -> BOOL;
    fn SetupDiGetDeviceRegistryPropertyW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        property: u32,
        property_reg_data_type: *mut u32,
        property_buffer: *mut u8,
        property_buffer_size: u32,
        required_size: *mut u32,
    ) -> BOOL;
    fn SetupDiEnumDeviceInterfaces(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        interface_class_guid: *const Guid,
        member_index: u32,
        device_interface_data: *mut SpDeviceInterfaceData,
    ) -> BOOL;
    fn SetupDiGetDeviceInterfaceDetailW(
        device_info_set: HDEVINFO,
        device_interface_data: *const SpDeviceInterfaceData,
        device_interface_detail_data: *mut SpDeviceInterfaceDetailDataW,
        device_interface_detail_data_size: u32,
        required_size: *mut u32,
        device_info_data: *mut SpDevInfoData,
    ) -> BOOL;
    fn SetupDiOpenDevRegKey(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        scope: u32,
        hw_profile: u32,
        key_type: u32,
        sam_desired: u32,
    ) -> HKEY;
    fn SetupDiGetDeviceInstallParamsW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        device_install_params: *mut SpDevInstallParamsW,
    ) -> BOOL;
    fn SetupDiSetDeviceInstallParamsW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        device_install_params: *const SpDevInstallParamsW,
    ) -> BOOL;
    fn SetupDiBuildDriverInfoList(
        device_info_set: HDEVINFO,
        device_info_data: *mut SpDevInfoData,
        driver_type: u32,
    ) -> BOOL;
    fn SetupDiEnumDriverInfoW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        driver_type: u32,
        member_index: u32,
        driver_info_data: *mut SpDrvInfoDataW,
    ) -> BOOL;
    fn SetupDiGetDriverInfoDetailW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        driver_info_data: *const SpDrvInfoDataW,
        driver_info_detail_data: *mut SpDrvInfoDetailDataW,
        driver_info_detail_data_size: u32,
        required_size: *mut u32,
    ) -> BOOL;
    fn SetupDiSetSelectedDriverW(
        device_info_set: HDEVINFO,
        device_info_data: *mut SpDevInfoData,
        driver_info_data: *mut SpDrvInfoDataW,
    ) -> BOOL;
    fn SetupDiDestroyDriverInfoList(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        driver_type: u32,
    ) -> BOOL;
    fn SetupDiSetClassInstallParamsW(
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
        class_install_params: *const SpClassInstallHeader,
        class_install_params_size: u32,
    ) -> BOOL;
    fn SetupDiCallClassInstaller(
        install_function: u32,
        device_info_set: HDEVINFO,
        device_info_data: *const SpDevInfoData,
    ) -> BOOL;
    fn SetupDiDestroyDeviceInfoList(device_info_set: HDEVINFO) -> BOOL;
}

type WinUsbInitializeFn =
    unsafe extern "system" fn(HANDLE, *mut WINUSB_INTERFACE_HANDLE) -> BOOL;
type WinUsbFreeFn = unsafe extern "system" fn(WINUSB_INTERFACE_HANDLE) -> BOOL;
type WinUsbQueryInterfaceSettingsFn =
    unsafe extern "system" fn(WINUSB_INTERFACE_HANDLE, u8, *mut UsbInterfaceDescriptor) -> BOOL;
type WinUsbQueryPipeFn =
    unsafe extern "system" fn(WINUSB_INTERFACE_HANDLE, u8, u8, *mut WinUsbPipeInformation) -> BOOL;
type WinUsbReadPipeFn = unsafe extern "system" fn(
    WINUSB_INTERFACE_HANDLE,
    u8,
    *mut u8,
    u32,
    *mut u32,
    *mut Overlapped,
) -> BOOL;
type WinUsbGetOverlappedResultFn =
    unsafe extern "system" fn(WINUSB_INTERFACE_HANDLE, *mut Overlapped, *mut u32, BOOL) -> BOOL;
type WinUsbAbortPipeFn = unsafe extern "system" fn(WINUSB_INTERFACE_HANDLE, u8) -> BOOL;

type DiInstallDeviceFn = unsafe extern "system" fn(
    HWND,
    HDEVINFO,
    *mut SpDevInfoData,
    *mut SpDrvInfoDataW,
    u32,
    *mut BOOL,
) -> BOOL;

struct WinUsbApi {
    initialize: WinUsbInitializeFn,
    free: WinUsbFreeFn,
    query_interface_settings: WinUsbQueryInterfaceSettingsFn,
    query_pipe: WinUsbQueryPipeFn,
    read_pipe: WinUsbReadPipeFn,
    get_overlapped_result: WinUsbGetOverlappedResultFn,
    abort_pipe: WinUsbAbortPipeFn,
}

static WINUSB_API: OnceLock<Option<WinUsbApi>> = OnceLock::new();

unsafe fn load_proc<T>(module: win32::HMODULE, name: &[u8]) -> Option<T> {
    let p = GetProcAddress(module, name.as_ptr());
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&p))
    }
}

fn load_winusb_api() -> Option<&'static WinUsbApi> {
    WINUSB_API
        .get_or_init(|| unsafe {
            let dll = to_wide("winusb.dll");
            let module = LoadLibraryW(dll.as_ptr());
            if module.is_null() {
                return None;
            }
            Some(WinUsbApi {
                initialize: load_proc(module, b"WinUsb_Initialize\0")?,
                free: load_proc(module, b"WinUsb_Free\0")?,
                query_interface_settings: load_proc(module, b"WinUsb_QueryInterfaceSettings\0")?,
                query_pipe: load_proc(module, b"WinUsb_QueryPipe\0")?,
                read_pipe: load_proc(module, b"WinUsb_ReadPipe\0")?,
                get_overlapped_result: load_proc(module, b"WinUsb_GetOverlappedResult\0")?,
                abort_pipe: load_proc(module, b"WinUsb_AbortPipe\0")?,
            })
        })
        .as_ref()
}

fn load_di_install_device() -> Result<DiInstallDeviceFn, String> {
    unsafe {
        let dll = to_wide("newdev.dll");
        let module = LoadLibraryW(dll.as_ptr());
        if module.is_null() {
            return Err(format!("Failed to load newdev.dll (error {})", GetLastError()));
        }
        load_proc(module, b"DiInstallDevice\0")
            .ok_or_else(|| "DiInstallDevice symbol not found in newdev.dll".to_string())
    }
}

struct DevInfoListGuard(HDEVINFO);

impl Drop for DevInfoListGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

/// `&MI_02` 토큰이 정확히 경계(끝, `\`, `&`, `#`)로 끝나는지 검사한다 (`MI_020` 등 오탐 방지).
pub fn contains_exact_mi02_token(s: &str) -> bool {
    let upper = s.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    let needle = b"&MI_02";
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let after_ok = if i + needle.len() == bytes.len() {
                true
            } else {
                matches!(bytes[i + needle.len()], b'\\' | b'&' | b'#')
            };
            if after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// USB 장치 인스턴스 ID가 대상 `VID/PID`의 `&MI_02` 노드인지 엄격하게 검증한다.
/// (`MI_00`, `MI_03`, 복합 부모 `USB\VID_...&PID_...\...`, `HID\...`, `BTHLE...` 모두 배제)
pub fn is_target_mi02_instance_id(instance_id: &str, targets: &[VidPid]) -> bool {
    let upper = instance_id.trim().to_ascii_uppercase();
    if !upper.starts_with("USB\\") {
        return false;
    }
    if !contains_exact_mi02_token(&upper) {
        return false;
    }
    extract_vid_pid_from_path(&upper)
        .map(|vp| targets.contains(&vp))
        .unwrap_or(false)
}

/// WinUSB 장치 인터페이스 경로(`\\?\usb#vid_1915&pid_1025&mi_02#...`)가 대상인지 검증한다.
pub fn is_target_mi02_interface_path(path: &str, targets: &[VidPid]) -> Option<VidPid> {
    let upper = path.trim().to_ascii_uppercase();
    if !upper.contains("USB#") && !upper.contains("USB\\") {
        return None;
    }
    if !contains_exact_mi02_token(&upper) {
        return None;
    }
    let vp = extract_vid_pid_from_path(&upper)?;
    if targets.contains(&vp) {
        Some(vp)
    } else {
        None
    }
}

pub fn parse_guid_str(s: &str) -> Option<Guid> {
    let trimmed = s.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5
        || parts[0].len() != 8
        || parts[1].len() != 4
        || parts[2].len() != 4
        || parts[3].len() != 4
        || parts[4].len() != 12
    {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let p3 = parts[3];
    let p4 = parts[4];
    let mut data4 = [0u8; 8];
    data4[0] = u8::from_str_radix(&p3[0..2], 16).ok()?;
    data4[1] = u8::from_str_radix(&p3[2..4], 16).ok()?;
    for (i, slot) in data4[2..].iter_mut().enumerate() {
        let start = i * 2;
        *slot = u8::from_str_radix(&p4[start..start + 2], 16).ok()?;
    }
    Some(Guid {
        data1,
        data2,
        data3,
        data4,
    })
}

pub fn parse_reg_multi_sz(wide: &[u16]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, &ch) in wide.iter().enumerate() {
        if ch == 0 {
            if idx == start {
                return out;
            }
            let s = String::from_utf16_lossy(&wide[start..idx]).trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            start = idx + 1;
        }
    }
    if start < wide.len() {
        let s = String::from_utf16_lossy(&wide[start..]).trim().to_string();
        if !s.is_empty() {
            out.push(s);
        }
    }
    out
}

pub fn encode_reg_multi_sz(items: &[&str]) -> Vec<u16> {
    let mut out = Vec::new();
    for item in items {
        let mut wide = to_wide(item);
        if wide.is_empty() {
            wide.push(0);
        }
        out.extend_from_slice(&wide);
    }
    out.push(0);
    out
}

#[derive(Debug, Clone)]
pub struct Mi02UsbNode {
    pub instance_id: String,
    pub vid_pid: VidPid,
    pub service: String,
    pub interface_guids: Vec<Guid>,
}

fn read_device_service(h_dev_info: HDEVINFO, did: &SpDevInfoData) -> String {
    unsafe {
        let mut reg_ty: u32 = 0;
        let mut buf = [0u16; 128];
        let ok = SetupDiGetDeviceRegistryPropertyW(
            h_dev_info,
            did,
            SPDRP_SERVICE,
            &mut reg_ty,
            buf.as_mut_ptr() as *mut u8,
            (buf.len() * 2) as u32,
            ptr::null_mut(),
        );
        if ok == 0 {
            String::new()
        } else {
            from_wide_slice(&buf)
        }
    }
}

fn read_device_interface_guids(h_dev_info: HDEVINFO, did: &SpDevInfoData) -> Vec<Guid> {
    unsafe {
        let hkey = SetupDiOpenDevRegKey(
            h_dev_info,
            did,
            DICS_FLAG_GLOBAL,
            0,
            DIREG_DEV,
            KEY_QUERY_VALUE,
        );
        if hkey.is_null() || hkey == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let _guard = RegKeyGuard(hkey);

        let mut guids = Vec::new();
        for val_name in ["DeviceInterfaceGUIDs", "DeviceInterfaceGUID"] {
            let name_w = to_wide(val_name);
            let mut ty: u32 = 0;
            let mut bytes: u32 = 0;
            if RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                ptr::null(),
                &mut ty,
                ptr::null_mut(),
                &mut bytes,
            ) != 0
                || bytes < 2
                || bytes > 16_384
            {
                continue;
            }
            let mut buf = vec![0u16; (bytes as usize + 1) / 2 + 2];
            let mut actual = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                ptr::null(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut actual,
            ) == 0
            {
                let used_u16 = (actual as usize / 2).min(buf.len());
                if ty == REG_MULTI_SZ {
                    for s in parse_reg_multi_sz(&buf[..used_u16]) {
                        if let Some(g) = parse_guid_str(&s) {
                            if !guids.contains(&g) {
                                guids.push(g);
                            }
                        }
                    }
                } else if ty == REG_SZ {
                    let s = from_wide_slice(&buf[..used_u16]);
                    if let Some(g) = parse_guid_str(&s) {
                        if !guids.contains(&g) {
                            guids.push(g);
                        }
                    }
                }
            }
        }
        guids
    }
}

/// 현재 연결된 `USB\VID_...&MI_02` 노드를 읽기 전용으로 열거한다.
pub fn find_target_mi02_usb_nodes(targets: &[VidPid]) -> Vec<Mi02UsbNode> {
    if targets.is_empty() {
        return Vec::new();
    }
    let enum_w = to_wide("USB");
    let h = unsafe {
        SetupDiGetClassDevsW(
            ptr::null(),
            enum_w.as_ptr(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let _guard = DevInfoListGuard(h);

    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut did = SpDevInfoData::default();
        if unsafe { SetupDiEnumDeviceInfo(h, idx, &mut did) } == 0 {
            break;
        }
        idx += 1;

        let mut id_buf = [0u16; MAX_DEV_PATH_CHARS];
        if unsafe {
            SetupDiGetDeviceInstanceIdW(
                h,
                &did,
                id_buf.as_mut_ptr(),
                id_buf.len() as u32,
                ptr::null_mut(),
            )
        } == 0
        {
            continue;
        }
        let instance_id = from_wide_slice(&id_buf);
        if !is_target_mi02_instance_id(&instance_id, targets) {
            continue;
        }
        let Some(vid_pid) = extract_vid_pid_from_path(&instance_id) else {
            continue;
        };
        let service = read_device_service(h, &did);
        let interface_guids = read_device_interface_guids(h, &did);
        out.push(Mi02UsbNode {
            instance_id,
            vid_pid,
            service,
            interface_guids,
        });
    }
    out
}

pub fn has_target_mi02_usb_node(targets: &[VidPid]) -> bool {
    !find_target_mi02_usb_nodes(targets).is_empty()
}

fn enumerate_interface_paths_by_guid(guid: &Guid) -> Vec<String> {
    let h = unsafe {
        SetupDiGetClassDevsW(
            guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let _guard = DevInfoListGuard(h);

    let mut paths = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut if_data = SpDeviceInterfaceData::default();
        if unsafe { SetupDiEnumDeviceInterfaces(h, ptr::null(), guid, idx, &mut if_data) } == 0 {
            break;
        }
        idx += 1;

        let mut req_bytes: u32 = 0;
        let ok_probe = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                h,
                &if_data,
                ptr::null_mut(),
                0,
                &mut req_bytes,
                ptr::null_mut(),
            )
        };
        let err = unsafe { GetLastError() };
        if ok_probe != 0 || err != ERROR_INSUFFICIENT_BUFFER || req_bytes < 8 || req_bytes > 16_384
        {
            continue;
        }

        let mut buf = vec![0u8; req_bytes as usize + 4];
        let detail_ptr = buf.as_mut_ptr() as *mut SpDeviceInterfaceDetailDataW;
        unsafe {
            (*detail_ptr).cb_size = std::mem::size_of::<SpDeviceInterfaceDetailDataW>() as u32;
        }
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                h,
                &if_data,
                detail_ptr,
                buf.len() as u32,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        } != 0
        {
            let path_offset = std::mem::offset_of!(SpDeviceInterfaceDetailDataW, device_path);
            if buf.len() > path_offset {
                let u16_slice = unsafe {
                    std::slice::from_raw_parts(
                        buf.as_ptr().add(path_offset) as *const u16,
                        (buf.len() - path_offset) / 2,
                    )
                };
                let p = from_wide_slice(u16_slice);
                if !p.is_empty() {
                    paths.push(p);
                }
            }
        }
    }
    paths
}

/// `MI02_INTERFACE_GUID` 우선 탐색 + Zadig 등 기존 WinUSB(`DeviceInterfaceGUIDs`) 폴백으로
/// 현재 접근 가능한 대상 `MI_02` WinUSB 장치 경로를 찾는다.
pub fn find_mi02_winusb_device_paths(targets: &[VidPid]) -> Vec<(String, VidPid)> {
    if targets.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    let mut seen_upper = HashSet::new();

    for path in enumerate_interface_paths_by_guid(&MI02_INTERFACE_GUID) {
        if let Some(vp) = is_target_mi02_interface_path(&path, targets) {
            let key = path.to_ascii_uppercase();
            if seen_upper.insert(key) {
                results.push((path, vp));
            }
        }
    }

    for node in find_target_mi02_usb_nodes(targets) {
        if !node.service.eq_ignore_ascii_case("winusb") {
            continue;
        }
        for guid in &node.interface_guids {
            if *guid == MI02_INTERFACE_GUID {
                continue;
            }
            for path in enumerate_interface_paths_by_guid(guid) {
                if let Some(vp) = is_target_mi02_interface_path(&path, targets) {
                    let key = path.to_ascii_uppercase();
                    if seen_upper.insert(key) {
                        results.push((path, vp));
                    }
                }
            }
        }
    }

    results
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidKeyboardReport {
    pub modifiers: u8,
    pub keys: Vec<u8>,
    pub is_rollover: bool,
}

/// USB HID 키보드 리포트(8바이트 표준 Boot 및 9바이트 이상 Report ID 포함/미포함)를 파싱한다.
pub fn parse_hid_keyboard_report(report: &[u8]) -> Option<HidKeyboardReport> {
    if report.len() < 3 {
        return None;
    }

    // USB HID 스펙상 Report ID 0은 예약값이므로, len >= 9이면서 report[0] != 0 && report[2] == 0이면
    // [report_id, modifiers, reserved(0), k0..] 레이아웃으로 판단한다.
    let (modifiers, key_slice) = if report.len() >= 9 && report[0] != 0 && report[2] == 0 {
        (report[1], &report[3..report.len().min(19)])
    } else {
        (report[0], &report[2..report.len().min(18)])
    };

    let mut is_rollover = false;
    let mut keys = Vec::with_capacity(key_slice.len());
    for &usage in key_slice {
        if usage == 0x00 {
            continue;
        }
        if matches!(usage, 0x01 | 0x02 | 0x03) {
            is_rollover = true;
            continue;
        }
        if !keys.contains(&usage) {
            keys.push(usage);
        }
    }

    Some(HidKeyboardReport {
        modifiers,
        keys,
        is_rollover,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyboardTransition {
    pub pressed_modifiers: Vec<u8>,
    pub released_modifiers: Vec<u8>,
    pub pressed_keys: Vec<u8>,
    pub released_keys: Vec<u8>,
}

/// HID 키보드 상태 변화(press / release 에지) 추적기.
#[derive(Debug, Default)]
pub struct KeyboardStateTracker {
    held_modifiers: u8,
    held_keys: BTreeSet<u8>,
}

impl KeyboardStateTracker {
    pub fn update(&mut self, report: &HidKeyboardReport) -> KeyboardTransition {
        if report.is_rollover {
            return KeyboardTransition::default();
        }

        let mut tr = KeyboardTransition::default();
        for bit in 0..8u8 {
            let mask = 1u8 << bit;
            let was = (self.held_modifiers & mask) != 0;
            let now = (report.modifiers & mask) != 0;
            if !was && now {
                tr.pressed_modifiers.push(bit);
            } else if was && !now {
                tr.released_modifiers.push(bit);
            }
        }
        self.held_modifiers = report.modifiers;

        let next_keys: BTreeSet<u8> = report.keys.iter().copied().collect();
        for &k in &self.held_keys {
            if !next_keys.contains(&k) {
                tr.released_keys.push(k);
            }
        }
        for &k in &next_keys {
            if !self.held_keys.contains(&k) {
                tr.pressed_keys.push(k);
            }
        }
        self.held_keys = next_keys;
        tr
    }

    pub fn release_all(&mut self) -> KeyboardTransition {
        let mut tr = KeyboardTransition::default();
        for bit in 0..8u8 {
            if (self.held_modifiers & (1u8 << bit)) != 0 {
                tr.released_modifiers.push(bit);
            }
        }
        for k in &self.held_keys {
            tr.released_keys.push(*k);
        }
        self.held_modifiers = 0;
        self.held_keys.clear();
        tr
    }
}

/// HID 키보드 리포트 바이트 0 모디파이어 비트(0..7) → Windows VK 코드.
pub fn modifier_bit_to_vk(bit_index: u8) -> Option<u16> {
    match bit_index {
        0 => Some(0xA2), // VK_LCONTROL
        1 => Some(0xA0), // VK_LSHIFT
        2 => Some(0xA4), // VK_LMENU
        3 => Some(0x5B), // VK_LWIN
        4 => Some(0xA3), // VK_RCONTROL
        5 => Some(0xA1), // VK_RSHIFT
        6 => Some(0xA5), // VK_RMENU
        7 => Some(0x5C), // VK_RWIN
        _ => None,
    }
}

/// G10S `MI_02` 키보드 채널 버튼 매핑 (`Usage Page 0x07` → `ButtonId`).
pub fn hid_usage_to_g10s_button(usage: u8) -> Option<ButtonId> {
    match usage {
        0x52 => Some(ButtonId::KeyUp),
        0x51 => Some(ButtonId::KeyDown),
        0x50 => Some(ButtonId::KeyLeft),
        0x4F => Some(ButtonId::KeyRight),
        0x4B => Some(ButtonId::KeyPgUp),
        0x4E => Some(ButtonId::KeyPgDn),
        0x2A | 0x4C => Some(ButtonId::KeyDel),
        0x65 => Some(ButtonId::KeyMenu),
        _ => None,
    }
}

/// USB HID Usage Page `0x07` (Keyboard/Keypad) 전체 표준 Usage → Windows VK 매핑.
pub fn hid_usage_to_vk(usage: u8) -> Option<u16> {
    match usage {
        // 0x04..=0x1D: A..Z -> 'A'..'Z' (0x41..=0x5A)
        0x04..=0x1D => Some(0x41 + (usage - 0x04) as u16),
        // 0x1E..=0x26: 1..9 -> '1'..'9' (0x31..=0x39)
        0x1E..=0x26 => Some(0x31 + (usage - 0x1E) as u16),
        // 0x27: 0 -> '0' (0x30)
        0x27 => Some(0x30),
        0x28 => Some(0x0D), // Enter -> VK_RETURN
        0x29 => Some(0x1B), // Esc -> VK_ESCAPE
        0x2A => Some(0x08), // Backspace -> VK_BACK
        0x2B => Some(0x09), // Tab -> VK_TAB
        0x2C => Some(0x20), // Spacebar -> VK_SPACE
        0x2D => Some(0xBD), // - / _ -> VK_OEM_MINUS
        0x2E => Some(0xBB), // = / + -> VK_OEM_PLUS
        0x2F => Some(0xDB), // [ / { -> VK_OEM_4
        0x30 => Some(0xDD), // ] / } -> VK_OEM_6
        0x31 => Some(0xDC), // \ / | -> VK_OEM_5
        0x32 => Some(0xDC), // Non-US # / ~ -> VK_OEM_5
        0x33 => Some(0xBA), // ; / : -> VK_OEM_1
        0x34 => Some(0xDE), // ' / " -> VK_OEM_7
        0x35 => Some(0xC0), // ` / ~ -> VK_OEM_3
        0x36 => Some(0xBC), // , / < -> VK_OEM_COMMA
        0x37 => Some(0xBE), // . / > -> VK_OEM_PERIOD
        0x38 => Some(0xBF), // / / ? -> VK_OEM_2
        0x39 => Some(0x14), // Caps Lock -> VK_CAPITAL
        // 0x3A..=0x45: F1..F12 -> VK_F1..VK_F12 (0x70..=0x7B)
        0x3A..=0x45 => Some(0x70 + (usage - 0x3A) as u16),
        0x46 => Some(0x2C), // PrintScreen -> VK_SNAPSHOT
        0x47 => Some(0x91), // ScrollLock -> VK_SCROLL
        0x48 => Some(0x13), // Pause -> VK_PAUSE
        0x49 => Some(0x2D), // Insert -> VK_INSERT
        0x4A => Some(0x24), // Home -> VK_HOME
        0x4B => Some(0x21), // PageUp -> VK_PRIOR
        0x4C => Some(0x2E), // Delete Forward -> VK_DELETE
        0x4D => Some(0x23), // End -> VK_END
        0x4E => Some(0x22), // PageDown -> VK_NEXT
        0x4F => Some(0x27), // RightArrow -> VK_RIGHT
        0x50 => Some(0x25), // LeftArrow -> VK_LEFT
        0x51 => Some(0x28), // DownArrow -> VK_DOWN
        0x52 => Some(0x26), // UpArrow -> VK_UP
        0x53 => Some(0x90), // NumLock -> VK_NUMLOCK
        0x54 => Some(0x6F), // Keypad / -> VK_DIVIDE
        0x55 => Some(0x6A), // Keypad * -> VK_MULTIPLY
        0x56 => Some(0x6D), // Keypad - -> VK_SUBTRACT
        0x57 => Some(0x6B), // Keypad + -> VK_ADD
        0x58 => Some(0x0D), // Keypad Enter -> VK_RETURN
        // 0x59..=0x61: Keypad 1..9 -> VK_NUMPAD1..VK_NUMPAD9 (0x61..=0x69)
        0x59..=0x61 => Some(0x61 + (usage - 0x59) as u16),
        0x62 => Some(0x60), // Keypad 0 -> VK_NUMPAD0
        0x63 => Some(0x6E), // Keypad . -> VK_DECIMAL
        0x64 => Some(0xE2), // Non-US \ / | -> VK_OEM_102
        0x65 => Some(0x5D), // Application -> VK_APPS
        0x67 => Some(0xBB), // Keypad = -> VK_OEM_PLUS
        // 0x68..=0x73: F13..F24 -> VK_F13..VK_F24 (0x7C..=0x87)
        0x68..=0x73 => Some(0x7C + (usage - 0x68) as u16),
        0x75 => Some(0x2F), // Help -> VK_HELP
        0x7F => Some(0xAD), // Mute -> VK_VOLUME_MUTE
        0x80 => Some(0xAF), // Volume Up -> VK_VOLUME_UP
        0x81 => Some(0xAE), // Volume Down -> VK_VOLUME_DOWN
        0x90 => Some(0x15), // LANG1 / 한영 -> VK_HANGUL
        0x91 => Some(0x19), // LANG2 / 한자 -> VK_HANJA
        // 0xE0..=0xE7: Left/Right Modifiers
        0xE0..=0xE7 => modifier_bit_to_vk(usage - 0xE0),
        _ => None,
    }
}

/// Passthrough 일반 키가 눌려 있는 동안에만 동작하는 타이포매틱 반복 상태 머신.
/// 키가 떼어지면 `wait_timeout_ms`가 `INFINITE`를 반환해 유휴 CPU `0.00%`를 유지한다.
#[derive(Debug, Default)]
pub struct TypematicState {
    held: Option<(u8, u16, Instant)>,
}

impl TypematicState {
    pub fn on_key_down(&mut self, usage: u8, vk: u16, now: Instant) {
        self.held = Some((usage, vk, now + TYPEMATIC_INITIAL_DELAY));
    }

    pub fn on_key_up(&mut self, usage: u8) {
        if let Some((cur, _, _)) = self.held {
            if cur == usage {
                self.held = None;
            }
        }
    }

    pub fn clear(&mut self) {
        self.held = None;
    }

    pub fn wait_timeout_ms(&self, now: Instant) -> u32 {
        let Some((_, _, due)) = self.held else {
            return INFINITE;
        };
        let rem = due.saturating_duration_since(now);
        (rem.as_millis() as u32).max(1)
    }

    pub fn poll_due(&mut self, now: Instant) -> Option<u16> {
        let (usage, vk, due) = self.held?;
        if now >= due {
            self.held = Some((usage, vk, now + TYPEMATIC_REPEAT_INTERVAL));
            Some(vk)
        } else {
            None
        }
    }
}

pub struct WinUsbMi02ThreadHandle {
    stop_event: usize,
    join: Option<thread::JoinHandle<()>>,
}

impl WinUsbMi02ThreadHandle {
    pub fn stop(mut self) {
        if self.stop_event != 0 {
            unsafe {
                SetEvent(self.stop_event as HANDLE);
            }
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        if self.stop_event != 0 {
            unsafe {
                CloseHandle(self.stop_event as HANDLE);
            }
            self.stop_event = 0;
        }
    }
}

pub fn spawn_winusb_mi02_thread(state: Arc<AppState>) -> WinUsbMi02ThreadHandle {
    let stop_ev = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    let rescan_ev = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
    let stop_usize = stop_ev as usize;
    let rescan_usize = rescan_ev as usize;
    state.set_mi02_rescan_event(rescan_usize);

    let state_thread = Arc::clone(&state);
    let join = thread::Builder::new()
        .name("g10s-winusb-mi02".to_string())
        .spawn(move || {
            run_winusb_loop(
                state_thread,
                stop_usize as HANDLE,
                rescan_usize as HANDLE,
            );
            unsafe {
                if rescan_usize != 0 {
                    CloseHandle(rescan_usize as HANDLE);
                }
            }
        })
        .ok();

    WinUsbMi02ThreadHandle {
        stop_event: stop_usize,
        join,
    }
}

fn is_stop_signaled(stop_event: HANDLE) -> bool {
    if stop_event.is_null() {
        return true;
    }
    unsafe { WaitForSingleObject(stop_event, 0) == WAIT_OBJECT_0 }
}

fn wait_stop_or_rescan(stop_event: HANDLE, rescan_event: HANDLE, timeout_ms: u32) -> bool {
    if stop_event.is_null() {
        return false;
    }
    unsafe {
        if rescan_event.is_null() {
            WaitForSingleObject(stop_event, timeout_ms) != WAIT_OBJECT_0
        } else {
            let handles = [stop_event, rescan_event];
            let res = WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms);
            res != WAIT_OBJECT_0
        }
    }
}

fn run_winusb_loop(state: Arc<AppState>, stop_event: HANDLE, rescan_event: HANDLE) {
    let Some(api) = load_winusb_api() else {
        // winusb.dll 부재 환경에서는 크래시 없이 종료 신호만 무한 대기
        state.set_mi02_winusb_active(false, None);
        if !stop_event.is_null() {
            unsafe {
                WaitForSingleObject(stop_event, INFINITE);
            }
        }
        state.set_mi02_rescan_event(0);
        return;
    };

    let mut pending_burst_retries: u8 = 0;

    while !state.shutdown.load(Ordering::Acquire) && !is_stop_signaled(stop_event) {
        if state.is_mi02_io_paused() {
            state.set_mi02_winusb_active(false, None);
            let handles = [stop_event, rescan_event];
            let res = if rescan_event.is_null() {
                unsafe { WaitForSingleObject(stop_event, INFINITE) }
            } else {
                unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) }
            };
            if res == WAIT_OBJECT_0 {
                break;
            }
            pending_burst_retries = 5;
            continue;
        }

        let targets = state.target_vid_pids.read().unwrap().clone();
        state.refresh_mi02_presence();
        let candidates = find_mi02_winusb_device_paths(&targets);

        if let Some((dev_path, _vp)) = candidates.into_iter().next() {
            run_winusb_session(&state, api, &dev_path, stop_event, rescan_event);
            state.set_mi02_winusb_active(false, None);
            if state.shutdown.load(Ordering::Acquire) || is_stop_signaled(stop_event) {
                break;
            }
            if state.is_mi02_io_paused() {
                continue;
            }
            // 장치 뽑힘/드라이버 재시작 직후 재연결 가능성 흡수용 짧은 대기 1회
            pending_burst_retries = 4;
            if !wait_stop_or_rescan(stop_event, rescan_event, 350) {
                break;
            }
            continue;
        }

        state.set_mi02_winusb_active(false, None);
        if pending_burst_retries > 0 {
            pending_burst_retries -= 1;
            if !wait_stop_or_rescan(stop_event, rescan_event, 350) {
                break;
            }
        } else {
            // 유휴 시 100% 블로킹 INFINITE 대기 (CPU 0.00%)
            let handles = [stop_event, rescan_event];
            let res = if rescan_event.is_null() {
                unsafe { WaitForSingleObject(stop_event, INFINITE) }
            } else {
                unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) }
            };
            if res == WAIT_OBJECT_0 {
                break;
            }
            // rescan_event 수신 시 드라이버 재시작 지연을 흡수하기 위한 짧은 버스트 활성화
            pending_burst_retries = 5;
        }
    }

    state.set_mi02_winusb_active(false, None);
    state.set_mi02_rescan_event(0);
}

fn find_interrupt_in_pipe(api: &WinUsbApi, winusb_h: WINUSB_INTERFACE_HANDLE) -> Option<u8> {
    let mut iface = UsbInterfaceDescriptor::default();
    if unsafe { (api.query_interface_settings)(winusb_h, 0, &mut iface) } == 0 {
        return None;
    }
    for idx in 0..iface.b_num_endpoints {
        let mut pipe = WinUsbPipeInformation::default();
        if unsafe { (api.query_pipe)(winusb_h, 0, idx, &mut pipe) } != 0
            && (pipe.pipe_id & 0x80) != 0
            && pipe.pipe_type == USBD_PIPE_TYPE_INTERRUPT
        {
            return Some(pipe.pipe_id);
        }
    }
    None
}

fn run_winusb_session(
    state: &Arc<AppState>,
    api: &WinUsbApi,
    dev_path: &str,
    stop_event: HANDLE,
    rescan_event: HANDLE,
) {
    let path_w = to_wide(dev_path);
    let dev_h = unsafe {
        CreateFileW(
            path_w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        )
    };
    if dev_h.is_null() || dev_h == INVALID_HANDLE_VALUE {
        return;
    }
    let _dev_guard = HandleGuard(dev_h);

    let mut winusb_h: WINUSB_INTERFACE_HANDLE = ptr::null_mut();
    if unsafe { (api.initialize)(dev_h, &mut winusb_h) } == 0 || winusb_h.is_null() {
        return;
    }

    let Some(pipe_id) = find_interrupt_in_pipe(api, winusb_h) else {
        unsafe {
            (api.free)(winusb_h);
        }
        return;
    };

    let io_ev = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if io_ev.is_null() {
        unsafe {
            (api.free)(winusb_h);
        }
        return;
    }
    let _io_ev_guard = HandleGuard(io_ev);

    state.set_mi02_winusb_active(true, Some(dev_path.to_string()));

    let mut buf = vec![0u8; READ_BUF_SIZE];
    let mut ov = Overlapped::default();
    let mut tracker = KeyboardStateTracker::default();
    let mut typematic = TypematicState::default();
    let mut routed_to_trigger: BTreeSet<ButtonId> = BTreeSet::new();
    let mut injected_down_vks: BTreeSet<u16> = BTreeSet::new();
    let mut io_pending = false;

    loop {
        if state.shutdown.load(Ordering::Acquire)
            || is_stop_signaled(stop_event)
            || state.is_mi02_io_paused()
        {
            break;
        }

        if !io_pending {
            unsafe {
                ResetEvent(io_ev);
            }
            ov = Overlapped::default();
            ov.h_event = io_ev;
            let mut read_len: u32 = 0;
            let ok = unsafe {
                (api.read_pipe)(
                    winusb_h,
                    pipe_id,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read_len,
                    &mut ov,
                )
            };
            if ok != 0 {
                if read_len > 0 {
                    process_mi02_report(
                        state,
                        &buf[..read_len as usize],
                        &mut tracker,
                        &mut typematic,
                        &mut routed_to_trigger,
                        &mut injected_down_vks,
                    );
                }
                continue;
            }
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                break;
            }
            io_pending = true;
        }

        let wait_ms = typematic.wait_timeout_ms(Instant::now());
        let (handle_cnt, handles) = if rescan_event.is_null() {
            (2u32, [io_ev, stop_event, ptr::null_mut()])
        } else {
            (3u32, [io_ev, stop_event, rescan_event])
        };
        let wait_res = unsafe { WaitForMultipleObjects(handle_cnt, handles.as_ptr(), 0, wait_ms) };
        if wait_res == WAIT_OBJECT_0 {
            let mut xfer: u32 = 0;
            let ov_ok = unsafe { (api.get_overlapped_result)(winusb_h, &mut ov, &mut xfer, 0) };
            io_pending = false;
            if ov_ok == 0 {
                let err = unsafe { GetLastError() };
                if matches!(
                    err,
                    ERROR_DEVICE_NOT_CONNECTED
                        | ERROR_GEN_FAILURE
                        | ERROR_OPERATION_ABORTED
                        | ERROR_BAD_COMMAND
                ) {
                    break;
                }
                continue;
            }
            if xfer > 0 {
                process_mi02_report(
                    state,
                    &buf[..xfer as usize],
                    &mut tracker,
                    &mut typematic,
                    &mut routed_to_trigger,
                    &mut injected_down_vks,
                );
            }
        } else if wait_res == WAIT_OBJECT_0 + 1 {
            break;
        } else if !rescan_event.is_null() && wait_res == WAIT_OBJECT_0 + 2 {
            let targets = state.target_vid_pids.read().unwrap().clone();
            if state.is_mi02_io_paused()
                || is_target_mi02_interface_path(dev_path, &targets).is_none()
            {
                break;
            }
            continue;
        } else if wait_res == WAIT_TIMEOUT {
            if let Some(vk) = typematic.poll_due(Instant::now()) {
                if state.is_learn_mode() && !state.is_paused() && !state.is_recording() {
                    typematic.clear();
                } else {
                    actions::send_single_key_event(vk, false);
                }
            }
        } else {
            break;
        }
    }

    // 대기 중인 Overlapped I/O를 반드시 취소·완료 대기한 뒤 버퍼/핸들을 해제한다.
    if io_pending {
        unsafe {
            (api.abort_pipe)(winusb_h, pipe_id);
            CancelIoEx(dev_h, (&mut ov as *mut Overlapped) as *mut c_void);
            let mut dummy: u32 = 0;
            WaitForSingleObject(io_ev, 500);
            (api.get_overlapped_result)(winusb_h, &mut ov, &mut dummy, 1);
        }
    }

    typematic.clear();
    let release_all = tracker.release_all();
    for bit in release_all.released_modifiers {
        if let Some(vk) = modifier_bit_to_vk(bit) {
            if injected_down_vks.remove(&vk) {
                actions::send_single_key_event(vk, true);
            }
        }
    }
    for usage in release_all.released_keys {
        if let Some(btn) = hid_usage_to_g10s_button(usage) {
            if routed_to_trigger.remove(&btn) {
                let outs = state.trigger_engine.handle_up(btn);
                dispatch_trigger_outputs(&state.worker_tx, outs);
            }
        }
        if let Some(vk) = hid_usage_to_vk(usage) {
            if injected_down_vks.remove(&vk) {
                actions::send_single_key_event(vk, true);
            }
        }
    }
    for vk in std::mem::take(&mut injected_down_vks) {
        actions::send_single_key_event(vk, true);
    }

    unsafe {
        (api.free)(winusb_h);
    }
}

fn format_winusb_raw_label(usage: u8, vk: Option<u16>) -> String {
    match vk {
        Some(v) => format!("HID 0x{:02X} / VK 0x{:02X}", usage, v),
        None => format!("HID 0x{:02X}", usage),
    }
}

fn process_mi02_report(
    state: &AppState,
    report_bytes: &[u8],
    tracker: &mut KeyboardStateTracker,
    typematic: &mut TypematicState,
    routed_to_trigger: &mut BTreeSet<ButtonId>,
    injected_down_vks: &mut BTreeSet<u16>,
) {
    let Some(parsed) = parse_hid_keyboard_report(report_bytes) else {
        return;
    };
    let transition = tracker.update(&parsed);
    let paused = state.is_paused();
    let recording = state.is_recording();
    let learn = state.is_learn_mode();
    let now = Instant::now();

    for bit in transition.released_modifiers {
        if let Some(vk) = modifier_bit_to_vk(bit) {
            if injected_down_vks.remove(&vk) {
                actions::send_single_key_event(vk, true);
            }
        }
    }
    for bit in transition.pressed_modifiers {
        if let Some(vk) = modifier_bit_to_vk(bit) {
            if !learn || paused || recording {
                injected_down_vks.insert(vk);
                actions::send_single_key_event(vk, false);
            }
        }
    }

    for usage in transition.released_keys {
        typematic.on_key_up(usage);
        if let Some(btn) = hid_usage_to_g10s_button(usage) {
            if routed_to_trigger.remove(&btn) {
                let outs = state.trigger_engine.handle_up(btn);
                dispatch_trigger_outputs(&state.worker_tx, outs);
            }
        }
        if let Some(vk) = hid_usage_to_vk(usage) {
            if injected_down_vks.remove(&vk) {
                actions::send_single_key_event(vk, true);
            }
        }
    }

    for usage in transition.pressed_keys {
        let vk_opt = hid_usage_to_vk(usage);
        let btn_opt = hid_usage_to_g10s_button(usage);
        let raw_label = format_winusb_raw_label(usage, vk_opt);

        if learn && !paused && !recording {
            typematic.clear();
            let _ = state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                button: btn_opt,
                channel: "WinUSB (MI_02)",
                raw_code: raw_label,
                is_target: true,
                applied_action: "Button Detected",
            });
            continue;
        }

        if paused || recording {
            if let Some(vk) = vk_opt {
                injected_down_vks.insert(vk);
                actions::send_single_key_event(vk, false);
                typematic.on_key_down(usage, vk, now);
            }
            let _ = state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                button: btn_opt,
                channel: "WinUSB (MI_02)",
                raw_code: raw_label,
                is_target: true,
                applied_action: if paused {
                    "Paused (Passthrough)"
                } else {
                    "Recording Shortcut (Passthrough)"
                },
            });
            continue;
        }

        if let Some(btn) = btn_opt {
            let triggers = state.get_button_triggers(btn);
            if triggers.has_any() {
                routed_to_trigger.insert(btn);
                let replay = vk_opt
                    .map(NativeReplay::Key)
                    .unwrap_or(NativeReplay::ConsumerRaw);
                let input = TriggerInput {
                    channel: "WinUSB (MI_02)",
                    raw_code: RawCodeLabel::Owned(raw_label),
                    native_replay: replay,
                };
                let outs = state.trigger_engine.handle_down(
                    btn,
                    input,
                    &triggers,
                    state.timing_config(),
                );
                dispatch_trigger_outputs(&state.worker_tx, outs);
                continue;
            }
        }

        if let Some(vk) = vk_opt {
            injected_down_vks.insert(vk);
            actions::send_single_key_event(vk, false);
            typematic.on_key_down(usage, vk, now);
        }
        let _ = state.worker_tx.send(WorkerMsg::LogOnlyOwned {
            button: btn_opt,
            channel: "WinUSB (MI_02)",
            raw_code: if btn_opt.is_some() {
                raw_label
            } else {
                format!("{} (Unmapped Key)", raw_label)
            },
            is_target: true,
            applied_action: "Passthrough",
        });
    }
}

fn push_unique_ci(out: &mut Vec<String>, items: Vec<String>) {
    for s in items {
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    }
}

/// Windows `SP_DRVINFO_DETAIL_DATA_W`의 `HardwareID` 및 `CompatIDsOffset`/`CompatIDsLength`
/// (모두 `HardwareID` 버퍼 시작 기준 WCHAR 단위 오프셋/길이) 영역에서 중복 없이 모든 ID를 추출한다.
pub fn parse_driver_detail_ids(
    buf_u16: &[u16],
    compat_offset_chars: u32,
    compat_len_chars: u32,
) -> Vec<String> {
    let mut out = Vec::new();
    if compat_offset_chars == 0 && compat_len_chars == 0 {
        push_unique_ci(&mut out, parse_reg_multi_sz(buf_u16));
        return out;
    }

    let compat_start = (compat_offset_chars as usize).min(buf_u16.len());
    push_unique_ci(&mut out, parse_reg_multi_sz(&buf_u16[..compat_start]));

    if compat_start < buf_u16.len() {
        let compat_end = compat_start
            .saturating_add(compat_len_chars as usize)
            .min(buf_u16.len());
        if compat_end > compat_start {
            push_unique_ci(&mut out, parse_reg_multi_sz(&buf_u16[compat_start..compat_end]));
        }
    }
    out
}

fn read_driver_detail(
    h: HDEVINFO,
    did: Option<&SpDevInfoData>,
    drv: &SpDrvInfoDataW,
) -> Option<(String, String, Vec<String>)> {
    unsafe {
        let mut req_bytes: u32 = 0;
        let did_ptr = did.map_or(ptr::null(), |d| d as *const SpDevInfoData);
        let _ = SetupDiGetDriverInfoDetailW(h, did_ptr, drv, ptr::null_mut(), 0, &mut req_bytes);
        let min_sz = std::mem::size_of::<SpDrvInfoDetailDataW>() as u32;
        if req_bytes < min_sz || req_bytes > 65_536 {
            return None;
        }
        let mut buf = vec![0u8; req_bytes as usize + 8];
        let det = buf.as_mut_ptr() as *mut SpDrvInfoDetailDataW;
        (*det).cb_size = min_sz;
        if SetupDiGetDriverInfoDetailW(h, did_ptr, drv, det, buf.len() as u32, &mut req_bytes) == 0 {
            return None;
        }
        let compat_off = (*det).compat_ids_offset;
        let compat_len = (*det).compat_ids_length;
        let sec = from_wide_slice(&(*det).section_name);
        let inf = from_wide_slice(&(*det).inf_file_name);
        let hw_off = std::mem::offset_of!(SpDrvInfoDetailDataW, hardware_id);
        let used = (req_bytes as usize).min(buf.len());
        let hw_ids = if used > hw_off {
            let wide_buf: Vec<u16> = buf[hw_off..used]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            parse_driver_detail_ids(&wide_buf, compat_off, compat_len)
        } else {
            Vec::new()
        };
        Some((inf, sec, hw_ids))
    }
}

/// Windows 11 한국어/영문 로케일과 무관하게 Microsoft 기본 내장 `winusb.inf`의 `WINUSB` 노드를 판별한다.
pub fn is_inbox_winusb_driver(inf_path: &str, section: &str, hw_ids: &[String]) -> bool {
    let inf_lower = inf_path.trim().to_ascii_lowercase();
    let is_winusb_inf = inf_lower.ends_with("\\winusb.inf") || inf_lower == "winusb.inf";
    if !is_winusb_inf {
        return false;
    }
    let sec_upper = section.trim().to_ascii_uppercase();
    if sec_upper != "WINUSB" && sec_upper != "WINUSB.NT" {
        return false;
    }
    hw_ids
        .iter()
        .any(|id| id.trim().eq_ignore_ascii_case("USB\\MS_COMP_WINUSB"))
}

/// 로케일과 무관하게 Microsoft 기본 내장 `input.inf`의 범용 USB HID 드라이버(`HidUsb`) 노드를 판별한다.
pub fn is_inbox_hidusb_driver(inf_path: &str, section: &str, hw_ids: &[String]) -> bool {
    let inf_lower = inf_path.trim().to_ascii_lowercase();
    let is_input_inf = inf_lower.ends_with("\\input.inf") || inf_lower == "input.inf";
    if !is_input_inf {
        return false;
    }
    let sec_upper = section.trim().to_ascii_uppercase();
    if sec_upper != "HID_INST" && sec_upper != "HID_INST.NT" {
        return false;
    }
    hw_ids.iter().any(|id| {
        let u = id.trim().to_ascii_uppercase();
        u == "GENERIC_HID_DEVICE" || u == "USB\\CLASS_03" || u == "USB\\CLASS_03&SUBCLASS_01"
    })
}

fn restart_devnode(h: HDEVINFO, did: &SpDevInfoData) -> Result<(), String> {
    unsafe {
        let mut pcp = SpPropChangeParams {
            class_install_header: SpClassInstallHeader {
                cb_size: std::mem::size_of::<SpClassInstallHeader>() as u32,
                install_function: DIF_PROPERTYCHANGE,
            },
            state_change: DICS_PROPCHANGE,
            scope: DICS_FLAG_CONFIGSPECIFIC,
            hw_profile: 0,
        };
        if SetupDiSetClassInstallParamsW(
            h,
            did,
            &pcp.class_install_header,
            std::mem::size_of::<SpPropChangeParams>() as u32,
        ) != 0
            && SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, h, did) != 0
        {
            return Ok(());
        }

        // DICS_PROPCHANGE 실패 시 해당 노드에 한해 DISABLE -> ENABLE 재시작 폴백
        pcp.state_change = DICS_DISABLE;
        let _ = SetupDiSetClassInstallParamsW(
            h,
            did,
            &pcp.class_install_header,
            std::mem::size_of::<SpPropChangeParams>() as u32,
        );
        let _ = SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, h, did);

        pcp.state_change = DICS_ENABLE;
        if SetupDiSetClassInstallParamsW(
            h,
            did,
            &pcp.class_install_header,
            std::mem::size_of::<SpPropChangeParams>() as u32,
        ) == 0
            || SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, h, did) == 0
        {
            return Err(format!("Failed to restart device node (error {})", GetLastError()));
        }
        Ok(())
    }
}

fn set_device_interface_guid_reg(h: HDEVINFO, did: &SpDevInfoData) -> Result<(), String> {
    unsafe {
        let hkey = SetupDiOpenDevRegKey(h, did, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_SET_VALUE);
        if hkey.is_null() || hkey == INVALID_HANDLE_VALUE {
            return Err(format!(
                "Failed to open device registry key (error {})",
                GetLastError()
            ));
        }
        let _guard = RegKeyGuard(hkey);
        let val_name = to_wide("DeviceInterfaceGUIDs");
        let multi = encode_reg_multi_sz(&[MI02_INTERFACE_GUID_STR]);
        let rc = RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_MULTI_SZ,
            multi.as_ptr() as *const u8,
            (multi.len() * 2) as u32,
        );
        if rc != 0 {
            return Err(format!("Failed to write DeviceInterfaceGUIDs (error {})", rc));
        }
        Ok(())
    }
}

fn clear_device_interface_guid_reg(h: HDEVINFO, did: &SpDevInfoData) -> Result<(), String> {
    unsafe {
        let hkey = SetupDiOpenDevRegKey(h, did, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_SET_VALUE);
        if hkey.is_null() || hkey == INVALID_HANDLE_VALUE {
            let err = GetLastError();
            if err == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            return Err(format!("Failed to open device registry key (error {})", err));
        }
        let _guard = RegKeyGuard(hkey);
        for name in ["DeviceInterfaceGUIDs", "DeviceInterfaceGUID"] {
            let name_w = to_wide(name);
            let rc = RegDeleteValueW(hkey, name_w.as_ptr());
            if rc != 0 && rc != ERROR_FILE_NOT_FOUND as i32 {
                return Err(format!("Failed to remove {} (error {})", name, rc));
            }
        }
        Ok(())
    }
}

unsafe fn select_matching_class_driver<F>(
    h: HDEVINFO,
    did: &mut SpDevInfoData,
    inf_str: &str,
    matcher: &F,
) -> Result<SpDrvInfoDataW, String>
where
    F: Fn(&str, &str, &[String]) -> bool,
{
    let mut idx = 0u32;
    let mut found: Option<SpDrvInfoDataW> = None;
    loop {
        let mut drv = SpDrvInfoDataW::default();
        if SetupDiEnumDriverInfoW(h, did, SPDIT_CLASSDRIVER, idx, &mut drv) == 0 {
            break;
        }
        idx += 1;
        if let Some((det_inf, det_sec, det_hw)) = read_driver_detail(h, Some(did), &drv) {
            if matcher(&det_inf, &det_sec, &det_hw) {
                found = Some(drv);
                break;
            }
        }
    }

    let Some(mut selected) = found else {
        return Err(format!(
            "No matching Microsoft inbox driver node found in {}",
            inf_str
        ));
    };

    if SetupDiSetSelectedDriverW(h, did, &mut selected) == 0 {
        return Err(format!(
            "SetupDiSetSelectedDriverW failed (error {})",
            GetLastError()
        ));
    }
    Ok(selected)
}

unsafe fn set_single_inf_install_params(
    h: HDEVINFO,
    did: Option<&SpDevInfoData>,
    inf_w: &[u16],
) -> Result<(), String> {
    let did_ptr = did.map_or(ptr::null(), |d| d as *const SpDevInfoData);
    let mut params = SpDevInstallParamsW::default();
    if SetupDiGetDeviceInstallParamsW(h, did_ptr, &mut params) == 0 {
        return Err(format!(
            "SetupDiGetDeviceInstallParamsW failed (error {})",
            GetLastError()
        ));
    }
    params.flags |= DI_ENUMSINGLEINF;
    params.flags_ex |= DI_FLAGSEX_ALLOWEXCLUDEDDRVS;
    let copy_len = inf_w.len().min(params.driver_path.len());
    params.driver_path[..copy_len].copy_from_slice(&inf_w[..copy_len]);
    if SetupDiSetDeviceInstallParamsW(h, did_ptr, &params) == 0 {
        return Err(format!(
            "SetupDiSetDeviceInstallParamsW failed (error {})",
            GetLastError()
        ));
    }
    Ok(())
}

fn open_dev_with_single_inf_global<F>(
    instance_id: &str,
    inf_str: &str,
    inf_w: &[u16],
    matcher: &F,
) -> Result<(DevInfoListGuard, SpDevInfoData, SpDrvInfoDataW), String>
where
    F: Fn(&str, &str, &[String]) -> bool,
{
    let h = unsafe { SetupDiCreateDeviceInfoList(ptr::null(), ptr::null_mut()) };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(format!(
            "SetupDiCreateDeviceInfoList failed (error {})",
            unsafe { GetLastError() }
        ));
    }
    let guard = DevInfoListGuard(h);

    unsafe {
        set_single_inf_install_params(h, None, inf_w)?;
        if SetupDiBuildDriverInfoList(h, ptr::null_mut(), SPDIT_CLASSDRIVER) == 0 {
            return Err(format!(
                "Failed to build driver list for {} (error {})",
                inf_str,
                GetLastError()
            ));
        }

        let iid_w = to_wide(instance_id);
        let mut did = SpDevInfoData::default();
        if SetupDiOpenDeviceInfoW(
            h,
            iid_w.as_ptr(),
            ptr::null_mut(),
            DIOD_INHERIT_CLASSDRVS,
            &mut did,
        ) == 0
        {
            return Err(format!(
                "SetupDiOpenDeviceInfoW({}) failed (error {})",
                instance_id,
                GetLastError()
            ));
        }

        let selected = select_matching_class_driver(h, &mut did, inf_str, matcher)?;
        Ok((guard, did, selected))
    }
}

fn open_dev_with_single_inf_scoped<F>(
    instance_id: &str,
    inf_str: &str,
    inf_w: &[u16],
    matcher: &F,
) -> Result<(DevInfoListGuard, SpDevInfoData, SpDrvInfoDataW), String>
where
    F: Fn(&str, &str, &[String]) -> bool,
{
    let h = unsafe { SetupDiCreateDeviceInfoList(ptr::null(), ptr::null_mut()) };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(format!(
            "SetupDiCreateDeviceInfoList failed (error {})",
            unsafe { GetLastError() }
        ));
    }
    let guard = DevInfoListGuard(h);

    unsafe {
        let iid_w = to_wide(instance_id);
        let mut did = SpDevInfoData::default();
        if SetupDiOpenDeviceInfoW(h, iid_w.as_ptr(), ptr::null_mut(), 0, &mut did) == 0 {
            return Err(format!(
                "SetupDiOpenDeviceInfoW({}) failed (error {})",
                instance_id,
                GetLastError()
            ));
        }
        set_single_inf_install_params(h, Some(&did), inf_w)?;
        if SetupDiBuildDriverInfoList(h, &mut did, SPDIT_CLASSDRIVER) == 0 {
            return Err(format!(
                "Failed to build per-device driver list for {} (error {})",
                inf_str,
                GetLastError()
            ));
        }

        let selected = select_matching_class_driver(h, &mut did, inf_str, matcher)?;
        Ok((guard, did, selected))
    }
}

fn open_dev_with_single_inf_driver<F>(
    instance_id: &str,
    inf_path: &std::path::Path,
    matcher: F,
) -> Result<(DevInfoListGuard, SpDevInfoData, SpDrvInfoDataW), String>
where
    F: Fn(&str, &str, &[String]) -> bool,
{
    let inf_str = inf_path.to_string_lossy();
    let inf_w = to_wide(&inf_str);
    match open_dev_with_single_inf_global(instance_id, &inf_str, &inf_w, &matcher) {
        Ok(ok) => Ok(ok),
        Err(global_err) => open_dev_with_single_inf_scoped(instance_id, &inf_str, &inf_w, &matcher)
            .map_err(|scoped_err| format!("{} / fallback: {}", global_err, scoped_err)),
    }
}

fn find_compat_hid_driver(
    instance_id: &str,
) -> Result<Option<(DevInfoListGuard, SpDevInfoData, SpDrvInfoDataW)>, String> {
    let h = unsafe { SetupDiCreateDeviceInfoList(ptr::null(), ptr::null_mut()) };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(format!(
            "SetupDiCreateDeviceInfoList failed (error {})",
            unsafe { GetLastError() }
        ));
    }
    let guard = DevInfoListGuard(h);

    unsafe {
        let iid_w = to_wide(instance_id);
        let mut did = SpDevInfoData::default();
        if SetupDiOpenDeviceInfoW(h, iid_w.as_ptr(), ptr::null_mut(), 0, &mut did) == 0 {
            return Err(format!(
                "SetupDiOpenDeviceInfoW({}) failed (error {})",
                instance_id,
                GetLastError()
            ));
        }
        if SetupDiBuildDriverInfoList(h, &mut did, SPDIT_COMPATDRIVER) == 0 {
            return Ok(None);
        }
        let mut idx = 0u32;
        loop {
            let mut drv = SpDrvInfoDataW::default();
            if SetupDiEnumDriverInfoW(h, &did, SPDIT_COMPATDRIVER, idx, &mut drv) == 0 {
                break;
            }
            idx += 1;
            if let Some((det_inf, det_sec, det_hw)) = read_driver_detail(h, Some(&did), &drv) {
                if is_inbox_hidusb_driver(&det_inf, &det_sec, &det_hw) {
                    if SetupDiSetSelectedDriverW(h, &mut did, &mut drv) == 0 {
                        let _ = SetupDiDestroyDriverInfoList(h, &did, SPDIT_COMPATDRIVER);
                        return Err(format!(
                            "SetupDiSetSelectedDriverW failed (error {})",
                            GetLastError()
                        ));
                    }
                    return Ok(Some((guard, did, drv)));
                }
            }
        }
        let _ = SetupDiDestroyDriverInfoList(h, &did, SPDIT_COMPATDRIVER);
        Ok(None)
    }
}

/// Microsoft 기본 내장 `winusb.inf`를 대상 `MI_02` 인터페이스에만 단독 바인딩한다.
pub fn install_mi02_winusb(targets: &[VidPid]) -> Result<String, String> {
    if !win32::is_process_elevated() {
        return Err("Administrator privileges (UAC elevation) are required. Run as administrator.".to_string());
    }
    let di_install = load_di_install_device()?;
    let winusb_inf = win32::windows_inf_path("winusb.inf");
    if !winusb_inf.is_file() {
        return Err(format!(
            "Built-in Windows winusb.inf not found: {}",
            winusb_inf.display()
        ));
    }

    let nodes = find_target_mi02_usb_nodes(targets);
    if nodes.is_empty() {
        return Err("No connected target USB MI_02 keyboard interface found.".to_string());
    }

    let mut updated = Vec::new();
    let mut reboot_needed = false;
    for node in nodes {
        if !is_target_mi02_instance_id(&node.instance_id, targets) {
            continue;
        }
        let (guard, mut did, mut drv) = open_dev_with_single_inf_driver(
            &node.instance_id,
            &winusb_inf,
            is_inbox_winusb_driver,
        )?;
        let mut need_reboot: BOOL = 0;
        let ok = unsafe {
            di_install(
                ptr::null_mut(),
                guard.0,
                &mut did,
                &mut drv,
                0,
                &mut need_reboot,
            )
        };
        if ok == 0 {
            return Err(format!(
                "DiInstallDevice(WinUSB) failed [{}] (error {})",
                node.instance_id,
                unsafe { GetLastError() }
            ));
        }
        if need_reboot != 0 {
            reboot_needed = true;
        }
        set_device_interface_guid_reg(guard.0, &did)?;
        restart_devnode(guard.0, &did)?;
        updated.push(node.instance_id);
    }

    if updated.is_empty() {
        return Err("Failed to process target USB MI_02 interface.".to_string());
    }
    Ok(if reboot_needed {
        format!(
            "MI_02 WinUSB exclusive isolation complete ({}, reboot required for some changes): {}",
            updated.len(),
            updated.join(", ")
        )
    } else {
        format!(
            "MI_02 WinUSB exclusive isolation complete (no reboot required, {}): {}",
            updated.len(),
            updated.join(", ")
        )
    })
}

/// 대상 `MI_02` 인터페이스를 Microsoft 기본 내장 `input.inf` (`HidUsb`)로 원복한다.
pub fn restore_mi02_hid(targets: &[VidPid]) -> Result<String, String> {
    if !win32::is_process_elevated() {
        return Err("Administrator privileges (UAC elevation) are required. Run as administrator.".to_string());
    }
    let di_install = load_di_install_device()?;
    let input_inf = win32::windows_inf_path("input.inf");
    if !input_inf.is_file() {
        return Err(format!(
            "Built-in Windows input.inf not found: {}",
            input_inf.display()
        ));
    }

    let nodes = find_target_mi02_usb_nodes(targets);
    if nodes.is_empty() {
        return Err("No connected target USB MI_02 interface found.".to_string());
    }

    let mut restored = Vec::new();
    let mut reboot_needed = false;
    for node in nodes {
        if !is_target_mi02_instance_id(&node.instance_id, targets) {
            continue;
        }
        let (guard, mut did, mut drv) = match find_compat_hid_driver(&node.instance_id)? {
            Some(v) => v,
            None => open_dev_with_single_inf_driver(
                &node.instance_id,
                &input_inf,
                is_inbox_hidusb_driver,
            )?,
        };
        let _ = clear_device_interface_guid_reg(guard.0, &did);

        let mut need_reboot: BOOL = 0;
        let ok = unsafe {
            di_install(
                ptr::null_mut(),
                guard.0,
                &mut did,
                &mut drv,
                0,
                &mut need_reboot,
            )
        };
        if ok == 0 {
            return Err(format!(
                "DiInstallDevice(HidUsb restore) failed [{}] (error {})",
                node.instance_id,
                unsafe { GetLastError() }
            ));
        }
        if need_reboot != 0 {
            reboot_needed = true;
        }
        clear_device_interface_guid_reg(guard.0, &did)?;
        restart_devnode(guard.0, &did)?;
        restored.push(node.instance_id);
    }

    if restored.is_empty() {
        return Err("Failed to restore target USB MI_02 interface.".to_string());
    }
    Ok(if reboot_needed {
        format!(
            "MI_02 default HID restore complete ({}, reboot required): {}",
            restored.len(),
            restored.join(", ")
        )
    } else {
        format!(
            "MI_02 default HID restore complete (no reboot required, {}): {}",
            restored.len(),
            restored.join(", ")
        )
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevatedCliOutcome {
    Succeeded(String),
    Cancelled,
    Failed(String),
}

static RESULT_FILE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 현재 실행 파일의 `--install-mi02-winusb` 또는 `--restore-mi02-hid`를 UAC `runas` 승격 실행한다.
pub fn run_elevated_mi02_cli(install_winusb: bool) -> ElevatedCliOutcome {
    let Some(exe) = win32::current_exe_path() else {
        return ElevatedCliOutcome::Failed("Could not resolve executable path.".to_string());
    };
    let seq = RESULT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let result_file = std::env::temp_dir().join(format!(
        "g10s-mi02-op-{}-{}.txt",
        std::process::id(),
        seq
    ));
    let _ = std::fs::remove_file(&result_file);

    let flag = if install_winusb {
        "--install-mi02-winusb"
    } else {
        "--restore-mi02-hid"
    };
    let params = format!("{} --mi02-result-file \"{}\"", flag, result_file.display());

    let verb_w = to_wide("runas");
    let exe_w = to_wide(&exe.to_string_lossy());
    let params_w = to_wide(&params);

    let mut sei = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: ptr::null_mut(),
        lp_verb: verb_w.as_ptr(),
        lp_file: exe_w.as_ptr(),
        lp_parameters: params_w.as_ptr(),
        lp_directory: ptr::null(),
        n_show: SW_HIDE,
        ..Default::default()
    };

    let launched = unsafe { ShellExecuteExW(&mut sei) };
    if launched == 0 {
        let err = unsafe { GetLastError() };
        let _ = std::fs::remove_file(&result_file);
        if err == ERROR_CANCELLED {
            return ElevatedCliOutcome::Cancelled;
        }
        return ElevatedCliOutcome::Failed(format!(
            "Failed to run elevated process (error code {})",
            err
        ));
    }

    let mut exit_code: u32 = 1;
    if !sei.h_process.is_null() {
        let _proc_guard = HandleGuard(sei.h_process);
        let wait = unsafe { WaitForSingleObject(sei.h_process, 30_000) };
        if wait != WAIT_OBJECT_0 {
            let _ = std::fs::remove_file(&result_file);
            return ElevatedCliOutcome::Failed(
                "Elevated driver switch operation timed out (30s)".to_string(),
            );
        }
        unsafe {
            GetExitCodeProcess(sei.h_process, &mut exit_code);
        }
    }

    let msg_text = std::fs::read_to_string(&result_file)
        .unwrap_or_default()
        .trim()
        .to_string();
    let _ = std::fs::remove_file(&result_file);

    if exit_code == 0 {
        ElevatedCliOutcome::Succeeded(if msg_text.is_empty() {
            if install_winusb {
                "MI_02 WinUSB exclusive isolation applied.".to_string()
            } else {
                "MI_02 restored to default HID driver.".to_string()
            }
        } else {
            msg_text
        })
    } else {
        ElevatedCliOutcome::Failed(if msg_text.is_empty() {
            format!("Driver switch CLI failed with exit code {}.", exit_code)
        } else {
            msg_text
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn winusb_and_setupapi_x64_struct_layouts_match_sdk() {
        assert_eq!(size_of::<Overlapped>(), 32);
        assert_eq!(size_of::<UsbInterfaceDescriptor>(), 9);
        assert_eq!(size_of::<WinUsbPipeInformation>(), 12);
        assert_eq!(size_of::<FileTime>(), 8);
        assert_eq!(size_of::<SpDevInfoData>(), 32);
        assert_eq!(size_of::<SpDeviceInterfaceData>(), 32);
        assert_eq!(size_of::<SpDeviceInterfaceDetailDataW>(), 8);
        assert_eq!(offset_of!(SpDeviceInterfaceDetailDataW, device_path), 4);
        assert_eq!(size_of::<SpDevInstallParamsW>(), 584);
        assert_eq!(offset_of!(SpDevInstallParamsW, driver_path), 60);
        assert_eq!(size_of::<SpDrvInfoDataW>(), 1568);
        assert_eq!(size_of::<SpDrvInfoDetailDataW>(), 1584);
        assert_eq!(offset_of!(SpDrvInfoDetailDataW, hardware_id), 1576);
        assert_eq!(size_of::<SpClassInstallHeader>(), 8);
        assert_eq!(size_of::<SpPropChangeParams>(), 20);
    }

    #[test]
    fn parses_8_byte_boot_and_9_plus_hid_keyboard_reports() {
        // 표준 8바이트 Boot Keyboard 리포트 (Up Arrow = 0x52)
        let r8 = [0x00u8, 0x00, 0x52, 0x00, 0x00, 0x00, 0x00, 0x00];
        let p8 = parse_hid_keyboard_report(&r8).unwrap();
        assert_eq!(p8.modifiers, 0);
        assert_eq!(p8.keys, vec![0x52]);
        assert!(!p8.is_rollover);

        // 다중 키 + 모디파이어 (LCtrl + LShift + A + Menu)
        let r_multi = [0x03u8, 0x00, 0x04, 0x65, 0x00, 0x00, 0x00, 0x00];
        let p_multi = parse_hid_keyboard_report(&r_multi).unwrap();
        assert_eq!(p_multi.modifiers, 0x03);
        assert_eq!(p_multi.keys, vec![0x04, 0x65]);

        // 9바이트 Report ID 포함 리포트 ([report_id=1, mods=0x01, reserved=0x00, 0x51, ...])
        let r9_id = [0x01u8, 0x01, 0x00, 0x51, 0x4B, 0x00, 0x00, 0x00, 0x00];
        let p9_id = parse_hid_keyboard_report(&r9_id).unwrap();
        assert_eq!(p9_id.modifiers, 0x01);
        assert_eq!(p9_id.keys, vec![0x51, 0x4B]);

        // 9바이트 Report ID 미포함 확장 NKRO 배열 ([mods=0x04, reserved=0x00, 0x4F, ...])
        let r9_raw = [0x04u8, 0x00, 0x4F, 0x4E, 0x00, 0x00, 0x00, 0x00, 0x00];
        let p9_raw = parse_hid_keyboard_report(&r9_raw).unwrap();
        assert_eq!(p9_raw.modifiers, 0x04);
        assert_eq!(p9_raw.keys, vec![0x4F, 0x4E]);

        // Rollover(0x01) 에러 프레임 감지
        let r_roll = [0x00u8, 0x00, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01];
        let p_roll = parse_hid_keyboard_report(&r_roll).unwrap();
        assert!(p_roll.is_rollover);
        assert!(p_roll.keys.is_empty());

        // 너무 짧은 프레임 거부
        assert!(parse_hid_keyboard_report(&[0x00, 0x00]).is_none());
    }

    #[test]
    fn keyboard_tracker_handles_edges_rollover_and_release_all() {
        let mut tracker = KeyboardStateTracker::default();

        let d1 = parse_hid_keyboard_report(&[0x01, 0x00, 0x52, 0x00, 0x00, 0x00, 0x00, 0x00]).unwrap();
        let tr1 = tracker.update(&d1);
        assert_eq!(tr1.pressed_modifiers, vec![0]);
        assert!(tr1.released_modifiers.is_empty());
        assert_eq!(tr1.pressed_keys, vec![0x52]);
        assert!(tr1.released_keys.is_empty());

        // Rollover 프레임은 기존 눌림 상태를 지우거나 가짜 press/release를 만들지 않음
        let roll = parse_hid_keyboard_report(&[0x00, 0x00, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01]).unwrap();
        let tr_roll = tracker.update(&roll);
        assert_eq!(tr_roll, KeyboardTransition::default());

        // Up 유지 + PgUp 추가 눌림
        let d2 = parse_hid_keyboard_report(&[0x01, 0x00, 0x52, 0x4B, 0x00, 0x00, 0x00, 0x00]).unwrap();
        let tr2 = tracker.update(&d2);
        assert!(tr2.pressed_modifiers.is_empty());
        assert_eq!(tr2.pressed_keys, vec![0x4B]);
        assert!(tr2.released_keys.is_empty());

        // Up 해제, PgUp 유지
        let d3 = parse_hid_keyboard_report(&[0x00, 0x00, 0x4B, 0x00, 0x00, 0x00, 0x00, 0x00]).unwrap();
        let tr3 = tracker.update(&d3);
        assert_eq!(tr3.released_modifiers, vec![0]);
        assert!(tr3.pressed_keys.is_empty());
        assert_eq!(tr3.released_keys, vec![0x52]);

        // 연결 해제 시 일괄 해제
        let tr_rel = tracker.release_all();
        assert_eq!(tr_rel.released_keys, vec![0x4B]);
        assert_eq!(tracker.release_all(), KeyboardTransition::default());
    }

    #[test]
    fn hid_usage_to_vk_and_g10s_buttons_cover_full_table() {
        // G10S MI_02 전체 8종 버튼
        assert_eq!(hid_usage_to_g10s_button(0x52), Some(ButtonId::KeyUp));
        assert_eq!(hid_usage_to_g10s_button(0x51), Some(ButtonId::KeyDown));
        assert_eq!(hid_usage_to_g10s_button(0x50), Some(ButtonId::KeyLeft));
        assert_eq!(hid_usage_to_g10s_button(0x4F), Some(ButtonId::KeyRight));
        assert_eq!(hid_usage_to_g10s_button(0x4B), Some(ButtonId::KeyPgUp));
        assert_eq!(hid_usage_to_g10s_button(0x4E), Some(ButtonId::KeyPgDn));
        assert_eq!(hid_usage_to_g10s_button(0x2A), Some(ButtonId::KeyDel));
        assert_eq!(hid_usage_to_g10s_button(0x4C), Some(ButtonId::KeyDel));
        assert_eq!(hid_usage_to_g10s_button(0x65), Some(ButtonId::KeyMenu));
        assert_eq!(hid_usage_to_g10s_button(0x04), None);

        // 표준 키 0x04..0xE7 주요 범위 검증
        assert_eq!(hid_usage_to_vk(0x04), Some(0x41)); // A
        assert_eq!(hid_usage_to_vk(0x1D), Some(0x5A)); // Z
        assert_eq!(hid_usage_to_vk(0x1E), Some(0x31)); // 1
        assert_eq!(hid_usage_to_vk(0x27), Some(0x30)); // 0
        assert_eq!(hid_usage_to_vk(0x28), Some(0x0D)); // Enter
        assert_eq!(hid_usage_to_vk(0x29), Some(0x1B)); // Esc
        assert_eq!(hid_usage_to_vk(0x2A), Some(0x08)); // Backspace
        assert_eq!(hid_usage_to_vk(0x2C), Some(0x20)); // Space
        assert_eq!(hid_usage_to_vk(0x3A), Some(0x70)); // F1
        assert_eq!(hid_usage_to_vk(0x45), Some(0x7B)); // F12
        assert_eq!(hid_usage_to_vk(0x4B), Some(0x21)); // PgUp
        assert_eq!(hid_usage_to_vk(0x4C), Some(0x2E)); // Delete
        assert_eq!(hid_usage_to_vk(0x4E), Some(0x22)); // PgDn
        assert_eq!(hid_usage_to_vk(0x4F), Some(0x27)); // Right
        assert_eq!(hid_usage_to_vk(0x50), Some(0x25)); // Left
        assert_eq!(hid_usage_to_vk(0x51), Some(0x28)); // Down
        assert_eq!(hid_usage_to_vk(0x52), Some(0x26)); // Up
        assert_eq!(hid_usage_to_vk(0x65), Some(0x5D)); // Apps
        assert_eq!(hid_usage_to_vk(0x68), Some(0x7C)); // F13
        assert_eq!(hid_usage_to_vk(0x73), Some(0x87)); // F24
        assert_eq!(hid_usage_to_vk(0x90), Some(0x15)); // Hangul
        assert_eq!(hid_usage_to_vk(0xE0), Some(0xA2)); // LCtrl
        assert_eq!(hid_usage_to_vk(0xE7), Some(0x5C)); // RWin
    }

    #[test]
    fn typematic_state_repeats_only_while_held_and_returns_infinite_when_idle() {
        let mut t = TypematicState::default();
        let t0 = Instant::now();
        assert_eq!(t.wait_timeout_ms(t0), INFINITE);
        assert_eq!(t.poll_due(t0), None);

        t.on_key_down(0x52, 0x26, t0);
        let w = t.wait_timeout_ms(t0);
        assert!((440..=450).contains(&w));
        assert_eq!(t.poll_due(t0 + Duration::from_millis(449)), None);
        assert_eq!(t.poll_due(t0 + Duration::from_millis(450)), Some(0x26));
        assert_eq!(t.poll_due(t0 + Duration::from_millis(482)), None);
        assert_eq!(t.poll_due(t0 + Duration::from_millis(483)), Some(0x26));

        t.on_key_up(0x52);
        assert_eq!(t.wait_timeout_ms(t0 + Duration::from_millis(500)), INFINITE);
        assert_eq!(t.poll_due(t0 + Duration::from_millis(600)), None);
    }

    #[test]
    fn strict_mi02_instance_and_path_filter_excludes_mi00_mi03_and_other_keyboards() {
        let targets = vec![VidPid::DEFAULT_G10S];

        // 허용: 정확한 USB\VID_1915&PID_1025&MI_02 노드만
        assert!(is_target_mi02_instance_id(
            r"USB\VID_1915&PID_1025&MI_02\7&6E85E88&0&0002",
            &targets
        ));
        assert!(is_target_mi02_instance_id(
            r"usb\vid_1915&pid_1025&rev_0100&mi_02\7&abc&0&0002",
            &targets
        ));

        // 엄격 거부: MI_00(오디오), MI_03(마우스/컨슈머), 복합 부모, HID 자식, MI_020, 타사 키보드
        for rejected in [
            r"USB\VID_1915&PID_1025\6&3AF0F9CE&0&10",
            r"USB\VID_1915&PID_1025&MI_00\7&6E85E88&0&0000",
            r"USB\VID_1915&PID_1025&MI_03\7&6E85E88&0&0003",
            r"USB\VID_1915&PID_1025&MI_020\7&6E85E88&0&0002",
            r"HID\VID_1915&PID_1025&MI_02\8&3303694A&0&0000",
            r"USB\VID_046D&PID_C52B&MI_02\7&1234",
        ] {
            assert!(
                !is_target_mi02_instance_id(rejected, &targets),
                "should reject instance: {}",
                rejected
            );
        }

        // WinUSB 장치 인터페이스 경로 검증
        assert_eq!(
            is_target_mi02_interface_path(
                r"\\?\usb#vid_1915&pid_1025&mi_02#7&6e85e88&0&0002#{8b4c6d2e-4a31-4f7a-9e12-473130530002}",
                &targets
            ),
            Some(VidPid::DEFAULT_G10S)
        );
        assert_eq!(
            is_target_mi02_interface_path(
                r"\\?\usb#vid_1915&pid_1025&mi_03#7&6e85e88&0&0003#{8b4c6d2e-4a31-4f7a-9e12-473130530002}",
                &targets
            ),
            None
        );
        assert_eq!(
            is_target_mi02_interface_path(
                r"\\?\hid#vid_1915&pid_1025&mi_02#8&3303694a&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
                &targets
            ),
            None
        );
    }

    #[test]
    fn guid_and_reg_multi_sz_and_inbox_driver_matchers_work_locale_independently() {
        assert_eq!(
            parse_guid_str(MI02_INTERFACE_GUID_STR),
            Some(MI02_INTERFACE_GUID)
        );
        assert_eq!(
            parse_guid_str("8b4c6d2e-4a31-4f7a-9e12-473130530002"),
            Some(MI02_INTERFACE_GUID)
        );
        assert_eq!(parse_guid_str("invalid"), None);

        let encoded = encode_reg_multi_sz(&[MI02_INTERFACE_GUID_STR]);
        assert!(encoded.ends_with(&[0, 0]));
        assert_eq!(
            parse_reg_multi_sz(&encoded),
            vec![MI02_INTERFACE_GUID_STR.to_string()]
        );

        assert!(is_inbox_winusb_driver(
            r"C:\WINDOWS\INF\winusb.inf",
            "WINUSB",
            &["usb\\ms_comp_winusb".to_string()]
        ));
        assert!(!is_inbox_winusb_driver(
            r"C:\WINDOWS\INF\winusb.inf",
            "ADB",
            &["usb\\class_ff&subclass_42&prot_01".to_string()]
        ));
        assert!(!is_inbox_winusb_driver(
            r"C:\WINDOWS\INF\winusb.inf",
            "WINUSB_LowerFilter",
            &["WinUsb Device".to_string()]
        ));

        assert!(is_inbox_hidusb_driver(
            r"C:\WINDOWS\INF\input.inf",
            "HID_Inst",
            &[
                "generic_hid_device".to_string(),
                "usb\\class_03&subclass_01".to_string()
            ]
        ));
        assert!(!is_inbox_hidusb_driver(
            r"C:\WINDOWS\INF\input.inf",
            "HID_Raw_Inst",
            &["hid_device".to_string()]
        ));
    }

    #[test]
    fn parse_driver_detail_ids_reads_empty_hardware_id_with_compat_ids_and_guards_bounds() {
        // 1. Windows 11 input.inf 152행 실제 패턴: Primary HardwareID="" (0), CompatIDs에 GENERIC_HID_DEVICE 등 수록
        let mut buf: Vec<u16> = vec![0]; // HardwareID = "" -> compat_offset = 1 WCHAR
        let compat_start = buf.len() as u32;
        buf.extend(encode_reg_multi_sz(&[
            "GENERIC_HID_DEVICE",
            r"USB\Class_03&SubClass_01",
            r"USB\Class_03",
        ]));
        let compat_len = (buf.len() as u32) - compat_start;

        let ids = parse_driver_detail_ids(&buf, compat_start, compat_len);
        assert_eq!(
            ids,
            vec![
                "GENERIC_HID_DEVICE".to_string(),
                r"USB\Class_03&SubClass_01".to_string(),
                r"USB\Class_03".to_string(),
            ]
        );
        assert!(is_inbox_hidusb_driver(
            r"C:\WINDOWS\INF\input.inf",
            "HID_Inst",
            &ids
        ));

        // 2. winusb.inf 패턴 (HardwareID만 있고 compat_offset=0, compat_len=0)
        let winusb_buf = encode_reg_multi_sz(&[r"USB\MS_COMP_WINUSB"]);
        let winusb_ids = parse_driver_detail_ids(&winusb_buf, 0, 0);
        assert_eq!(winusb_ids, vec![r"USB\MS_COMP_WINUSB".to_string()]);
        assert!(is_inbox_winusb_driver(
            r"C:\WINDOWS\INF\winusb.inf",
            "WINUSB",
            &winusb_ids
        ));

        // 3. HardwareID + CompatIDs 혼합 + 대소문자 무관 중복 제거 + 비정상 범위 방어
        let mut combined = encode_reg_multi_sz(&[r"USB\VID_1915&PID_1025&MI_02"]);
        let c_start = combined.len() as u32;
        combined.extend(encode_reg_multi_sz(&[
            r"usb\vid_1915&pid_1025&mi_02",
            r"USB\Class_03",
        ]));
        let combined_ids = parse_driver_detail_ids(&combined, c_start, 9999);
        assert_eq!(
            combined_ids,
            vec![
                r"USB\VID_1915&PID_1025&MI_02".to_string(),
                r"USB\Class_03".to_string(),
            ]
        );
        assert_eq!(
            parse_driver_detail_ids(&combined, 9999, 50),
            vec![r"USB\VID_1915&PID_1025&MI_02".to_string()]
        );
    }

    #[test]
    fn readonly_windows11_mi02_driver_lookup_succeeds_for_winusb_and_input_inf() {
        // 읽기 전용 조회만 수행 (DiInstallDevice / 레지스트리 쓰기 / restart_devnode 절대 호출 안 함)
        assert!(load_winusb_api().is_some());
        let nodes = find_target_mi02_usb_nodes(&[VidPid::DEFAULT_G10S]);
        let winusb_inf = win32::windows_inf_path("winusb.inf");
        let input_inf = win32::windows_inf_path("input.inf");

        for n in &nodes {
            assert!(is_target_mi02_instance_id(
                &n.instance_id,
                &[VidPid::DEFAULT_G10S]
            ));
            let res_winusb = open_dev_with_single_inf_driver(
                &n.instance_id,
                &winusb_inf,
                is_inbox_winusb_driver,
            );
            assert!(
                res_winusb.is_ok(),
                "winusb.inf lookup failed on {}: {:?}",
                n.instance_id,
                res_winusb.err()
            );
            drop(res_winusb);

            let res_compat = find_compat_hid_driver(&n.instance_id);
            assert!(
                matches!(res_compat, Ok(Some(_))),
                "find_compat_hid_driver failed on {}: {:?}",
                n.instance_id,
                res_compat.err()
            );
            drop(res_compat);

            let res_input = open_dev_with_single_inf_driver(
                &n.instance_id,
                &input_inf,
                is_inbox_hidusb_driver,
            );
            assert!(
                res_input.is_ok(),
                "input.inf lookup failed on {}: {:?}",
                n.instance_id,
                res_input.err()
            );
            drop(res_input);
        }
        let _paths = find_mi02_winusb_device_paths(&[VidPid::DEFAULT_G10S]);
    }
}
