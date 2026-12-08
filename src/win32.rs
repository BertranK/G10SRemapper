//! Win32 FFI 선언 및 안전한 래퍼 (x86_64 MSVC).

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Mutex, OnceLock};

pub type HWND = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HICON = *mut c_void;
pub type HMENU = *mut c_void;
pub type HHOOK = *mut c_void;
pub type HANDLE = *mut c_void;
pub type HDC = *mut c_void;
pub type HBITMAP = *mut c_void;
pub type HGDIOBJ = *mut c_void;
pub type HKEY = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type ATOM = u16;
pub type BOOL = i32;

pub const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;
pub const HWND_MESSAGE: HWND = (-3isize) as HWND;

pub const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
pub const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
pub const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
pub const FILE_TYPE_UNKNOWN: u32 = 0;

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const FILE_SHARE_READ: u32 = 1;
pub const FILE_SHARE_WRITE: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

pub const WAIT_OBJECT_0: u32 = 0x0000_0000;
pub const WAIT_TIMEOUT: u32 = 0x0000_0102;
pub const WAIT_FAILED: u32 = 0xFFFF_FFFF;
pub const INFINITE: u32 = 0xFFFF_FFFF;

pub const ERROR_ALREADY_EXISTS: u32 = 183;
pub const ERROR_CANCELLED: u32 = 1223;
pub const ERROR_IO_PENDING: u32 = 997;

// Raw Input 상수
pub const RIM_TYPEMOUSE: u32 = 0;
pub const RIM_TYPEKEYBOARD: u32 = 1;
pub const RIM_TYPEHID: u32 = 2;

pub const RIDEV_INPUTSINK: u32 = 0x0000_0100;
pub const RIDEV_DEVNOTIFY: u32 = 0x0000_2000;

pub const RID_INPUT: u32 = 0x1000_0003;
pub const RIDI_PREPARSEDDATA: u32 = 0x2000_0005;
pub const RIDI_DEVICENAME: u32 = 0x2000_0007;
pub const RIDI_DEVICEINFO: u32 = 0x2000_000b;

pub const RI_KEY_BREAK: u16 = 0x0001;
pub const RI_KEY_E0: u16 = 0x0002;
pub const RI_KEY_E1: u16 = 0x0004;

pub const RI_MOUSE_LEFT_BUTTON_DOWN: u16 = 0x0001;
pub const RI_MOUSE_LEFT_BUTTON_UP: u16 = 0x0002;
pub const RI_MOUSE_RIGHT_BUTTON_DOWN: u16 = 0x0004;
pub const RI_MOUSE_RIGHT_BUTTON_UP: u16 = 0x0008;

pub const GIDC_ARRIVAL: usize = 1;
pub const GIDC_REMOVAL: usize = 2;

// 윈도우 메시지 & 훅 상수
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_NULL: u32 = 0x0000;
pub const WM_INPUT: u32 = 0x00FF;
pub const WM_INPUT_DEVICE_CHANGE: u32 = 0x00FE;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_SETICON: u32 = 0x0080;
pub const ICON_SMALL: WPARAM = 0;
pub const ICON_BIG: WPARAM = 1;
pub const SM_CXICON: i32 = 11;
pub const SM_CXSMICON: i32 = 49;
pub const WM_APP: u32 = 0x8000;
pub const WM_USER: u32 = 0x0400;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 3;

pub const MAPVK_VK_TO_VSC: u32 = 0;
pub const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
pub const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;

pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const PM_NOREMOVE: u32 = 0x0000;

pub const WH_KEYBOARD_LL: i32 = 13;
pub const WH_MOUSE_LL: i32 = 14;
pub const HC_ACTION: i32 = 0;

// SendInput 상수
pub const INPUT_MOUSE: u32 = 0;
pub const INPUT_KEYBOARD: u32 = 1;

pub const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
pub const KEYEVENTF_KEYUP: u32 = 0x0002;

pub const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
pub const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
pub const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
pub const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
pub const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
pub const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
pub const MOUSEEVENTF_XDOWN: u32 = 0x0080;
pub const MOUSEEVENTF_XUP: u32 = 0x0100;
pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;

pub const XBUTTON1: u32 = 0x0001;
pub const XBUTTON2: u32 = 0x0002;

// 트레이 & 메뉴 상수
pub const NIM_ADD: u32 = 0x0000_0000;
pub const NIM_MODIFY: u32 = 0x0000_0001;
pub const NIM_DELETE: u32 = 0x0000_0002;
pub const NIM_SETVERSION: u32 = 0x0000_0004;
pub const NOTIFYICON_VERSION_4: u32 = 4;

pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;

pub const MF_STRING: u32 = 0x0000_0000;
pub const MF_SEPARATOR: u32 = 0x0000_0800;
pub const MF_CHECKED: u32 = 0x0000_0008;
pub const MF_UNCHECKED: u32 = 0x0000_0000;
pub const MF_POPUP: u32 = 0x0000_0010;

pub const TPM_RIGHTBUTTON: u32 = 0x0002;
pub const TPM_RETURNCMD: u32 = 0x0100;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;

pub const SEE_MASK_NOCLOSEPROCESS: u32 = 0x0000_0040;
pub const SEE_MASK_NOASYNC: u32 = 0x0000_0100;

pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const MONITOR_DEFAULTTONEAREST: u32 = 0x0000_0002;

// 레지스트리 상수
pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
pub const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
pub const KEY_READ: u32 = 0x0002_0019;
pub const KEY_SET_VALUE: u32 = 0x0002;
pub const KEY_QUERY_VALUE: u32 = 0x0001;
pub const REG_SZ: u32 = 1;
pub const REG_MULTI_SZ: u32 = 7;

pub const TOKEN_QUERY: u32 = 0x0008;
pub const TOKEN_ELEVATION_CLASS: u32 = 20;

// HidP 상수
pub const HIDP_INPUT: i32 = 0;
pub const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;
pub const HIDP_STATUS_BUFFER_TOO_SMALL: i32 = 0xC011_0007u32 as i32;

// BCrypt
pub const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

