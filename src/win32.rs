#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type HMENU = *mut c_void;
pub type HICON = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HKEY = *mut c_void;
pub type BOOL = i32;

pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const FILE_SHARE_READ: u32 = 0x0000_0001;
pub const FILE_SHARE_WRITE: u32 = 0x0000_0002;
pub const OPEN_EXISTING: u32 = 3;
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
pub const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

pub const FILE_MAP_READ: u32 = 0x0004;

pub const DIGCF_PRESENT: u32 = 0x0000_0002;
pub const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;

pub const PIPE_TRANSFER_TIMEOUT: u32 = 0x03;
pub const AUTO_CLEAR_STALL: u32 = 0x02;
pub const ERROR_SEM_TIMEOUT: u32 = 121;
pub const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;
pub const WAIT_OBJECT_0: u32 = 0x0000_0000;
pub const PIPE_READMODE_MESSAGE: u32 = 0x0000_0002;
pub const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
pub const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
pub const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;

pub const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
pub const KEY_READ: u32 = 0x20019;
pub const KEY_SET_VALUE: u32 = 0x0002;
pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_DWORD: u32 = 4;

pub const ERROR_ALREADY_EXISTS: u32 = 183;
pub const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;

pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const WM_HOTKEY: u32 = 0x0312;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_APP_TRAY: u32 = 0x8000 + 42;

pub const WS_OVERLAPPED: u32 = 0x0000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const BS_PUSHBUTTON: u32 = 0x0000_0000;
pub const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;

pub const PBT_POWERSETTINGCHANGE: usize = 0x8013;
pub const SPI_GETSCREENSAVERRUNNING: u32 = 0x0072;
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_NOREPEAT: u32 = 0x4000;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const PROCESS_TERMINATE: u32 = 0x0001;
pub const SYNCHRONIZE: u32 = 0x0010_0000;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

pub const PM_REMOVE: u32 = 0x0001;
pub const MF_STRING: u32 = 0x0000_0000;
pub const MF_POPUP: u32 = 0x0000_0010;
pub const MF_SEPARATOR: u32 = 0x0000_0800;
pub const MF_CHECKED: u32 = 0x0000_0008;
pub const MF_GRAYED: u32 = 0x0000_0001;
pub const TPM_BOTTOMALIGN: u32 = 0x0020;
pub const TPM_LEFTALIGN: u32 = 0x0000;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;

pub const NIM_ADD: u32 = 0x0000_0000;
pub const NIM_MODIFY: u32 = 0x0000_0001;
pub const NIM_DELETE: u32 = 0x0000_0002;
pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;
pub const NIF_INFO: u32 = 0x0000_0010;
pub const NIIF_INFO: u32 = 0x0000_0001;

pub const IDI_APPLICATION: *const u16 = 32512usize as *const u16;
pub const IDC_ARROW: *const u16 = 32512usize as *const u16;
pub const IDC_HAND: *const u16 = 32649usize as *const u16;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;
pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;
pub const CF_UNICODETEXT: u32 = 13;
pub const MB_OK: u32 = 0x0000_0000;
pub const MB_YESNOCANCEL: u32 = 0x0000_0003;
pub const MB_YESNO: u32 = 0x0000_0004;
pub const MB_ICONQUESTION: u32 = 0x0000_0020;
pub const MB_ICONINFORMATION: u32 = 0x0000_0040;
pub const MB_ICONWARNING: u32 = 0x0000_0030;
pub const IDCANCEL: i32 = 2;
pub const IDYES: i32 = 6;
pub const IDNO: i32 = 7;
pub const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

pub const TRANSPARENT: i32 = 1;
pub const DT_LEFT: u32 = 0x0000_0000;
pub const DT_CENTER: u32 = 0x0000_0001;
pub const DT_RIGHT: u32 = 0x0000_0002;
pub const DT_VCENTER: u32 = 0x0000_0004;
pub const DT_SINGLELINE: u32 = 0x0000_0020;
pub const DT_NOPREFIX: u32 = 0x0000_0800;
pub const DT_END_ELLIPSIS: u32 = 0x0000_8000;
pub const SRCCOPY: u32 = 0x00CC_0020;
pub const PS_SOLID: i32 = 0;
pub const FW_NORMAL: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;
pub const FW_BOLD: i32 = 700;
pub const DEFAULT_CHARSET: u32 = 1;
pub const CLEARTYPE_QUALITY: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub hdc: HANDLE,
    pub fErase: BOOL,
    pub rcPaint: RECT,
    pub fRestore: BOOL,
    pub fIncUpdate: BOOL,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GUID {
    pub Data1: u32,
    pub Data2: u16,
    pub Data3: u16,
    pub Data4: [u8; 8],
}

