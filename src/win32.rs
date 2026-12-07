//! Win32 FFI 선언 및 안전한 래퍼 (x86_64 MSVC).

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;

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

pub const ERROR_ALREADY_EXISTS: u32 = 183;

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

pub const SW_SHOWNORMAL: i32 = 1;

// 레지스트리 상수
pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
pub const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
pub const KEY_READ: u32 = 0x0002_0019;
pub const KEY_SET_VALUE: u32 = 0x0002;
pub const KEY_QUERY_VALUE: u32 = 0x0001;
pub const REG_SZ: u32 = 1;

// HidP 상수
pub const HIDP_INPUT: i32 = 0;
pub const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;
pub const HIDP_STATUS_BUFFER_TOO_SMALL: i32 = 0xC011_0007u32 as i32;

// BCrypt
pub const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

pub type WNDPROC = Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;
pub type HOOKPROC = Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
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
#[derive(Debug, Clone, Copy, Default)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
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
    pub fn PostThreadMessageW(idThread: u32, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn PostQuitMessage(nExitCode: i32);
    pub fn RegisterWindowMessageW(lpString: *const u16) -> u32;
    pub fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    pub fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> HWND;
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
            return Err(format!("레지스트리 키 열기 실패 (오류 코드 {})", rc));
        }

        let res = if enable {
            let exe = current_exe_path().ok_or_else(|| {
                RegCloseKey(hkey);
                "실행 파일 경로를 확인할 수 없습니다".to_string()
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
            Err(format!("자동 실행 레지스트리 설정 실패 (오류 코드 {})", res))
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
            "설정 파일 원자적 교체 실패 (오류 코드 {})",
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

pub fn launch_app_window(url: &str) {
    if let Some(browser) = find_chromium_app_browser() {
        let app_arg = format!("--app={}", url);
        if std::process::Command::new(&browser)
            .arg(app_arg)
            .arg("--window-size=1156,760")
            .spawn()
            .is_ok()
        {
            return;
        }
    }
    let _ = shell_open(url, "");
}

pub fn shell_open(target: &str, args: &str) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("실행 경로가 비어 있습니다".to_string());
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
        Err(format!("실행 실패 (ShellExecute 코드 {})", hinst as isize))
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

/// 외부 `.ico` 없이 32x32 BGRA 트레이 아이콘을 동적으로 생성한다.
pub fn create_programmatic_tray_icon(paused: bool) -> HICON {
    unsafe {
        const W: i32 = 32;
        const H: i32 = 32;
        let bmi = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: W,
            bi_height: -H, // top-down DIB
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

        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (W * H) as usize);
        let (bg_outer, bg_inner): ((u8, u8, u8), (u8, u8, u8)) = if paused {
            ((217, 119, 6), (71, 85, 105)) // 일시 정지: 앰버/슬레이트
        } else {
            ((14, 165, 233), (37, 99, 235)) // 활성: 시안/블루
        };

        for y in 0..H {
            for x in 0..W {
                let dx = x as f32 - 15.5;
                let dy = y as f32 - 15.5;
                let r = (dx * dx + dy * dy).sqrt();
                let idx = (y * W + x) as usize;
                if r > 15.0 {
                    pixels[idx] = 0x0000_0000;
                } else {
                    let t = (x as f32 + y as f32) / 62.0;
                    let cr = ((bg_outer.0 as f32) * (1.0 - t) + (bg_inner.0 as f32) * t) as u8;
                    let cg = ((bg_outer.1 as f32) * (1.0 - t) + (bg_inner.1 as f32) * t) as u8;
                    let cb = ((bg_outer.2 as f32) * (1.0 - t) + (bg_inner.2 as f32) * t) as u8;
                    let mut argb =
                        0xFF00_0000 | ((cr as u32) << 16) | ((cg as u32) << 8) | (cb as u32);

                    if paused {
                        // 흰색 일시정지 막대 II
                        let in_bar1 = (10..=13).contains(&x) && (9..=22).contains(&y);
                        let in_bar2 = (18..=21).contains(&x) && (9..=22).contains(&y);
                        if in_bar1 || in_bar2 {
                            argb = 0xFFFF_FFFF;
                        }
                    } else {
                        // 리모컨 D-Pad 링 + 중앙 OK 도트
                        let is_ring = r >= 6.5 && r <= 9.2;
                        let is_center = r <= 3.1;
                        if is_ring || is_center {
                            argb = 0xFFFF_FFFF;
                        }
                    }
                    pixels[idx] = argb;
                }
            }
        }

        let mask_bytes = vec![0u8; ((W * H) / 8) as usize];
        let hbm_mask = CreateBitmap(W, H, 1, 1, mask_bytes.as_ptr() as *const c_void);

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
    }
}