pub type WNDPROC = Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;
pub type HOOKPROC = Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>;
pub type WNDENUMPROC = Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct MonitorInfo {
    pub cb_size: u32,
    pub rc_monitor: Rect,
    pub rc_work: Rect,
    pub dw_flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowFitResult {
    pub outer_width: i32,
    pub outer_height: i32,
    pub client_width: i32,
    pub client_height: i32,
    pub scale_ratio: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Msg {
    pub hwnd: HWND,
    pub message: u32,
    pub w_param: WPARAM,
    pub l_param: LPARAM,
    pub time: u32,
    pub pt: Point,
    pub l_private: u32,
}

impl Default for Msg {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct WndClassExW {
    pub cb_size: u32,
    pub style: u32,
    pub lpfn_wnd_proc: WNDPROC,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: HINSTANCE,
    pub h_icon: HICON,
    pub h_cursor: HCURSOR,
    pub hbr_background: HBRUSH,
    pub lpsz_menu_name: *const u16,
    pub lpsz_class_name: *const u16,
    pub h_icon_sm: HICON,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RawInputDeviceList {
    pub h_device: HANDLE,
    pub dw_type: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RawInputDevice {
    pub us_usage_page: u16,
    pub us_usage: u16,
    pub dw_flags: u32,
    pub hwnd_target: HWND,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RawInputHeader {
    pub dw_type: u32,
    pub dw_size: u32,
    pub h_device: HANDLE,
    pub w_param: WPARAM,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RawMouse {
    pub us_flags: u16,
    pub _pad: u16, // C union ULONG/struct 4바이트 정렬용 필수 패딩
    pub us_button_flags: u16,
    pub us_button_data: u16,
    pub ul_raw_buttons: u32,
    pub l_last_x: i32,
    pub l_last_y: i32,
    pub ul_extra_information: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RawKeyboard {
    pub make_code: u16,
    pub flags: u16,
    pub reserved: u16,
    pub v_key: u16,
    pub message: u32,
    pub extra_information: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RidDeviceInfoMouse {
    pub dw_id: u32,
    pub dw_number_of_buttons: u32,
    pub dw_sample_rate: u32,
    pub f_has_horizontal_wheel: BOOL,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RidDeviceInfoKeyboard {
    pub dw_type: u32,
    pub dw_sub_type: u32,
    pub dw_keyboard_mode: u32,
    pub dw_number_of_function_keys: u32,
    pub dw_number_of_indicators: u32,
    pub dw_number_of_keys_total: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RidDeviceInfoHid {
    pub dw_vendor_id: u32,
    pub dw_product_id: u32,
    pub dw_version_number: u32,
    pub us_usage_page: u16,
    pub us_usage: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union RidDeviceInfoUnion {
    pub mouse: RidDeviceInfoMouse,
    pub keyboard: RidDeviceInfoKeyboard,
    pub hid: RidDeviceInfoHid,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RidDeviceInfo {
    pub cb_size: u32,
    pub dw_type: u32,
    pub data: RidDeviceInfoUnion,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KbdLlHookStruct {
    pub vk_code: u32,
    pub scan_code: u32,
    pub flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MsLlHookStruct {
    pub pt: Point,
    pub mouse_data: u32,
    pub flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MouseInput {
    pub dx: i32,
    pub dy: i32,
    pub mouse_data: u32,
    pub dw_flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KeybdInput {
    pub w_vk: u16,
    pub w_scan: u16,
    pub dw_flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HardwareInput {
    pub u_msg: u32,
    pub w_param_l: u16,
    pub w_param_h: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union InputUnion {
    pub mi: MouseInput,
    pub ki: KeybdInput,
    pub hi: HardwareInput,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    pub type_: u32,
    pub union: InputUnion,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct TokenElevation {
    pub token_is_elevated: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ShellExecuteInfoW {
    pub cb_size: u32,
    pub f_mask: u32,
    pub hwnd: HWND,
    pub lp_verb: *const u16,
    pub lp_file: *const u16,
    pub lp_parameters: *const u16,
    pub lp_directory: *const u16,
    pub n_show: i32,
    pub h_inst_app: HINSTANCE,
    pub lp_id_list: *mut c_void,
    pub lp_class: *const u16,
    pub hkey_class: HKEY,
    pub dw_hot_key: u32,
    pub h_icon_or_monitor: HANDLE,
    pub h_process: HANDLE,
}

impl Default for ShellExecuteInfoW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NotifyIconDataW {
    pub cb_size: u32,
    pub h_wnd: HWND,
    pub u_id: u32,
    pub u_flags: u32,
    pub u_callback_message: u32,
    pub h_icon: HICON,
    pub sz_tip: [u16; 128],
    pub dw_state: u32,
    pub dw_state_mask: u32,
    pub sz_info: [u16; 256],
    pub u_timeout_or_version: u32,
    pub sz_info_title: [u16; 64],
    pub dw_info_flags: u32,
    pub guid_item: Guid,
    pub h_balloon_icon: HICON,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct UsageAndPage {
    pub usage: u16,
    pub usage_page: u16,
}

#[repr(C)]
pub struct BitmapInfoHeader {
    pub bi_size: u32,
    pub bi_width: i32,
    pub bi_height: i32,
    pub bi_planes: u16,
    pub bi_bit_count: u16,
    pub bi_compression: u32,
    pub bi_size_image: u32,
    pub bi_x_pels_per_meter: i32,
    pub bi_y_pels_per_meter: i32,
    pub bi_clr_used: u32,
    pub bi_clr_important: u32,
}

#[repr(C)]
pub struct IconInfo {
    pub f_icon: BOOL,
    pub x_hotspot: u32,
    pub y_hotspot: u32,
    pub hbm_mask: HBITMAP,
    pub hbm_color: HBITMAP,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    pub fn GetModuleFileNameW(hModule: HMODULE, lpFilename: *mut u16, nSize: u32) -> u32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn GetLastError() -> u32;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn CreateMutexW(
        lpMutexAttributes: *const c_void,
        bInitialOwner: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    pub fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *const c_void;
    pub fn AttachConsole(dwProcessId: u32) -> BOOL;
    pub fn GetStdHandle(nStdHandle: u32) -> HANDLE;
    pub fn SetStdHandle(nStdHandle: u32, hHandle: HANDLE) -> BOOL;
    pub fn GetFileType(hFile: HANDLE) -> u32;
    pub fn CreateFileW(
        lpFileName: *const u16,
        dwDesiredAccess: u32,
        dwShareMode: u32,
        lpSecurityAttributes: *const c_void,
        dwCreationDisposition: u32,
        dwFlagsAndAttributes: u32,
        hTemplateFile: HANDLE,
    ) -> HANDLE;
    pub fn MoveFileExW(
        lpExistingFileName: *const u16,
        lpNewFileName: *const u16,
        dwFlags: u32,
    ) -> BOOL;
    pub fn CreateEventW(
        lpEventAttributes: *const c_void,
        bManualReset: BOOL,
        bInitialState: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn SetEvent(hEvent: HANDLE) -> BOOL;
    pub fn ResetEvent(hEvent: HANDLE) -> BOOL;
    pub fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: u32) -> u32;
    pub fn WaitForMultipleObjects(
        nCount: u32,
        lpHandles: *const HANDLE,
        bWaitAll: BOOL,
        dwMilliseconds: u32,
    ) -> u32;
    pub fn CancelIoEx(hFile: HANDLE, lpOverlapped: *mut c_void) -> BOOL;
    pub fn GetWindowsDirectoryW(lpBuffer: *mut u16, uSize: u32) -> u32;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetExitCodeProcess(hProcess: HANDLE, lpExitCode: *mut u32) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(lpwcx: *const WndClassExW) -> ATOM;
    pub fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    pub fn DestroyWindow(hWnd: HWND) -> BOOL;
    pub fn DefWindowProcW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn GetMessageW(
        lpMsg: *mut Msg,
        hWnd: HWND,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
    ) -> BOOL;
    pub fn PeekMessageW(
        lpMsg: *mut Msg,
        hWnd: HWND,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
        wRemoveMsg: u32,
    ) -> BOOL;
    pub fn TranslateMessage(lpMsg: *const Msg) -> BOOL;
    pub fn DispatchMessageW(lpMsg: *const Msg) -> LRESULT;
    pub fn PostMessageW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn SendMessageW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn GetSystemMetrics(nIndex: i32) -> i32;
    pub fn PostThreadMessageW(idThread: u32, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn PostQuitMessage(nExitCode: i32);
    pub fn RegisterWindowMessageW(lpString: *const u16) -> u32;
    pub fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    pub fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> HWND;
    pub fn EnumWindows(lpEnumFunc: WNDENUMPROC, lParam: LPARAM) -> BOOL;
    pub fn GetWindowTextW(hWnd: HWND, lpString: *mut u16, nMaxCount: i32) -> i32;
    pub fn GetClassNameW(hWnd: HWND, lpClassName: *mut u16, nMaxCount: i32) -> i32;
    pub fn IsWindowVisible(hWnd: HWND) -> BOOL;
    pub fn IsZoomed(hWnd: HWND) -> BOOL;
    pub fn IsIconic(hWnd: HWND) -> BOOL;
    pub fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    pub fn GetWindowRect(hWnd: HWND, lpRect: *mut Rect) -> BOOL;
    pub fn GetClientRect(hWnd: HWND, lpRect: *mut Rect) -> BOOL;
    pub fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: u32,
    ) -> BOOL;
    pub fn MonitorFromWindow(hwnd: HWND, dwFlags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(hMonitor: HMONITOR, lpmi: *mut MonitorInfo) -> BOOL;
    pub fn MapVirtualKeyW(uCode: u32, uMapType: u32) -> u32;
    pub fn GetCursorPos(lpPoint: *mut Point) -> BOOL;

    pub fn CreatePopupMenu() -> HMENU;
    pub fn DestroyMenu(hMenu: HMENU) -> BOOL;
    pub fn AppendMenuW(hMenu: HMENU, uFlags: u32, uIDNewItem: usize, lpNewItem: *const u16)
        -> BOOL;
    pub fn TrackPopupMenu(
        hMenu: HMENU,
        uFlags: u32,
        x: i32,
        y: i32,
        nReserved: i32,
        hWnd: HWND,
        prcRect: *const c_void,
    ) -> BOOL;

    pub fn RegisterRawInputDevices(
        pRawInputDevices: *const RawInputDevice,
        uiNumDevices: u32,
        cbSize: u32,
    ) -> BOOL;
    pub fn GetRawInputData(
        hRawInput: HANDLE,
        uiCommand: u32,
        pData: *mut c_void,
        pcbSize: *mut u32,
        cbSizeHeader: u32,
    ) -> u32;
    pub fn GetRawInputDeviceList(
        pRawInputDeviceList: *mut RawInputDeviceList,
        puiNumDevices: *mut u32,
        cbSize: u32,
    ) -> u32;
    pub fn GetRawInputDeviceInfoW(
        hDevice: HANDLE,
        uiCommand: u32,
        pData: *mut c_void,
        pcbSize: *mut u32,
    ) -> u32;

    pub fn SetWindowsHookExW(
        idHook: i32,
        lpfn: HOOKPROC,
        hmod: HINSTANCE,
        dwThreadId: u32,
    ) -> HHOOK;
    pub fn UnhookWindowsHookEx(hhk: HHOOK) -> BOOL;
    pub fn CallNextHookEx(hhk: HHOOK, nCode: i32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;

    pub fn SendInput(cInputs: u32, pInputs: *const Input, cbSize: i32) -> u32;
    pub fn CreateIconIndirect(piconinfo: *const IconInfo) -> HICON;
    pub fn DestroyIcon(hIcon: HICON) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *const NotifyIconDataW) -> BOOL;
    pub fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> HINSTANCE;
    pub fn ShellExecuteExW(pExecInfo: *mut ShellExecuteInfoW) -> BOOL;
    pub fn ExtractIconExW(
        lpszFile: *const u16,
        nIconIndex: i32,
        phiconLarge: *mut HICON,
        phiconSmall: *mut HICON,
        nIcons: u32,
    ) -> u32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(
        hKey: HKEY,
        lpSubKey: *const u16,
        ulOptions: u32,
        samDesired: u32,
        phkResult: *mut HKEY,
    ) -> i32;
    pub fn RegCreateKeyExW(
        hKey: HKEY,
        lpSubKey: *const u16,
        Reserved: u32,
        lpClass: *const u16,
        dwOptions: u32,
        samDesired: u32,
        lpSecurityAttributes: *const c_void,
        phkResult: *mut HKEY,
        lpdwDisposition: *mut u32,
    ) -> i32;
    pub fn RegQueryValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        lpReserved: *const u32,
        lpType: *mut u32,
        lpData: *mut u8,
        lpcbData: *mut u32,
    ) -> i32;
    pub fn RegSetValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        Reserved: u32,
        dwType: u32,
        lpData: *const u8,
        cbData: u32,
    ) -> i32;
    pub fn RegDeleteValueW(hKey: HKEY, lpValueName: *const u16) -> i32;
    pub fn RegCloseKey(hKey: HKEY) -> i32;
    pub fn OpenProcessToken(
        ProcessHandle: HANDLE,
        DesiredAccess: u32,
        TokenHandle: *mut HANDLE,
    ) -> BOOL;
    pub fn GetTokenInformation(
        TokenHandle: HANDLE,
        TokenInformationClass: u32,
        TokenInformation: *mut c_void,
        TokenInformationLength: u32,
        ReturnLength: *mut u32,
    ) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
    pub fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BitmapInfoHeader,
        usage: u32,
        ppvBits: *mut *mut c_void,
        hSection: HANDLE,
        offset: u32,
    ) -> HBITMAP;
    pub fn CreateBitmap(
        nWidth: i32,
        nHeight: i32,
        nPlanes: u32,
        nBitCount: u32,
        lpBits: *const c_void,
    ) -> HBITMAP;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
}

#[link(name = "bcrypt")]
extern "system" {
    pub fn BCryptGenRandom(
        hAlgorithm: HANDLE,
        pbBuffer: *mut u8,
        cbBuffer: u32,
        dwFlags: u32,
    ) -> i32;
}

pub type HidPGetUsagesExFn = unsafe extern "system" fn(
    report_type: i32,
    link_collection: u16,
    button_list: *mut UsageAndPage,
    usage_length: *mut u32,
    preparsed_data: *const u8,
    report: *const u8,
    report_length: u32,
) -> i32;

pub fn load_hidp_get_usages_ex() -> Option<HidPGetUsagesExFn> {
    unsafe {
        let dll = to_wide("hid.dll");
        let module = LoadLibraryW(dll.as_ptr());
        if module.is_null() {
            return None;
        }
        let proc = GetProcAddress(module, b"HidP_GetUsagesEx\0".as_ptr());
        if proc.is_null() {
            return None;
        }
        Some(std::mem::transmute::<*const c_void, HidPGetUsagesExFn>(proc))
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn from_wide_slice(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

/// Release GUI(`windows_subsystem = "windows"`) 실행 파일이 `--list-devices` / `--self-test`
/// 등의 CLI 모드로 실행될 때 파이프 리다이렉션은 유지하고 대화형 콘솔만 부착한다.
pub fn attach_parent_console_if_needed() {
    unsafe {
        let out_h = GetStdHandle(STD_OUTPUT_HANDLE);
        let out_type = if out_h.is_null() || out_h == INVALID_HANDLE_VALUE {
            FILE_TYPE_UNKNOWN
        } else {
            GetFileType(out_h)
        };
        if out_type == FILE_TYPE_UNKNOWN && AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            let cur = GetStdHandle(STD_OUTPUT_HANDLE);
            if cur.is_null() || cur == INVALID_HANDLE_VALUE || GetFileType(cur) == FILE_TYPE_UNKNOWN
            {
                let name = to_wide("CONOUT$");
                let h = CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    ptr::null(),
                    OPEN_EXISTING,
                    0,
                    ptr::null_mut(),
                );
                if !h.is_null() && h != INVALID_HANDLE_VALUE {
                    SetStdHandle(STD_OUTPUT_HANDLE, h);
                    SetStdHandle(STD_ERROR_HANDLE, h);
                }
            }
        }
    }
}

pub fn random_hex_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        // 폴백 (이론상 BCryptGenRandom이 실패하지 않으나 안전망 제공)
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id() as u128;
        let mut x = now ^ (pid << 64) ^ 0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c834;
        for b in &mut buf {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = (x & 0xFF) as u8;
        }
    }
    let mut out = String::with_capacity(byte_len * 2);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(out, "{:02x}", b);
    }
    out
}

pub fn get_raw_input_device_list() -> Vec<RawInputDeviceList> {
    unsafe {
        let mut count: u32 = 0;
        let cb = std::mem::size_of::<RawInputDeviceList>() as u32;
        if GetRawInputDeviceList(ptr::null_mut(), &mut count, cb) == u32::MAX || count == 0 {
            return Vec::new();
        }
        let mut list = vec![
            RawInputDeviceList {
                h_device: ptr::null_mut(),
                dw_type: 0
            };
            count as usize + 4
        ];
        let mut actual = list.len() as u32;
        let n = GetRawInputDeviceList(list.as_mut_ptr(), &mut actual, cb);
        if n == u32::MAX {
            return Vec::new();
        }
        list.truncate(n as usize);
        list
    }
}

pub fn get_raw_input_device_name(h_device: HANDLE) -> Option<String> {
    unsafe {
        let mut chars: u32 = 0;
        if GetRawInputDeviceInfoW(h_device, RIDI_DEVICENAME, ptr::null_mut(), &mut chars) == u32::MAX
            || chars == 0
        {
            return None;
        }
        let mut buf = vec![0u16; chars as usize + 1];
        let mut size = buf.len() as u32;
        let res = GetRawInputDeviceInfoW(
            h_device,
            RIDI_DEVICENAME,
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
        );
        if res == u32::MAX {
            return None;
        }
        Some(from_wide_slice(&buf))
    }
}

pub fn get_raw_input_device_info(h_device: HANDLE) -> Option<RidDeviceInfo> {
    unsafe {
        let mut info: RidDeviceInfo = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<RidDeviceInfo>() as u32;
        let mut size = info.cb_size;
        let res = GetRawInputDeviceInfoW(
            h_device,
            RIDI_DEVICEINFO,
            (&mut info as *mut RidDeviceInfo) as *mut c_void,
            &mut size,
        );
        if res == u32::MAX {
            None
        } else {
            Some(info)
        }
    }
}

pub fn get_raw_input_preparsed_data(h_device: HANDLE) -> Option<Vec<u8>> {
    unsafe {
        let mut bytes: u32 = 0;
        if GetRawInputDeviceInfoW(h_device, RIDI_PREPARSEDDATA, ptr::null_mut(), &mut bytes)
            == u32::MAX
            || bytes == 0
        {
            return None;
        }
        let mut buf = vec![0u8; bytes as usize];
        let mut size = bytes;
        let res = GetRawInputDeviceInfoW(
            h_device,
            RIDI_PREPARSEDDATA,
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
        );
        if res == u32::MAX {
            None
        } else {
            Some(buf)
        }
    }
}

pub fn windows_inf_path(file_name: &str) -> PathBuf {
    unsafe {
        let mut buf = vec![0u16; 512];
        let n = GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32);
        let base = if n > 0 && (n as usize) < buf.len() {
            PathBuf::from(from_wide_slice(&buf[..n as usize]))
        } else {
            PathBuf::from(r"C:\Windows")
        };
        base.join("INF").join(file_name)
    }
}

pub fn is_process_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return false;
        }
        let mut elev = TokenElevation::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION_CLASS,
            (&mut elev as *mut TokenElevation) as *mut c_void,
            std::mem::size_of::<TokenElevation>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.token_is_elevated != 0
    }
}

pub fn appdata_config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("G10SRemapper").join("config.json")
}

pub fn current_exe_path() -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let n = GetModuleFileNameW(ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32);
        if n == 0 || n as usize >= buf.len() {
            None
        } else {
            Some(PathBuf::from(from_wide_slice(&buf[..n as usize])))
        }
    }
}

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "G10SRemapper";

pub fn get_autostart_enabled() -> bool {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let val_name = to_wide(RUN_VALUE_NAME);
        let mut hkey: HKEY = ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey) != 0 {
            return false;
        }
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            ptr::null(),
            &mut ty,
            ptr::null_mut(),
            &mut size,
        );
        RegCloseKey(hkey);
        res == 0 && size > 0
    }
}

pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let val_name = to_wide(RUN_VALUE_NAME);
        let mut hkey: HKEY = ptr::null_mut();
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        );
        if rc != 0 {
            return Err(format!("Failed to open registry key (error {})", rc));
        }

        let res = if enable {
            let exe = current_exe_path().ok_or_else(|| {
                RegCloseKey(hkey);
                "Could not determine executable path".to_string()
            })?;
            let cmd = format!("\"{}\" --minimized", exe.to_string_lossy());
            let wide = to_wide(&cmd);
            let bytes = (wide.len() * 2) as u32;
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                bytes,
            )
        } else {
            let rc_del = RegDeleteValueW(hkey, val_name.as_ptr());
            // ERROR_FILE_NOT_FOUND(2)이면 이미 해제된 상태이므로 성공 처리
            if rc_del == 2 {
                0
            } else {
                rc_del
            }
        };
        RegCloseKey(hkey);
        if res == 0 {
            Ok(())
        } else {
            Err(format!("Failed to update autostart registry entry (error {})", res))
        }
    }
}

fn query_reg_default_str(root: HKEY, subkey: &str) -> Option<String> {
    unsafe {
        let sk = to_wide(subkey);
        let mut hkey: HKEY = ptr::null_mut();
        if RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        if RegQueryValueExW(hkey, ptr::null(), ptr::null(), &mut ty, ptr::null_mut(), &mut size) != 0
            || size == 0
        {
            RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 2];
        let mut buf_bytes = (buf.len() * 2) as u32;
        let rc = RegQueryValueExW(
            hkey,
            ptr::null(),
            ptr::null(),
            &mut ty,
            buf.as_mut_ptr() as *mut u8,
            &mut buf_bytes,
        );
        RegCloseKey(hkey);
        if rc == 0 {
            let s = from_wide_slice(&buf);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        }
    }
}

fn find_chromium_app_browser() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for exe_name in ["msedge.exe", "chrome.exe", "brave.exe"] {
        let subkey = format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}",
            exe_name
        );
        if let Some(p) = query_reg_default_str(HKEY_LOCAL_MACHINE, &subkey) {
            candidates.push(PathBuf::from(p));
        }
        if let Some(p) = query_reg_default_str(HKEY_CURRENT_USER, &subkey) {
            candidates.push(PathBuf::from(p));
        }
    }
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        let base = PathBuf::from(pf86);
        candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
        candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let base = PathBuf::from(pf);
        candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
        candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
    }
    if let Some(local) = std::env::var_os("LocalAppData") {
        let base = PathBuf::from(local);
        candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
        candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
    }

    candidates.into_iter().find(|p| p.is_file())
}

pub fn map_vk_to_scan(vk: u16) -> u16 {
    unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 }
}