#[repr(C)]
pub struct SP_DEVICE_INTERFACE_DATA {
    pub cbSize: u32,
    pub InterfaceClassGuid: GUID,
    pub Flags: u32,
    pub Reserved: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FILETIME {
    pub dwLowDateTime: u32,
    pub dwHighDateTime: u32,
}

#[repr(C)]
pub struct MEMORYSTATUSEX {
    pub dwLength: u32,
    pub dwMemoryLoad: u32,
    pub ullTotalPhys: u64,
    pub ullAvailPhys: u64,
    pub ullTotalPageFile: u64,
    pub ullAvailPageFile: u64,
    pub ullTotalVirtual: u64,
    pub ullAvailVirtual: u64,
    pub ullAvailExtendedVirtual: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: usize,
    pub lParam: isize,
    pub time: u32,
    pub pt: POINT,
}

pub type WNDPROC = Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>;

#[repr(C)]
pub struct WNDCLASSW {
    pub style: u32,
    pub lpfnWndProc: WNDPROC,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HANDLE,
    pub hbrBackground: HANDLE,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uID: u32,
    pub uFlags: u32,
    pub uCallbackMessage: u32,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: u32,
    pub dwStateMask: u32,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: u32,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: u32,
    pub guidItem: GUID,
    pub hBalloonIcon: HICON,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn LoadLibraryA(lpLibFileName: *const u8) -> HINSTANCE;
    pub fn LoadLibraryExW(lpLibFileName: *const u16, hFile: HANDLE, dwFlags: u32) -> HINSTANCE;
    pub fn SetDllDirectoryW(lpPathName: *const u16) -> BOOL;
    pub fn GetProcAddress(hModule: HINSTANCE, lpProcName: *const u8) -> *const c_void;
    pub fn GlobalLock(hMem: HANDLE) -> *const c_void;
    pub fn GlobalUnlock(hMem: HANDLE) -> BOOL;
    pub fn CreateFileW(
        lpFileName: *const u16,
        dwDesiredAccess: u32,
        dwShareMode: u32,
        lpSecurityAttributes: *const c_void,
        dwCreationDisposition: u32,
        dwFlagsAndAttributes: u32,
        hTemplateFile: HANDLE,
    ) -> HANDLE;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn OpenFileMappingW(dwDesiredAccess: u32, bInheritHandle: BOOL, lpName: *const u16) -> HANDLE;
    pub fn MapViewOfFile(
        hFileMappingObject: HANDLE,
        dwDesiredAccess: u32,
        dwFileOffsetHigh: u32,
        dwFileOffsetLow: u32,
        dwNumberOfBytesToMap: usize,
    ) -> *const c_void;
    pub fn UnmapViewOfFile(lpBaseAddress: *const c_void) -> BOOL;
    pub fn GetSystemTimes(
        lpIdleTime: *mut FILETIME,
        lpKernelTime: *mut FILETIME,
        lpUserTime: *mut FILETIME,
    ) -> BOOL;
    pub fn GlobalMemoryStatusEx(lpBuffer: *mut MEMORYSTATUSEX) -> BOOL;
    pub fn CreateMutexW(
        lpMutexAttributes: *const c_void,
        bInitialOwner: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn OpenMutexW(dwDesiredAccess: u32, bInheritHandle: BOOL, lpName: *const u16) -> HANDLE;
    pub fn ReleaseMutex(hMutex: HANDLE) -> BOOL;
    pub fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: BOOL, dwProcessId: u32) -> HANDLE;
    pub fn TerminateProcess(hProcess: HANDLE, uExitCode: u32) -> BOOL;
    pub fn QueryFullProcessImageNameW(
        hProcess: HANDLE,
        dwFlags: u32,
        lpExeName: *mut u16,
        lpdwSize: *mut u32,
    ) -> BOOL;
    pub fn QueryPerformanceFrequency(lpFrequency: *mut i64) -> BOOL;
    pub fn QueryPerformanceCounter(lpPerformanceCount: *mut i64) -> BOOL;
    pub fn GetLastError() -> u32;
    pub fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    pub fn AttachConsole(dwProcessId: u32) -> BOOL;
    pub fn FindFirstChangeNotificationW(
        lpPathName: *const u16,
        bWatchSubtree: BOOL,
        dwNotifyFilter: u32,
    ) -> HANDLE;
    pub fn FindNextChangeNotification(hChangeHandle: HANDLE) -> BOOL;
    pub fn FindCloseChangeNotification(hChangeHandle: HANDLE) -> BOOL;
    pub fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: u32) -> u32;
    pub fn DeviceIoControl(
        hDevice: HANDLE,
        dwIoControlCode: u32,
        lpInBuffer: *const c_void,
        nInBufferSize: u32,
        lpOutBuffer: *mut c_void,
        nOutBufferSize: u32,
        lpBytesReturned: *mut u32,
        lpOverlapped: *mut c_void,
    ) -> BOOL;
    pub fn SetNamedPipeHandleState(
        hNamedPipe: HANDLE,
        lpMode: *const u32,
        lpMaxCollectionCount: *const u32,
        lpCollectDataTimeout: *const u32,
    ) -> BOOL;
    pub fn WaitNamedPipeW(lpNamedPipeName: *const u16, nTimeOut: u32) -> BOOL;
    pub fn WriteFile(
        hFile: HANDLE,
        lpBuffer: *const u8,
        nNumberOfBytesToWrite: u32,
        lpNumberOfBytesWritten: *mut u32,
        lpOverlapped: *mut c_void,
    ) -> BOOL;
    pub fn ReadFile(
        hFile: HANDLE,
        lpBuffer: *mut u8,
        nNumberOfBytesToRead: u32,
        lpNumberOfBytesRead: *mut u32,
        lpOverlapped: *mut c_void,
    ) -> BOOL;
    pub fn GetTickCount() -> u32;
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
    pub fn RegSetValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        Reserved: u32,
        dwType: u32,
        lpData: *const u8,
        cbData: u32,
    ) -> i32;
    pub fn RegDeleteValueW(hKey: HKEY, lpValueName: *const u16) -> i32;
    pub fn RegQueryValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        lpReserved: *const u32,
        lpType: *mut u32,
        lpData: *mut u8,
        lpcbData: *mut u32,
    ) -> i32;
    pub fn RegCloseKey(hKey: HKEY) -> i32;
}