pub fn atomic_replace_file(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    let src_w = to_wide(&src.to_string_lossy());
    let dst_w = to_wide(&dst.to_string_lossy());
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(format!(
            "Atomic config file replace failed (error {})",
            unsafe { GetLastError() }
        ))
    } else {
        Ok(())
    }
}

pub fn notify_existing_instance_open_settings() {
    let cls_w = to_wide("G10SRemapper_TrayWindow");
    unsafe {
        let hwnd = FindWindowW(cls_w.as_ptr(), ptr::null());
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_OPEN_SETTINGS, 0, 0);
        }
    }
}

struct EnumSearchState {
    best_hwnd: HWND,
    best_priority: u8,
}

fn is_app_window_match(class_name: &str, title: &str) -> u8 {
    if class_name != "Chrome_WidgetWin_1" || !title.starts_with("G10S Remapper") {
        return 0;
    }
    if title.contains(" - Google Chrome")
        || title.contains(" - Brave")
        || title.contains(" - Microsoft Edge")
        || title.contains(" - Microsoft\u{200b} Edge")
    {
        1
    } else {
        2
    }
}

unsafe extern "system" fn enum_app_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut cls_buf = [0u16; 128];
    let cls_len = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
    if cls_len <= 0 {
        return 1;
    }
    let class_name = from_wide_slice(&cls_buf[..cls_len as usize]);

    let mut title_buf = [0u16; 256];
    let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if title_len <= 0 {
        return 1;
    }
    let title = from_wide_slice(&title_buf[..title_len as usize]);

    let prio = is_app_window_match(&class_name, &title);
    if prio > 0 {
        let state = &mut *(lparam as *mut EnumSearchState);
        if prio > state.best_priority {
            state.best_hwnd = hwnd;
            state.best_priority = prio;
        }
    }
    1
}