#[link(name = "setupapi")]
extern "system" {
    pub fn SetupDiGetClassDevsW(
        ClassGuid: *const GUID,
        Enumerator: *const u16,
        hwndParent: HWND,
        Flags: u32,
    ) -> HANDLE;
    pub fn SetupDiEnumDeviceInterfaces(
        DeviceInfoSet: HANDLE,
        DeviceInfoData: *const c_void,
        InterfaceClassGuid: *const GUID,
        MemberIndex: u32,
        DeviceInterfaceData: *mut SP_DEVICE_INTERFACE_DATA,
    ) -> BOOL;
    pub fn SetupDiGetDeviceInterfaceDetailW(
        DeviceInfoSet: HANDLE,
        DeviceInterfaceData: *mut SP_DEVICE_INTERFACE_DATA,
        DeviceInterfaceDetailData: *mut u8,
        DeviceInterfaceDetailDataSize: u32,
        RequiredSize: *mut u32,
        DeviceInfoData: *mut c_void,
    ) -> BOOL;
    pub fn SetupDiDestroyDeviceInfoList(DeviceInfoSet: HANDLE) -> BOOL;
}

// Dynamic loader for winusb.dll (part of Windows OS, loaded via LoadLibraryA/GetProcAddress)
struct WinUsbFns {
    init: unsafe extern "system" fn(HANDLE, *mut HANDLE) -> BOOL,
    free: unsafe extern "system" fn(HANDLE) -> BOOL,
    set_policy: unsafe extern "system" fn(HANDLE, u8, u32, u32, *const c_void) -> BOOL,
    write_pipe: unsafe extern "system" fn(HANDLE, u8, *const u8, u32, *mut u32, *const c_void) -> BOOL,
    read_pipe: unsafe extern "system" fn(HANDLE, u8, *mut u8, u32, *mut u32, *const c_void) -> BOOL,
    abort_pipe: unsafe extern "system" fn(HANDLE, u8) -> BOOL,
    reset_pipe: unsafe extern "system" fn(HANDLE, u8) -> BOOL,
}