pub fn find_app_window() -> Option<HWND> {
    let mut state = EnumSearchState {
        best_hwnd: ptr::null_mut(),
        best_priority: 0,
    };
    unsafe {
        EnumWindows(
            Some(enum_app_windows_proc),
            (&mut state as *mut EnumSearchState) as LPARAM,
        );
    }
    if state.best_hwnd.is_null() {
        None
    } else {
        Some(state.best_hwnd)
    }
}

pub fn app_profile_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("G10SRemapper").join("app-profile"));
    }
    candidates.push(std::env::temp_dir().join("G10SRemapper-app-profile"));

    for dir in candidates {
        if std::fs::create_dir_all(&dir).is_ok() {
            // Chromium/Edge 첫 실행 마법사 팝업 억제용 센티넬 파일
            let first_run = dir.join("First Run");
            if !first_run.exists() {
                let _ = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&first_run);
            }
            return Some(dir);
        }
    }
    None
}

pub fn compute_fitted_window_rect(
    cur_x: i32,
    cur_y: i32,
    target_w: i32,
    target_h: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32, i32, i32) {
    let work_w = (work_right - work_left).max(1);
    let work_h = (work_bottom - work_top).max(1);
    let min_w = 640.min(work_w);
    let min_h = 420.min(work_h);
    let w = target_w.clamp(min_w, work_w);
    let h = target_h.clamp(min_h, work_h);
    let max_x = (work_right - w).max(work_left);
    let max_y = (work_bottom - h).max(work_top);
    let x = cur_x.clamp(work_left, max_x);
    let y = cur_y.clamp(work_top, max_y);
    (x, y, w, h)
}

fn compute_target_outer_size(
    cur_outer_w: i32,
    cur_outer_h: i32,
    cur_client_w: i32,
    cur_client_h: i32,
    content_w: f64,
    content_h: f64,
    inner_w: f64,
    inner_h: f64,
) -> (i32, i32, f64) {
    let nc_w = (cur_outer_w - cur_client_w).max(0);
    let nc_h = (cur_outer_h - cur_client_h).max(0);
    let raw_ratio = (cur_client_w.max(1) as f64) / inner_w;
    let ratio = if raw_ratio.is_finite() && (0.5..=4.0).contains(&raw_ratio) {
        raw_ratio
    } else {
        1.0
    };
    let viewport_w_win32 = (inner_w * ratio).round() as i32;
    let viewport_h_win32 = (inner_h * ratio).round() as i32;
    // Chromium --app 창은 WM_NCCALCSIZE로 타이틀바를 클라이언트 영역 내부에 그리므로
    // (cur_outer_h - viewport_h_win32)로 타이틀바+비클라이언트 크롬 높이를 함께 보존한다.
    let chrome_w = (cur_outer_w - viewport_w_win32).clamp(nc_w, nc_w + (64.0 * ratio).round() as i32);
    let chrome_h =
        (cur_outer_h - viewport_h_win32).clamp(nc_h, nc_h + (160.0 * ratio).round() as i32);
    let target_outer_w = (content_w * ratio).round() as i32 + chrome_w;
    let target_outer_h = (content_h * ratio).round() as i32 + chrome_h;
    (target_outer_w, target_outer_h, ratio)
}