fn winusb_fns() -> Option<&'static WinUsbFns> {
    use std::sync::OnceLock;
    static FNS: OnceLock<Option<WinUsbFns>> = OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let h = LoadLibraryA(b"winusb.dll\0".as_ptr());
        if h.is_null() {
            return None;
        }
        let p_init = GetProcAddress(h, b"WinUsb_Initialize\0".as_ptr());
        let p_free = GetProcAddress(h, b"WinUsb_Free\0".as_ptr());
        let p_pol = GetProcAddress(h, b"WinUsb_SetPipePolicy\0".as_ptr());
        let p_wr = GetProcAddress(h, b"WinUsb_WritePipe\0".as_ptr());
        let p_rd = GetProcAddress(h, b"WinUsb_ReadPipe\0".as_ptr());
        let p_ab = GetProcAddress(h, b"WinUsb_AbortPipe\0".as_ptr());
        let p_rs = GetProcAddress(h, b"WinUsb_ResetPipe\0".as_ptr());
        if p_init.is_null()
            || p_free.is_null()
            || p_pol.is_null()
            || p_wr.is_null()
            || p_rd.is_null()
            || p_ab.is_null()
            || p_rs.is_null()
        {
            return None;
        }
        Some(WinUsbFns {
            init: std::mem::transmute(p_init),
            free: std::mem::transmute(p_free),
            set_policy: std::mem::transmute(p_pol),
            write_pipe: std::mem::transmute(p_wr),
            read_pipe: std::mem::transmute(p_rd),
            abort_pipe: std::mem::transmute(p_ab),
            reset_pipe: std::mem::transmute(p_rs),
        })
    })
    .as_ref()
}

pub unsafe fn WinUsb_Initialize(DeviceHandle: HANDLE, InterfaceHandle: *mut HANDLE) -> BOOL {
    winusb_fns().map(|f| (f.init)(DeviceHandle, InterfaceHandle)).unwrap_or(0)
}
pub unsafe fn WinUsb_Free(InterfaceHandle: HANDLE) -> BOOL {
    winusb_fns().map(|f| (f.free)(InterfaceHandle)).unwrap_or(0)
}
pub unsafe fn WinUsb_SetPipePolicy(
    InterfaceHandle: HANDLE,
    PipeID: u8,
    PolicyType: u32,
    ValueLength: u32,
    Value: *const c_void,
) -> BOOL {
    winusb_fns()
        .map(|f| (f.set_policy)(InterfaceHandle, PipeID, PolicyType, ValueLength, Value))
        .unwrap_or(0)
}
pub unsafe fn WinUsb_WritePipe(
    InterfaceHandle: HANDLE,
    PipeID: u8,
    Buffer: *const u8,
    BufferLength: u32,
    LengthTransferred: *mut u32,
    Overlapped: *const c_void,
) -> BOOL {
    winusb_fns()
        .map(|f| (f.write_pipe)(InterfaceHandle, PipeID, Buffer, BufferLength, LengthTransferred, Overlapped))
        .unwrap_or(0)
}
pub unsafe fn WinUsb_ReadPipe(
    InterfaceHandle: HANDLE,
    PipeID: u8,
    Buffer: *mut u8,
    BufferLength: u32,
    LengthTransferred: *mut u32,
    Overlapped: *const c_void,
) -> BOOL {
    winusb_fns()
        .map(|f| (f.read_pipe)(InterfaceHandle, PipeID, Buffer, BufferLength, LengthTransferred, Overlapped))
        .unwrap_or(0)
}
pub unsafe fn WinUsb_AbortPipe(InterfaceHandle: HANDLE, PipeID: u8) -> BOOL {
    winusb_fns().map(|f| (f.abort_pipe)(InterfaceHandle, PipeID)).unwrap_or(0)
}
pub unsafe fn WinUsb_ResetPipe(InterfaceHandle: HANDLE, PipeID: u8) -> BOOL {
    winusb_fns().map(|f| (f.reset_pipe)(InterfaceHandle, PipeID)).unwrap_or(0)
}