pub fn fit_app_window(
    content_w: f64,
    content_h: f64,
    inner_w: f64,
    inner_h: f64,
) -> Result<WindowFitResult, String> {
    for (name, val) in [
        ("content_width", content_w),
        ("content_height", content_h),
        ("inner_width", inner_w),
        ("inner_height", inner_h),
    ] {
        if !val.is_finite() || val <= 100.0 || val > 16000.0 {
            return Err(format!("Invalid window dimension {}: {}", name, val));
        }
    }

    let Some(hwnd) = find_app_window() else {
        return Err("G10S Remapper app window not found".to_string());
    };
    apply_app_window_icon(hwnd, false);

    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return Err("G10S Remapper app window is not visible".to_string());
        }
        if IsIconic(hwnd) != 0 {
            return Err("Minimized window will not be auto-resized".to_string());
        }
        if IsZoomed(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }

        let mut wr = Rect::default();
        let mut cr = Rect::default();
        if GetWindowRect(hwnd, &mut wr) == 0 || GetClientRect(hwnd, &mut cr) == 0 {
            return Err("Failed to query window bounds (GetWindowRect/GetClientRect)".to_string());
        }

        let cur_outer_w = (wr.right - wr.left).max(1);
        let cur_outer_h = (wr.bottom - wr.top).max(1);
        let cur_client_w = (cr.right - cr.left).max(1);
        let cur_client_h = (cr.bottom - cr.top).max(1);

        let (target_outer_w, target_outer_h, ratio) = compute_target_outer_size(
            cur_outer_w,
            cur_outer_h,
            cur_client_w,
            cur_client_h,
            content_w,
            content_h,
            inner_w,
            inner_h,
        );

        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MonitorInfo::default();
        mi.cb_size = std::mem::size_of::<MonitorInfo>() as u32;
        let (work_left, work_top, work_right, work_bottom) =
            if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
                (
                    mi.rc_work.left,
                    mi.rc_work.top,
                    mi.rc_work.right,
                    mi.rc_work.bottom,
                )
            } else {
                (
                    wr.left,
                    wr.top,
                    wr.left + target_outer_w.max(cur_outer_w).max(640),
                    wr.top + target_outer_h.max(cur_outer_h).max(420),
                )
            };

        let (next_x, next_y, next_w, next_h) = compute_fitted_window_rect(
            wr.left,
            wr.top,
            target_outer_w,
            target_outer_h,
            work_left,
            work_top,
            work_right,
            work_bottom,
        );

        if SetWindowPos(
            hwnd,
            ptr::null_mut(),
            next_x,
            next_y,
            next_w,
            next_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(format!("SetWindowPos failed (error {})", GetLastError()));
        }

        let mut after_wr = Rect::default();
        let mut after_cr = Rect::default();
        let (outer_width, outer_height) = if GetWindowRect(hwnd, &mut after_wr) != 0 {
            (after_wr.right - after_wr.left, after_wr.bottom - after_wr.top)
        } else {
            (next_w, next_h)
        };
        let (client_width, client_height) = if GetClientRect(hwnd, &mut after_cr) != 0 {
            (after_cr.right - after_cr.left, after_cr.bottom - after_cr.top)
        } else {
            (
                (next_w - (cur_outer_w - cur_client_w)).max(1),
                (next_h - (cur_outer_h - cur_client_h)).max(1),
            )
        };

        Ok(WindowFitResult {
            outer_width,
            outer_height,
            client_width,
            client_height,
            scale_ratio: ratio,
        })
    }
}

pub fn launch_app_window(url: &str) {
    if let Some(hwnd) = find_app_window() {
        apply_app_window_icon(hwnd, false);
        unsafe {
            if IsIconic(hwnd) != 0 || IsZoomed(hwnd) == 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
        return;
    }

    if let Some(browser) = find_chromium_app_browser() {
        let mut cmd = std::process::Command::new(&browser);
        cmd.arg(format!("--app={}", url));
        if let Some(profile_dir) = app_profile_dir() {
            cmd.arg(format!("--user-data-dir={}", profile_dir.to_string_lossy()));
        }
        cmd.arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-sync")
            .arg("--disable-extensions")
            .arg("--new-window")
            .arg("--window-size=1148,700");
        if cmd.spawn().is_ok() {
            return;
        }
    }
    let _ = shell_open(url, "");
}

pub fn shell_open(target: &str, args: &str) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("Launch target path is empty".to_string());
    }
    let op_w = to_wide("open");
    let target_w = to_wide(target);
    let args_w = if args.trim().is_empty() {
        None
    } else {
        Some(to_wide(args))
    };
    let hinst = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op_w.as_ptr(),
            target_w.as_ptr(),
            args_w.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst as isize) <= 32 {
        Err(format!("Launch failed (ShellExecute code {})", hinst as isize))
    } else {
        Ok(())
    }
}

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub fn acquire_single_instance_mutex() -> Result<SingleInstanceGuard, ()> {
    unsafe {
        let name = to_wide(r"Local\G10SRemapper_SingleInstance_Mutex");
        let h = CreateMutexW(ptr::null(), 0, name.as_ptr());
        if h.is_null() {
            return Err(());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return Err(());
        }
        Ok(SingleInstanceGuard(h))
    }
}

type SetProcessDpiAwarenessContextFn = unsafe extern "system" fn(*mut c_void) -> BOOL;
type GetDpiForSystemFn = unsafe extern "system" fn() -> u32;
type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
type GetSystemMetricsForDpiFn = unsafe extern "system" fn(i32, u32) -> i32;

struct DpiApi {
    set_context: Option<SetProcessDpiAwarenessContextFn>,
    get_sys_dpi: Option<GetDpiForSystemFn>,
    get_win_dpi: Option<GetDpiForWindowFn>,
    get_metrics_for_dpi: Option<GetSystemMetricsForDpiFn>,
}

static DPI_API: OnceLock<DpiApi> = OnceLock::new();
static APP_ICON_CACHE: OnceLock<Mutex<HashMap<(bool, i32), usize>>> = OnceLock::new();

fn dpi_api() -> &'static DpiApi {
    DPI_API.get_or_init(|| unsafe {
        let user32_w = to_wide("user32.dll");
        let module = LoadLibraryW(user32_w.as_ptr());
        if module.is_null() {
            return DpiApi {
                set_context: None,
                get_sys_dpi: None,
                get_win_dpi: None,
                get_metrics_for_dpi: None,
            };
        }
        let load = |name: &[u8]| -> *const c_void { GetProcAddress(module, name.as_ptr()) };
        let p_set = load(b"SetProcessDpiAwarenessContext\0");
        let p_sys = load(b"GetDpiForSystem\0");
        let p_win = load(b"GetDpiForWindow\0");
        let p_met = load(b"GetSystemMetricsForDpi\0");
        DpiApi {
            set_context: (!p_set.is_null())
                .then(|| std::mem::transmute::<*const c_void, SetProcessDpiAwarenessContextFn>(p_set)),
            get_sys_dpi: (!p_sys.is_null())
                .then(|| std::mem::transmute::<*const c_void, GetDpiForSystemFn>(p_sys)),
            get_win_dpi: (!p_win.is_null())
                .then(|| std::mem::transmute::<*const c_void, GetDpiForWindowFn>(p_win)),
            get_metrics_for_dpi: (!p_met.is_null())
                .then(|| std::mem::transmute::<*const c_void, GetSystemMetricsForDpiFn>(p_met)),
        }
    })
}

/// Windows 10/11 Per-Monitor V2 DPI 인식을 활성화한다 (구형 OS/미지원 환경에서는 안전 폴백).
pub fn enable_per_monitor_dpi_awareness() -> bool {
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    if let Some(f) = dpi_api().set_context {
        unsafe { f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as *mut c_void) != 0 }
    } else {
        false
    }
}

pub fn get_system_dpi() -> u32 {
    if let Some(f) = dpi_api().get_sys_dpi {
        let dpi = unsafe { f() };
        if dpi >= 96 {
            return dpi;
        }
    }
    96
}

pub fn get_window_dpi(hwnd: HWND) -> u32 {
    if !hwnd.is_null() {
        if let Some(f) = dpi_api().get_win_dpi {
            let dpi = unsafe { f(hwnd) };
            if dpi >= 96 {
                return dpi;
            }
        }
    }
    get_system_dpi()
}

pub fn get_icon_metric_for_dpi(metric: i32, dpi: u32) -> i32 {
    let eff_dpi = dpi.max(96);
    if let Some(f) = dpi_api().get_metrics_for_dpi {
        let val = unsafe { f(metric, eff_dpi) };
        if val > 0 {
            return val.clamp(16, 256);
        }
    }
    let base = unsafe { GetSystemMetrics(metric) };
    if base > 0 {
        let scaled = ((base as f64) * (eff_dpi as f64) / 96.0).round() as i32;
        return scaled.clamp(16, 256);
    }
    if metric == SM_CXICON {
        (((32.0 * eff_dpi as f64) / 96.0).round() as i32).clamp(32, 256)
    } else {
        (((16.0 * eff_dpi as f64) / 96.0).round() as i32).clamp(16, 256)
    }
}

/// 지정한 물리 픽셀 크기의 SSAA 고해상도 32-bit BGRA `HICON`을 생성한다.
pub fn create_programmatic_icon_sized(paused: bool, size: i32) -> HICON {
    let sz = size.clamp(16, 256);
    let rgba = crate::icon_art::render_icon_rgba(paused, sz as u32);
    unsafe {
        let bmi = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: sz,
            bi_height: -sz, // top-down DIB
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0, // BI_RGB
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };

        let hdc = CreateCompatibleDC(ptr::null_mut());
        let mut bits: *mut c_void = ptr::null_mut();
        let hbm_color = CreateDIBSection(hdc, &bmi, 0, &mut bits, ptr::null_mut(), 0);
        if hbm_color.is_null() || bits.is_null() {
            if !hdc.is_null() {
                DeleteDC(hdc);
            }
            return ptr::null_mut();
        }

        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (sz * sz) as usize);
        let mask_stride = (((sz as usize) + 15) / 16) * 2;
        let mut mask_bytes = vec![0u8; mask_stride * (sz as usize)];

        for y in 0..sz as usize {
            let row_off = y * (sz as usize);
            let mask_row_off = y * mask_stride;
            for x in 0..sz as usize {
                let p = (row_off + x) * 4;
                let r = rgba[p];
                let g = rgba[p + 1];
                let b = rgba[p + 2];
                let a = rgba[p + 3];
                if a == 0 {
                    pixels[row_off + x] = 0;
                    mask_bytes[mask_row_off + (x >> 3)] |= 0x80u8 >> (x & 7);
                } else {
                    pixels[row_off + x] =
                        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                }
            }
        }

        let hbm_mask = CreateBitmap(sz, sz, 1, 1, mask_bytes.as_ptr() as *const c_void);
        let ii = IconInfo {
            f_icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            hbm_mask,
            hbm_color,
        };
        let hicon = CreateIconIndirect(&ii);

        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        DeleteObject(hbm_color);
        DeleteDC(hdc);
        hicon
    }
}

/// 시스템 트레이 현재 모니터 DPI에 맞춘 1:1 네이티브 고해상도 트레이 아이콘을 생성한다.
pub fn create_programmatic_tray_icon(paused: bool) -> HICON {
    let sz = get_icon_metric_for_dpi(SM_CXSMICON, get_system_dpi()).max(16);
    create_programmatic_icon_sized(paused, sz)
}

fn cached_app_window_icon(paused: bool, size: i32) -> HICON {
    let sz = size.clamp(16, 256);
    let cache = APP_ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap();
    if let Some(&raw) = guard.get(&(paused, sz)) {
        return raw as HICON;
    }
    let hicon = create_programmatic_icon_sized(paused, sz);
    if !hicon.is_null() {
        guard.insert((paused, sz), hicon as usize);
    }
    hicon
}

/// Edge `--app` 창의 작업 표시줄(`ICON_BIG`)·타이틀바(`ICON_SMALL`)에 창 DPI 맞춤 SSAA 아이콘을 적용한다.
pub fn apply_app_window_icon(hwnd: HWND, paused: bool) {
    if hwnd.is_null() {
        return;
    }
    let dpi = get_window_dpi(hwnd);
    let big_sz = get_icon_metric_for_dpi(SM_CXICON, dpi).max(32);
    let small_sz = get_icon_metric_for_dpi(SM_CXSMICON, dpi).max(16);
    let h_big = cached_app_window_icon(paused, big_sz);
    let h_small = cached_app_window_icon(paused, small_sz);
    unsafe {
        if !h_big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, h_big as LPARAM);
        }
        if !h_small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, h_small as LPARAM);
        }
    }
}