type GetIfTableFn = unsafe extern "system" fn(*mut u8, *mut u32, BOOL) -> u32;

pub unsafe fn IpHlp_GetIfTable(pIfTable: *mut u8, pdwSize: *mut u32, bOrder: BOOL) -> u32 {
    use std::sync::OnceLock;
    static FN: OnceLock<Option<GetIfTableFn>> = OnceLock::new();
    let f_opt = FN.get_or_init(|| {
        let h = LoadLibraryA(b"iphlpapi.dll\0".as_ptr());
        if h.is_null() {
            return None;
        }
        let p = GetProcAddress(h, b"GetIfTable\0".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute(p))
        }
    });
    match f_opt {
        Some(f) => f(pIfTable, pdwSize, bOrder),
        None => 1,
    }
}

#[link(name = "winmm")]
extern "system" {
    pub fn timeBeginPeriod(uPeriod: u32) -> u32;
    pub fn timeEndPeriod(uPeriod: u32) -> u32;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(lpWndClass: *const WNDCLASSW) -> u16;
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
        lpParam: *const c_void,
    ) -> HWND;
    pub fn DestroyWindow(hWnd: HWND) -> BOOL;
    pub fn DefWindowProcW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> isize;
    pub fn PeekMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
        wRemoveMsg: u32,
    ) -> BOOL;
    pub fn GetMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
    ) -> BOOL;
    pub fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lpMsg: *const MSG) -> isize;
    pub fn PostQuitMessage(nExitCode: i32);
    pub fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    pub fn UpdateWindow(hWnd: HWND) -> BOOL;
    pub fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    pub fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HANDLE;
    pub fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    pub fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    pub fn SetWindowTextW(hWnd: HWND, lpString: *const u16) -> BOOL;
    pub fn IsWindow(hWnd: HWND) -> BOOL;
    pub fn SetFocus(hWnd: HWND) -> HWND;
    pub fn GetSystemMetrics(nIndex: i32) -> i32;
    pub fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HANDLE;
    pub fn SetCursor(hCursor: HANDLE) -> HANDLE;
    pub fn SendMessageW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> isize;
    pub fn GetKeyState(nVirtKey: i32) -> i16;
    pub fn FillRect(hDC: HANDLE, lprc: *const RECT, hbr: HANDLE) -> i32;
    pub fn FrameRect(hDC: HANDLE, lprc: *const RECT, hbr: HANDLE) -> i32;
    pub fn DrawTextW(
        hdc: HANDLE,
        lpchText: *const u16,
        cchText: i32,
        lprc: *mut RECT,
        format: u32,
    ) -> i32;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(hMenu: HMENU, uFlags: u32, uIDNewItem: usize, lpNewItem: *const u16) -> BOOL;
    pub fn TrackPopupMenu(
        hMenu: HMENU,
        uFlags: u32,
        x: i32,
        y: i32,
        nReserved: i32,
        hWnd: HWND,
        prcRect: *const c_void,
    ) -> BOOL;
    pub fn DestroyMenu(hMenu: HMENU) -> BOOL;
    pub fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    pub fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    pub fn LoadIconW(hInstance: HINSTANCE, lpIconName: *const u16) -> HICON;
    pub fn OpenClipboard(hWndNewOwner: HWND) -> BOOL;
    pub fn CloseClipboard() -> BOOL;
    pub fn GetClipboardData(uFormat: u32) -> HANDLE;
    pub fn MessageBoxW(hWnd: HWND, lpText: *const u16, lpCaption: *const u16, uType: u32) -> i32;
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut u32) -> u32;
    pub fn EnumDisplaySettingsW(lpszDeviceName: *const u16, iModeNum: u32, lpDevMode: *mut u8) -> BOOL;
    pub fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> HWND;
    pub fn PostMessageW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> BOOL;
    pub fn RegisterHotKey(hWnd: HWND, id: i32, fsModifiers: u32, vk: u32) -> BOOL;
    pub fn UnregisterHotKey(hWnd: HWND, id: i32) -> BOOL;
    pub fn RegisterPowerSettingNotification(
        hRecipient: HANDLE,
        PowerSettingGuid: *const GUID,
        Flags: u32,
    ) -> HANDLE;
    pub fn UnregisterPowerSettingNotification(Handle: HANDLE) -> BOOL;
    pub fn SystemParametersInfoW(
        uiAction: u32,
        uiParam: u32,
        pvParam: *mut c_void,
        fWinIni: u32,
    ) -> BOOL;
    pub fn GetClassNameW(hWnd: HWND, lpClassName: *mut u16, nMaxCount: i32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: u32,
        bUnderline: u32,
        bStrikeOut: u32,
        iCharSet: u32,
        iOutPrecision: u32,
        iClipPrecision: u32,
        iQuality: u32,
        iPitchAndFamily: u32,
        pszFaceName: *const u16,
    ) -> HANDLE;
    pub fn SelectObject(hdc: HANDLE, h: HANDLE) -> HANDLE;
    pub fn DeleteObject(ho: HANDLE) -> BOOL;
    pub fn CreateSolidBrush(color: u32) -> HANDLE;
    pub fn CreatePen(iStyle: i32, cWidth: i32, color: u32) -> HANDLE;
    pub fn RoundRect(
        hdc: HANDLE,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> BOOL;
    pub fn MoveToEx(hdc: HANDLE, x: i32, y: i32, lppt: *mut POINT) -> BOOL;
    pub fn LineTo(hdc: HANDLE, x: i32, y: i32) -> BOOL;
    pub fn SetBkMode(hdc: HANDLE, mode: i32) -> i32;
    pub fn SetTextColor(hdc: HANDLE, color: u32) -> u32;
    pub fn CreateCompatibleDC(hdc: HANDLE) -> HANDLE;
    pub fn CreateCompatibleBitmap(hdc: HANDLE, cx: i32, cy: i32) -> HANDLE;
    pub fn DeleteDC(hdc: HANDLE) -> BOOL;
    pub fn BitBlt(
        hdc: HANDLE,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdcSrc: HANDLE,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> BOOL;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *const NOTIFYICONDATAW) -> BOOL;
    pub fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> HINSTANCE;
}

#[repr(C)]
pub struct OPENFILENAMEW {
    pub lStructSize: u32,
    pub hwndOwner: HWND,
    pub hInstance: HINSTANCE,
    pub lpstrFilter: *const u16,
    pub lpstrCustomFilter: *mut u16,
    pub nMaxCustFilter: u32,
    pub nFilterIndex: u32,
    pub lpstrFile: *mut u16,
    pub nMaxFile: u32,
    pub lpstrFileTitle: *mut u16,
    pub nMaxFileTitle: u32,
    pub lpstrInitialDir: *const u16,
    pub lpstrTitle: *const u16,
    pub Flags: u32,
    pub nFileOffset: u16,
    pub nFileExtension: u16,
    pub lpstrDefExt: *const u16,
    pub lCustData: isize,
    pub lpfnHook: *const c_void,
    pub lpTemplateName: *const u16,
    pub pvReserved: *mut c_void,
    pub dwReserved: u32,
    pub FlagsEx: u32,
}

pub const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
pub const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
pub const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

#[link(name = "comdlg32")]
extern "system" {
    pub fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> BOOL;
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn copy_wide_fixed(dst: &mut [u16], s: &str) {
    dst.fill(0);
    for (i, ch) in s.encode_utf16().take(dst.len().saturating_sub(1)).enumerate() {
        dst[i] = ch;
    }
}

pub unsafe fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    if OpenClipboard(hwnd) == 0 {
        return None;
    }
    let mut result = None;
    let h_data = GetClipboardData(CF_UNICODETEXT);
    if !h_data.is_null() {
        let ptr = GlobalLock(h_data) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while len < 8192 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            result = Some(String::from_utf16_lossy(slice).trim().to_string());
            let _ = GlobalUnlock(h_data);
        }
    }
    let _ = CloseClipboard();
    result.filter(|s| !s.is_empty())
}