/// `.exe`에 내장된 Win32 `RT_GROUP_ICON` 개수와 첫 대/소 `HICON` 추출 성공 여부를 확인한다.
pub fn count_embedded_exe_icons(path: &std::path::Path) -> (u32, bool) {
    let path_w = to_wide(&path.to_string_lossy());
    unsafe {
        let total = ExtractIconExW(path_w.as_ptr(), -1, ptr::null_mut(), ptr::null_mut(), 0);
        if total == 0 || total == u32::MAX {
            return (0, false);
        }
        let mut large: HICON = ptr::null_mut();
        let mut small: HICON = ptr::null_mut();
        let extracted = ExtractIconExW(path_w.as_ptr(), 0, &mut large, &mut small, 1);
        let valid = extracted > 0 && (!large.is_null() || !small.is_null());
        if !large.is_null() {
            DestroyIcon(large);
        }
        if !small.is_null() {
            DestroyIcon(small);
        }
        (total, valid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn x64_win32_struct_layouts_match_sdk() {
        assert_eq!(size_of::<RawInputDeviceList>(), 16);
        assert_eq!(size_of::<RawInputDevice>(), 16);
        assert_eq!(size_of::<RawInputHeader>(), 24);
        assert_eq!(size_of::<RawMouse>(), 24);
        assert_eq!(offset_of!(RawMouse, us_button_flags), 4);
        assert_eq!(offset_of!(RawMouse, ul_raw_buttons), 8);
        assert_eq!(size_of::<RawKeyboard>(), 16);
        assert_eq!(size_of::<RidDeviceInfo>(), 32);
        assert_eq!(size_of::<KbdLlHookStruct>(), 24);
        assert_eq!(size_of::<MsLlHookStruct>(), 32);
        assert_eq!(offset_of!(MsLlHookStruct, dw_extra_info), 24);
        assert_eq!(size_of::<Input>(), 40);
        assert_eq!(size_of::<NotifyIconDataW>(), 976);
        assert_eq!(size_of::<Rect>(), 16);
        assert_eq!(size_of::<MonitorInfo>(), 40);
        assert_eq!(offset_of!(MonitorInfo, rc_monitor), 4);
        assert_eq!(offset_of!(MonitorInfo, rc_work), 20);
        assert_eq!(offset_of!(MonitorInfo, dw_flags), 36);
        assert_eq!(size_of::<ShellExecuteInfoW>(), 112);
        assert_eq!(offset_of!(ShellExecuteInfoW, h_process), 104);
    }

    #[test]
    fn compute_fitted_window_rect_clamps_to_work_area_and_minimum() {
        // 일반 맞춤: 위치/크기 그대로 유지
        assert_eq!(
            compute_fitted_window_rect(100, 80, 1164, 710, 0, 0, 1920, 1040),
            (100, 80, 1164, 710)
        );
        // 우하단 모니터 경계 이탈 방지
        assert_eq!(
            compute_fitted_window_rect(1200, 600, 1164, 710, 0, 0, 1920, 1040),
            (756, 330, 1164, 710)
        );
        // 화면보다 큰 목표 크기는 작업 영역 이내로 클램프
        assert_eq!(
            compute_fitted_window_rect(-50, -30, 2400, 1400, 0, 0, 1280, 720),
            (0, 0, 1280, 720)
        );
        // 너무 작은 요청은 최소 하한(640x420) 유지
        assert_eq!(
            compute_fitted_window_rect(40, 50, 300, 200, 0, 0, 1920, 1040),
            (40, 50, 640, 420)
        );
        // 음수 좌표를 가지는 보조 모니터 작업 영역 지원
        assert_eq!(
            compute_fitted_window_rect(-2000, -100, 1164, 710, -1920, 0, 0, 1040),
            (-1920, 0, 1164, 710)
        );
    }

    #[test]
    fn compute_target_outer_size_handles_dpi_and_custom_titlebar() {
        // 100% DPI: Win32 표준 비클라이언트 (16px W, 39px H)
        let (w, h, r) = compute_target_outer_size(1164, 900, 1148, 861, 1148.0, 676.0, 1148.0, 861.0);
        assert_eq!((w, h), (1164, 715));
        assert!((r - 1.0).abs() < 1e-6);

        // 125% DPI + Chromium WM_NCCALCSIZE 커스텀 타이틀바 (inner_h 대비 40px 크롬)
        // cur_client_w=1435, inner_w=1148 => ratio=1.25
        // cur_outer_h=1050, inner_h=800 (1000px client content + 40px titlebar + 10px frame = 1050)
        let (w125, h125, r125) =
            compute_target_outer_size(1455, 1050, 1449, 1042, 1148.0, 676.0, 1148.0, 800.0);
        assert!((r125 - 1.262195).abs() < 0.01);
        assert!(w125 >= 1445 && w125 <= 1465);
        assert!(h125 >= 880 && h125 <= 915);

        // 비정상 inner_w=0.0 시 scale_ratio=1.0 안전 폴백
        let (wf, hf, rf) = compute_target_outer_size(1164, 800, 1148, 760, 1148.0, 680.0, 0.0, 760.0);
        assert_eq!(rf, 1.0);
        assert!(wf >= 1148 && hf >= 680);
    }

    #[test]
    fn app_window_title_and_class_filter_matches_expected_windows() {
        assert_eq!(
            is_app_window_match("Chrome_WidgetWin_1", "G10S Remapper — 리모컨 버튼 리매퍼"),
            2
        );
        assert_eq!(
            is_app_window_match("Chrome_WidgetWin_1", "G10S Remapper — Remote Button Remapper"),
            2
        );
        assert_eq!(
            is_app_window_match("Chrome_WidgetWin_1", "G10S Remapper - Microsoft Edge"),
            1
        );
        assert_eq!(is_app_window_match("G10SRemapper_TrayWindow", "G10SRemapper"), 0);
        assert_eq!(
            is_app_window_match("Chrome_WidgetWin_1", "ui.html - G10SRemapper - Visual Studio Code"),
            0
        );
        assert_eq!(is_app_window_match("CabinetWClass", "G10S Remapper"), 0);
    }

    #[test]
    fn fit_app_window_rejects_invalid_dimensions() {
        assert!(fit_app_window(f64::NAN, 700.0, 1148.0, 700.0).is_err());
        assert!(fit_app_window(1148.0, f64::INFINITY, 1148.0, 700.0).is_err());
        assert!(fit_app_window(50.0, 700.0, 1148.0, 700.0).is_err());
        assert!(fit_app_window(1148.0, 700.0, 1148.0, 20000.0).is_err());
        assert!(fit_app_window(-10.0, 700.0, 1148.0, 700.0).is_err());
    }

    #[test]
    fn high_dpi_icon_creation_and_metrics_succeed() {
        for dpi in [96u32, 144, 192] {
            let big = get_icon_metric_for_dpi(SM_CXICON, dpi);
            let small = get_icon_metric_for_dpi(SM_CXSMICON, dpi);
            assert!((32..=256).contains(&big));
            assert!((16..=256).contains(&small));
        }

        for paused in [false, true] {
            for sz in [16i32, 24, 32, 48] {
                let h = create_programmatic_icon_sized(paused, sz);
                assert!(!h.is_null(), "failed HICON at paused={} size={}", paused, sz);
                unsafe {
                    DestroyIcon(h);
                }
            }
            let tray = create_programmatic_tray_icon(paused);
            assert!(!tray.is_null());
            unsafe {
                DestroyIcon(tray);
            }
        }

        // NULL HWND 안전 무시 검증
        apply_app_window_icon(ptr::null_mut(), false);
        assert_eq!(count_embedded_exe_icons(std::path::Path::new(r"C:\nonexistent-g10s.exe")), (0, false));
    }
}
