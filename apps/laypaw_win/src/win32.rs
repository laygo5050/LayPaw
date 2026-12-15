//! Native Win32 layered transparent window, tray icon, file-picker import, and hot-swap loop.

#![allow(non_snake_case, non_camel_case_types, clippy::too_many_arguments)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::time::Instant;

use crate::asset::{list_pet_entries, resolve_import_script, ImageLayer, PetEntry, PetPack};
use crate::clips::ClipPlayer;
use crate::config::{clamp_to_work_area, default_dock_position, AppConfig, WorkRect};
use crate::life::{Life, Mood};
use crate::motion::Motion;
use crate::physics::{PetSim, PetState};
use crate::renderer::PetRenderer;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HGDIOBJ = *mut c_void;
type HMONITOR = *mut c_void;
type HANDLE = *mut c_void;
type BOOL = i32;
type UINT = u32;
type DWORD = u32;
type WORD = u16;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type ATOM = u16;

const WS_POPUP: DWORD = 0x8000_0000;
const WS_EX_TOPMOST: DWORD = 0x0000_0008;
const WS_EX_TOOLWINDOW: DWORD = 0x0000_0080;
const WS_EX_LAYERED: DWORD = 0x0008_0000;
const CS_DBLCLKS: UINT = 0x0008;

const SW_SHOWNOACTIVATE: i32 = 4;
const HWND_TOPMOST: HWND = (-1isize) as HWND;
const HWND_NOTOPMOST: HWND = (-2isize) as HWND;
const SWP_NOSIZE: UINT = 0x0001;
const SWP_NOMOVE: UINT = 0x0002;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;

const WM_NULL: UINT = 0x0000;
const WM_DESTROY: UINT = 0x0002;
const WM_CLOSE: UINT = 0x0010;
const WM_QUIT: UINT = 0x0012;
const WM_NCHITTEST: UINT = 0x0084;
const WM_DISPLAYCHANGE: UINT = 0x007E;
const WM_DPICHANGED: UINT = 0x02E0;
const WM_TIMER: UINT = 0x0113;
const WM_COMMAND: UINT = 0x0111;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_LBUTTONDBLCLK: UINT = 0x0203;
const WM_RBUTTONUP: UINT = 0x0205;
const WM_MOUSELEAVE: UINT = 0x02A3;
const WM_WTSSESSION_CHANGE: UINT = 0x02B1;
const WM_APP_TRAY: UINT = 0x8001;

const WTS_SESSION_LOCK: WPARAM = 0x7;
const WTS_SESSION_UNLOCK: WPARAM = 0x8;
const NOTIFY_FOR_THIS_SESSION: DWORD = 0;

const HTTRANSPARENT: LRESULT = -1;
const HTCLIENT: LRESULT = 1;

const ULW_ALPHA: DWORD = 0x0000_0002;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const BI_RGB: DWORD = 0;
const DIB_RGB_COLORS: UINT = 0;

const NIM_ADD: DWORD = 0x0000_0000;
const NIM_MODIFY: DWORD = 0x0000_0001;
const NIM_DELETE: DWORD = 0x0000_0002;
const NIF_MESSAGE: UINT = 0x0000_0001;
const NIF_ICON: UINT = 0x0000_0002;
const NIF_TIP: UINT = 0x0000_0004;

const MF_STRING: UINT = 0x0000_0000;
const MF_POPUP: UINT = 0x0000_0010;
const MF_SEPARATOR: UINT = 0x0000_0800;
const MF_CHECKED: UINT = 0x0000_0008;
const TPM_RIGHTALIGN: UINT = 0x0008;
const TPM_BOTTOMALIGN: UINT = 0x0020;
const TPM_RETURNCMD: UINT = 0x0100;

const MONITOR_DEFAULTTONEAREST: DWORD = 2;
const SPI_GETWORKAREA: UINT = 0x0030;
const IDC_HAND: *const u16 = 32649 as *const u16;
const TME_LEAVE: DWORD = 0x0000_0002;
const PM_REMOVE: UINT = 0x0001;
const MB_OK: UINT = 0x0000_0000;
const MB_ICONINFORMATION: UINT = 0x0000_0040;
const MB_ICONERROR: UINT = 0x0000_0010;
const ATTACH_PARENT_PROCESS: DWORD = 0xFFFF_FFFF;

const OFN_FILEMUSTEXIST: DWORD = 0x0000_1000;
const OFN_PATHMUSTEXIST: DWORD = 0x0000_0800;
const OFN_NOCHANGEDIR: DWORD = 0x0000_0008;
const CREATE_NO_WINDOW: DWORD = 0x0800_0000;
const STARTF_USESTDHANDLES: DWORD = 0x0000_0100;
const HANDLE_FLAG_INHERIT: DWORD = 0x0000_0001;
const INFINITE: DWORD = 0xFFFF_FFFF;

const TIMER_ANIM_ID: usize = 1;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

// Menu command IDs
const CMD_AUTO: usize = 1000;
const CMD_PET: usize = 1001;
const CMD_LETTER: usize = 1002;
const CMD_SLEEP: usize = 1003;
const CMD_IMPORT_PET: usize = 1004;
const CMD_SIZE_192: usize = 1010;
const CMD_SIZE_256: usize = 1011;
const CMD_SIZE_320: usize = 1012;
const CMD_SIZE_384: usize = 1013;
const CMD_SIZE_448: usize = 1014;
const CMD_SIZE_512: usize = 1015;
const CMD_TOPMOST: usize = 1020;
const CMD_DOCK_CORNER: usize = 1021;
const CMD_PAUSE: usize = 1022;
const CMD_STATS: usize = 1030;
const CMD_EXIT: usize = 1099;
const CMD_SWITCH_BASE: usize = 2000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct BLENDFUNCTION {
    BlendOp: u8,
    BlendFlags: u8,
    SourceConstantAlpha: u8,
    AlphaFormat: u8,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: DWORD,
    biWidth: i32,
    biHeight: i32,
    biPlanes: WORD,
    biBitCount: WORD,
    biCompression: DWORD,
    biSizeImage: DWORD,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: DWORD,
    biClrImportant: DWORD,
}

#[repr(C)]
struct RGBQUAD {
    rgbBlue: u8,
    rgbGreen: u8,
    rgbRed: u8,
    rgbReserved: u8,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [RGBQUAD; 1],
}

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: UINT,
    style: UINT,
    lpfnWndProc: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HICON,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[repr(C)]
struct TRACKMOUSEEVENT {
    cbSize: DWORD,
    dwFlags: DWORD,
    hwndTrack: HWND,
    dwHoverTime: DWORD,
}

#[repr(C)]
struct MONITORINFO {
    cbSize: DWORD,
    rcMonitor: RECT,
    rcWork: RECT,
    dwFlags: DWORD,
}

#[repr(C)]
struct ICONINFO {
    fIcon: BOOL,
    xHotspot: DWORD,
    yHotspot: DWORD,
    hbmMask: HBITMAP,
    hbmColor: HBITMAP,
}

#[repr(C)]
struct NOTIFYICONDATAW {
    cbSize: DWORD,
    hWnd: HWND,
    uID: UINT,
    uFlags: UINT,
    uCallbackMessage: UINT,
    hIcon: HICON,
    szTip: [u16; 128],
    dwState: DWORD,
    dwStateMask: DWORD,
    szInfo: [u16; 256],
    uVersionOrTimeout: UINT,
    szInfoTitle: [u16; 64],
    dwInfoFlags: DWORD,
    guidItem: [u8; 16],
    hBalloonIcon: HICON,
}

#[repr(C)]
struct OPENFILENAMEW {
    lStructSize: DWORD,
    hwndOwner: HWND,
    hInstance: HINSTANCE,
    lpstrFilter: *const u16,
    lpstrCustomFilter: *mut u16,
    nMaxCustFilter: DWORD,
    nFilterIndex: DWORD,
    lpstrFile: *mut u16,
    nMaxFile: DWORD,
    lpstrFileTitle: *mut u16,
    nMaxFileTitle: DWORD,
    lpstrInitialDir: *const u16,
    lpstrTitle: *const u16,
    Flags: DWORD,
    nFileOffset: WORD,
    nFileExtension: WORD,
    lpstrDefExt: *const u16,
    lCustData: LPARAM,
    lpfnHook: *const c_void,
    lpTemplateName: *const u16,
    pvReserved: *mut c_void,
    dwReserved: DWORD,
    FlagsEx: DWORD,
}

#[repr(C)]
struct SECURITY_ATTRIBUTES {
    nLength: DWORD,
    lpSecurityDescriptor: *mut c_void,
    bInheritHandle: BOOL,
}

#[repr(C)]
struct STARTUPINFOW {
    cb: DWORD,
    lpReserved: *mut u16,
    lpDesktop: *mut u16,
    lpTitle: *mut u16,
    dwX: DWORD,
    dwY: DWORD,
    dwXSize: DWORD,
    dwYSize: DWORD,
    dwXCountChars: DWORD,
    dwYCountChars: DWORD,
    dwFillAttribute: DWORD,
    dwFlags: DWORD,
    wShowWindow: WORD,
    cbReserved2: WORD,
    lpReserved2: *mut u8,
    hStdInput: HANDLE,
    hStdOutput: HANDLE,
    hStdError: HANDLE,
}

#[repr(C)]
#[derive(Default)]
struct PROCESS_INFORMATION {
    hProcess: HANDLE,
    hThread: HANDLE,
    dwProcessId: DWORD,
    dwThreadId: DWORD,
}

#[repr(C)]
#[derive(Default)]
struct PROCESS_MEMORY_COUNTERS_EX {
    cb: DWORD,
    PageFaultCount: DWORD,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
    PrivateUsage: usize,
}

#[repr(C)]
#[derive(Default)]
struct LASTINPUTINFO {
    cbSize: UINT,
    dwTime: DWORD,
}

#[repr(C)]
#[derive(Default)]
struct FILETIME {
    dwLowDateTime: DWORD,
    dwHighDateTime: DWORD,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
    fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: DWORD,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(hWnd: HWND) -> BOOL;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn PostQuitMessage(nExitCode: i32);
    fn PostMessageW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn PeekMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: UINT,
        wMsgFilterMax: UINT,
        wRemoveMsg: UINT,
    ) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn SetTimer(hWnd: HWND, nIDEvent: usize, uElapse: UINT, lpTimerFunc: *const c_void) -> usize;
    fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: UINT,
    ) -> BOOL;
    fn UpdateLayeredWindow(
        hWnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: DWORD,
        pblend: *const BLENDFUNCTION,
        dwFlags: DWORD,
    ) -> BOOL;
    fn GetDC(hWnd: HWND) -> HDC;
    fn ReleaseDC(hWnd: HWND, hDC: HDC) -> i32;
    fn GetWindowRect(hWnd: HWND, rect: *mut RECT) -> BOOL;
    fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    fn SetCapture(hWnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn TrackMouseEvent(lpEventTrack: *mut TRACKMOUSEEVENT) -> BOOL;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    fn CreatePopupMenu() -> HMENU;
    fn DestroyMenu(hMenu: HMENU) -> BOOL;
    fn AppendMenuW(hMenu: HMENU, uFlags: UINT, uIDNewItem: usize, lpNewItem: *const u16) -> BOOL;
    fn TrackPopupMenu(
        hMenu: HMENU,
        uFlags: UINT,
        x: i32,
        y: i32,
        nReserved: i32,
        hWnd: HWND,
        prcRect: *const RECT,
    ) -> BOOL;
    fn MonitorFromPoint(pt: POINT, dwFlags: DWORD) -> HMONITOR;
    fn GetMonitorInfoW(hMonitor: HMONITOR, lpmi: *mut MONITORINFO) -> BOOL;
    fn SystemParametersInfoW(
        uiAction: UINT,
        uiParam: UINT,
        pvParam: *mut c_void,
        fWinIni: UINT,
    ) -> BOOL;
    fn CreateIconIndirect(piconinfo: *const ICONINFO) -> HICON;
    fn DestroyIcon(hIcon: HICON) -> BOOL;
    fn MessageBoxW(hWnd: HWND, lpText: *const u16, lpCaption: *const u16, uType: UINT) -> i32;
    fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    fn GetLastInputInfo(plii: *mut LASTINPUTINFO) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: UINT,
        ppvBits: *mut *mut c_void,
        hSection: HANDLE,
        offset: DWORD,
    ) -> HBITMAP;
    fn CreateBitmap(
        nWidth: i32,
        nHeight: i32,
        nPlanes: UINT,
        nBitCount: UINT,
        lpBits: *const c_void,
    ) -> HBITMAP;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(dwMessage: DWORD, lpData: *const NOTIFYICONDATAW) -> BOOL;
}

#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> BOOL;
}

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSRegisterSessionNotification(hWnd: HWND, dwFlags: DWORD) -> BOOL;
    fn WTSUnRegisterSessionNotification(hWnd: HWND) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    fn GetCurrentProcess() -> HANDLE;
    fn GetTickCount() -> DWORD;
    fn GetProcessTimes(
        hProcess: HANDLE,
        lpCreationTime: *mut FILETIME,
        lpExitTime: *mut FILETIME,
        lpKernelTime: *mut FILETIME,
        lpUserTime: *mut FILETIME,
    ) -> BOOL;
    fn AttachConsole(dwProcessId: DWORD) -> BOOL;
    fn CreatePipe(
        hReadPipe: *mut HANDLE,
        hWritePipe: *mut HANDLE,
        lpPipeAttributes: *const SECURITY_ATTRIBUTES,
        nSize: DWORD,
    ) -> BOOL;
    fn SetHandleInformation(hObject: HANDLE, dwMask: DWORD, dwFlags: DWORD) -> BOOL;
    fn CreateProcessW(
        lpApplicationName: *const u16,
        lpCommandLine: *mut u16,
        lpProcessAttributes: *const SECURITY_ATTRIBUTES,
        lpThreadAttributes: *const SECURITY_ATTRIBUTES,
        bInheritHandles: BOOL,
        dwCreationFlags: DWORD,
        lpEnvironment: *mut c_void,
        lpCurrentDirectory: *const u16,
        lpStartupInfo: *const STARTUPINFOW,
        lpProcessInformation: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: DWORD) -> DWORD;
    fn GetExitCodeProcess(hProcess: HANDLE, lpExitCode: *mut DWORD) -> BOOL;
    fn ReadFile(
        hFile: HANDLE,
        lpBuffer: *mut u8,
        nNumberOfBytesToRead: DWORD,
        lpNumberOfBytesRead: *mut DWORD,
        lpOverlapped: *mut c_void,
    ) -> BOOL;
    fn CloseHandle(hObject: HANDLE) -> BOOL;
    fn K32GetProcessMemoryInfo(
        Process: HANDLE,
        ppsmemCounters: *mut PROCESS_MEMORY_COUNTERS_EX,
        cb: DWORD,
    ) -> BOOL;
}

const GWLP_USERDATA: i32 = -21;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn show_error_dialog(title: &str, msg: &str) {
    let wt = to_wide(title);
    let wm = to_wide(msg);
    unsafe {
        MessageBoxW(null_mut(), wm.as_ptr(), wt.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

/// Returns `(working_set_mb, private_commit_mb)` using Win32 K32GetProcessMemoryInfo.
pub fn query_process_memory_mb() -> (f64, f64) {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            let ws = (pmc.WorkingSetSize as f64) / (1024.0 * 1024.0);
            let priv_mb = (pmc.PrivateUsage as f64) / (1024.0 * 1024.0);
            (ws, priv_mb)
        } else {
            (0.0, 0.0)
        }
    }
}

fn query_user_idle_secs() -> u32 {
    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as DWORD,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii) != 0 {
            GetTickCount().wrapping_sub(lii.dwTime) / 1000
        } else {
            0
        }
    }
}

fn query_process_cpu_100ns() -> u64 {
    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        ) != 0
        {
            let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
            let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
            k.saturating_add(u)
        } else {
            0
        }
    }
}

fn pick_image_file(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let mut file_buf = [0u16; 1024];
        let filter: Vec<u16> = "宠物图片 (*.png;*.jpg;*.jpeg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0所有文件 (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("选择宠物照片或立绘（支持带背景照片或透明 PNG）");
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as DWORD;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as DWORD;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) != 0 {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                return Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])));
            }
        }
        None
    }
}

fn run_import_subprocess(
    script: &Path,
    image: &Path,
    pets_root: &Path,
) -> Result<(String, String), String> {
    let cmd_str = format!(
        "python -B -X utf8 \"{}\" --image \"{}\" --out-root \"{}\"",
        script.display(),
        image.display(),
        pets_root.display()
    );
    let mut cmd_wide = to_wide(&cmd_str);

    unsafe {
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as DWORD,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 1,
        };
        let mut read_pipe: HANDLE = null_mut();
        let mut write_pipe: HANDLE = null_mut();
        if CreatePipe(&mut read_pipe, &mut write_pipe, &sa, 0) == 0 {
            return Err("无法创建导入管道".into());
        }
        SetHandleInformation(read_pipe, HANDLE_FLAG_INHERIT, 0);

        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as DWORD;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = write_pipe;
        si.hStdError = write_pipe;
        let mut pi = PROCESS_INFORMATION::default();

        let ok = CreateProcessW(
            null(),
            cmd_wide.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_NO_WINDOW,
            null_mut(),
            null(),
            &si,
            &mut pi,
        );
        CloseHandle(write_pipe);

        if ok == 0 {
            CloseHandle(read_pipe);
            return Err(
                "无法启动 Python 导入流水线（请确认本机已安装 python 与 pillow/numpy）".into(),
            );
        }

        let mut output_bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut n_read: DWORD = 0;
            let r = ReadFile(
                read_pipe,
                chunk.as_mut_ptr(),
                chunk.len() as DWORD,
                &mut n_read,
                null_mut(),
            );
            if r == 0 || n_read == 0 {
                break;
            }
            output_bytes.extend_from_slice(&chunk[..n_read as usize]);
        }
        CloseHandle(read_pipe);
        WaitForSingleObject(pi.hProcess, INFINITE);
        let mut exit_code: DWORD = 1;
        GetExitCodeProcess(pi.hProcess, &mut exit_code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);

        let stdout = String::from_utf8_lossy(&output_bytes).trim().to_string();
        if exit_code != 0 {
            return Err(format!("导入图片失败：\n{stdout}"));
        }

        // Parse pet_id & display_name from JSON response
        let pet_id = extract_json_str(&stdout, "pet_id")
            .ok_or_else(|| format!("未从导入输出解析到 pet_id：\n{stdout}"))?;
        let display_name =
            extract_json_str(&stdout, "display_name").unwrap_or_else(|| pet_id.clone());
        Ok((pet_id, display_name))
    }
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    let stripped = val.strip_prefix('"')?;
    let end = stripped.find('"')?;
    Some(stripped[..end].to_string())
}

fn primary_work_area() -> WorkRect {
    unsafe {
        let mut r = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0) != 0 {
            WorkRect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        } else {
            WorkRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    }
}

fn monitor_work_area_at(x: i32, y: i32) -> WorkRect {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as DWORD;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            WorkRect {
                left: mi.rcWork.left,
                top: mi.rcWork.top,
                right: mi.rcWork.right,
                bottom: mi.rcWork.bottom,
            }
        } else {
            primary_work_area()
        }
    }
}

struct DibSurface {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    size: i32,
}

impl DibSurface {
    fn new(size: i32) -> Result<Self, String> {
        unsafe {
            let screen_dc = GetDC(null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(null_mut(), screen_dc);
            if mem_dc.is_null() {
                return Err("CreateCompatibleDC failed".into());
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as DWORD,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD {
                    rgbBlue: 0,
                    rgbGreen: 0,
                    rgbRed: 0,
                    rgbReserved: 0,
                }],
            };

            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                return Err("CreateDIBSection failed".into());
            }
            let old_bitmap = SelectObject(mem_dc, bitmap);
            Ok(Self {
                mem_dc,
                bitmap,
                old_bitmap,
                bits: bits.cast::<u8>(),
                size,
            })
        }
    }

    fn resize(&mut self, new_size: i32) -> Result<(), String> {
        if new_size == self.size {
            return Ok(());
        }
        let next = Self::new(new_size)?;
        *self = next;
        Ok(())
    }

    fn upload_and_present(&self, hwnd: HWND, x: i32, y: i32, premul_bgra: &[u8]) {
        let expected = (self.size as usize) * (self.size as usize) * 4;
        if premul_bgra.len() != expected {
            return;
        }
        unsafe {
            copy_nonoverlapping(premul_bgra.as_ptr(), self.bits, expected);
            let dst_pt = POINT { x, y };
            let win_sz = SIZE {
                cx: self.size,
                cy: self.size,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &dst_pt,
                &win_sz,
                self.mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.old_bitmap);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                DeleteDC(self.mem_dc);
            }
        }
    }
}

fn create_cat_tray_icon(idle: &ImageLayer) -> HICON {
    let icon_s = 32usize;
    let mut bgra = vec![0u8; icon_s * icon_s * 4];
    let src_w = idle.width as usize;
    let src_h = idle.height as usize;

    for iy in 0..icon_s {
        let sy = ((iy * src_h) / icon_s).min(src_h - 1);
        for ix in 0..icon_s {
            let sx = ((ix * src_w) / icon_s).min(src_w - 1);
            let si = (sy * src_w + sx) * 4;
            let di = (iy * icon_s + ix) * 4;
            let a = idle.data[si + 3];
            if a > 0 {
                let af = (a as f32) / 255.0;
                bgra[di] = ((idle.data[si] as f32 / af).min(255.0)) as u8;
                bgra[di + 1] = ((idle.data[si + 1] as f32 / af).min(255.0)) as u8;
                bgra[di + 2] = ((idle.data[si + 2] as f32 / af).min(255.0)) as u8;
            }
            bgra[di + 3] = a;
        }
    }

    unsafe {
        let screen_dc = GetDC(null_mut());
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as DWORD,
                biWidth: icon_s as i32,
                biHeight: -(icon_s as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits: *mut c_void = null_mut();
        let hbm_color = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen_dc);
        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }
        copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
        let mask_bytes = vec![0u8; (icon_s * icon_s) / 8];
        let hbm_mask = CreateBitmap(
            icon_s as i32,
            icon_s as i32,
            1,
            1,
            mask_bytes.as_ptr().cast(),
        );
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color);
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        icon
    }
}

struct TimerProbe {
    start: Instant,
    initial: i32,
    max_move: i32,
    frames: u8,
    ticks: u32,
    correct: bool,
    settled: bool,
}
struct IdlePerfProbe {
    start: Instant,
    target_secs: f32,
    start_cpu_100ns: u64,
    ticks: u32,
    max_ws_mb: f64,
    max_priv_mb: f64,
}
struct AppState {
    assets_root: PathBuf,
    pack: PetPack,
    sim: PetSim,
    life: Life,
    motion: Motion,
    clip_player: ClipPlayer,
    cursor: Option<(i32, i32)>,
    menu_open: bool,
    probe: Option<TimerProbe>,
    idle_perf: Option<IdlePerfProbe>,
    renderer: PetRenderer,
    dib: DibSurface,
    cfg: AppConfig,
    cfg_path: PathBuf,
    tray_icon: HICON,
    tray_added: bool,
    session_locked: bool,
    menu_pets: Vec<PetEntry>,

    lbutton_down: bool,
    dragging: bool,
    press_pt: POINT,
    win_start_x: i32,
    win_start_y: i32,
    prev_drag_x: i32,
    tracking_leave: bool,

    last_tick: Instant,
    current_timer_ms: UINT,
    last_render_ms: f32,
}

impl AppState {
    fn save_cfg(&self) {
        self.cfg.save(&self.cfg_path);
    }

    fn target_fps(&self) -> u32 {
        if self.cfg.paused || self.session_locked || self.menu_open {
            return 0;
        }
        if self.pack.clips.is_some() {
            return 24;
        }
        if self.sim.state == PetState::Sleep || self.life.mood == Mood::Nap {
            return 12;
        }
        if self.life.mood == Mood::Walk {
            return 60;
        }
        if self.life.mood == Mood::Sit
            && self.sim.state == PetState::Idle
            && self.sim.blink_progress == 0.
            && self.sim.squash.abs() < 0.005
            && self.sim.particles.is_empty()
            && self.sim.drag_angle.abs() < 0.005
        {
            return 12;
        }
        self.sim.recommended_fps(false)
    }

    fn animate(&mut self, hwnd: HWND, dt: f32) {
        if self.cfg.paused || self.session_locked || self.menu_open {
            return;
        }
        let size = self.cfg.size_px;
        let can_roam = self.cfg.autonomous
            && !self.lbutton_down
            && self.sim.state == PetState::Idle
            && self.pack.pet_id == "juzi";
        if can_roam {
            let area = monitor_work_area_at(self.cfg.x + size / 2, self.cfg.y + size / 2);
            self.cfg.x = self.life.tick(dt, self.cfg.x, size, area, &mut self.sim);
        } else if self.life.active() {
            self.life.interrupt();
        }
        let mut pt = POINT::default();
        let mut gaze = (0., 0.);
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            if let Some((x, y)) = self.cursor {
                if (x - pt.x).abs() + (y - pt.y).abs() > 3 {
                    self.life.note_mouse();
                }
            }
            self.cursor = Some((pt.x, pt.y));
            let rig = &self.pack.rig;
            let gx = (pt.x - self.cfg.x) as f32 / size as f32 - 0.5 * (rig.eye_l_x + rig.eye_r_x);
            let gy = (pt.y - self.cfg.y) as f32 / size as f32 - 0.5 * (rig.eye_l_y + rig.eye_r_y);
            gaze = (gx.clamp(-1.8, 1.8), gy.clamp(-1.3, 1.3));
        }
        self.life.gaze(&mut self.sim, gaze, can_roam);
        if self.pack.clips.is_some() && self.sim.state == PetState::Idle {
            self.sim.idle_timer = 0.0;
        }
        self.sim.step(dt);
        if let Some(bank) = self.pack.clips.as_ref() {
            let area = monitor_work_area_at(self.cfg.x + size / 2, self.cfg.y + size / 2);
            let user_idle_secs = query_user_idle_secs();
            self.cfg.x = self.clip_player.step_with_idle(
                bank,
                dt,
                self.cfg.autonomous && !self.lbutton_down,
                self.cfg.x,
                size,
                area,
                &self.sim,
                user_idle_secs,
                self.cfg.idle_sleep_secs,
            );
        }
        self.render_and_present(hwnd);
    }

    fn update_timer_cadence(&mut self, hwnd: HWND) {
        let fps = self.target_fps();
        let desired_ms: UINT = match fps {
            0 => 400,
            1..=15 => 83,
            16..=35 => 33,
            _ => 16,
        };
        if desired_ms != self.current_timer_ms {
            self.current_timer_ms = desired_ms;
            unsafe {
                SetTimer(hwnd, TIMER_ANIM_ID, desired_ms, null());
            }
        }
    }

    fn render_and_present(&mut self, hwnd: HWND) {
        let t0 = Instant::now();
        if let Some(bank) = self.pack.clips.as_ref() {
            self.clip_player.render(bank, &mut self.renderer, &self.sim);
        } else {
            self.motion
                .render(&mut self.renderer, &self.pack, &self.sim, &self.life);
        }
        self.dib
            .upload_and_present(hwnd, self.cfg.x, self.cfg.y, &self.renderer.buffer);
        self.last_render_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    fn switch_pet(&mut self, hwnd: HWND, pet_id: &str) -> Result<(), String> {
        let next_pack = PetPack::load_by_id(&self.assets_root, pet_id)?;
        let next_icon = create_cat_tray_icon(&next_pack.idle);
        if self.tray_added && !next_icon.is_null() {
            update_tray_icon(hwnd, next_icon, &next_pack.rig.display_name);
        }
        if !self.tray_icon.is_null() && !next_icon.is_null() {
            unsafe {
                DestroyIcon(self.tray_icon);
            }
            self.tray_icon = next_icon;
        }
        self.life.interrupt();
        self.clip_player.reset();
        self.pack = next_pack;
        self.cfg.active_pet = pet_id.to_string();
        self.sim = PetSim::new();
        self.sim.set_paused(self.cfg.paused);
        self.sim.trigger_pet(1.2);
        self.save_cfg();
        self.render_and_present(hwnd);
        Ok(())
    }

    fn import_pet_flow(&mut self, hwnd: HWND) {
        let Some(picked) = pick_image_file(hwnd) else {
            return;
        };
        let Some(script) = resolve_import_script() else {
            show_error_dialog(
                "LayPaw 导入失败",
                "未找到 tools/pet_pipeline/import_pet.py，请保留完整程序目录或从项目根目录启动。",
            );
            return;
        };
        let pets_root = self.assets_root.join("pets");
        match run_import_subprocess(&script, &picked, &pets_root) {
            Ok((pet_id, display_name)) => {
                if let Err(err) = self.switch_pet(hwnd, &pet_id) {
                    show_error_dialog("LayPaw 加载新宠物失败", &format!("已保留当前宠物。\n{err}"));
                } else {
                    let wt = to_wide("LayPaw 导入成功");
                    let wm = to_wide(&format!(
                        "已将「{display_name}」生成为活体 2.5D 桌宠并切换上线！"
                    ));
                    unsafe {
                        MessageBoxW(hwnd, wm.as_ptr(), wt.as_ptr(), MB_OK | MB_ICONINFORMATION);
                    }
                }
            }
            Err(err) => {
                show_error_dialog("LayPaw 导入失败（已保留当前宠物）", &err);
            }
        }
    }

    fn set_size(&mut self, hwnd: HWND, new_size: i32) {
        let clamped = AppConfig::clamp_size(new_size);
        if clamped == self.cfg.size_px {
            return;
        }
        let old_cx = self.cfg.x + self.cfg.size_px / 2;
        let old_bot = self.cfg.y + self.cfg.size_px;
        self.cfg.size_px = clamped;
        let work = monitor_work_area_at(old_cx, old_bot);
        let (nx, ny) = clamp_to_work_area(old_cx - clamped / 2, old_bot - clamped, clamped, work);
        self.cfg.x = nx;
        self.cfg.y = ny;

        self.renderer.resize(clamped);
        let _ = self.dib.resize(clamped);
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                self.cfg.x,
                self.cfg.y,
                clamped,
                clamped,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.render_and_present(hwnd);
        self.save_cfg();
    }

    fn toggle_topmost(&mut self, hwnd: HWND) {
        self.cfg.always_on_top = !self.cfg.always_on_top;
        let insert_after = if self.cfg.always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.save_cfg();
    }

    fn dock_to_corner(&mut self, hwnd: HWND) {
        let work = monitor_work_area_at(
            self.cfg.x + self.cfg.size_px / 2,
            self.cfg.y + self.cfg.size_px / 2,
        );
        let (dx, dy) = default_dock_position(self.cfg.size_px, work);
        self.cfg.x = dx;
        self.cfg.y = dy;
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                dx,
                dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.render_and_present(hwnd);
        self.save_cfg();
    }

    fn show_context_menu(&mut self, hwnd: HWND) {
        self.menu_pets = list_pet_entries(&self.assets_root);
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let add = |target: HMENU, id: usize, text: &str, checked: bool| {
                let w = to_wide(text);
                let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
                AppendMenuW(target, flags, id, w.as_ptr());
            };

            if self.pack.pet_id == "juzi" || self.pack.clips.is_some() {
                add(menu, CMD_AUTO, "自主活动", self.cfg.autonomous);
            }
            add(
                menu,
                CMD_PET,
                &format!("摸摸 {}", self.pack.rig.display_name),
                false,
            );
            if self.pack.clips.is_none() {
                let letter_txt = if self.sim.state == crate::physics::PetState::Letter {
                    "收起信封"
                } else {
                    "叼起信封"
                };
                add(
                    menu,
                    CMD_LETTER,
                    letter_txt,
                    self.sim.state == crate::physics::PetState::Letter,
                );
            }
            let sleep_txt = if self.sim.state == crate::physics::PetState::Sleep {
                "唤醒宠物"
            } else {
                "打个盹"
            };
            add(
                menu,
                CMD_SLEEP,
                sleep_txt,
                self.sim.state == crate::physics::PetState::Sleep,
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());

            add(menu, CMD_IMPORT_PET, "导入我的宠物图片…", false);
            let sub = CreatePopupMenu();
            if !sub.is_null() {
                for (i, entry) in self.menu_pets.iter().enumerate() {
                    let is_cur = entry.pet_id == self.pack.pet_id;
                    add(sub, CMD_SWITCH_BASE + i, &entry.display_name, is_cur);
                }
                let sub_label = to_wide("切换宠物");
                AppendMenuW(menu, MF_POPUP, sub as usize, sub_label.as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());

            add(
                menu,
                CMD_SIZE_192,
                "尺寸：192px（轻巧）",
                self.cfg.size_px == 192,
            );
            add(
                menu,
                CMD_SIZE_256,
                "尺寸：256px（小号）",
                self.cfg.size_px == 256,
            );
            add(
                menu,
                CMD_SIZE_320,
                "尺寸：320px（标准）",
                self.cfg.size_px == 320,
            );
            add(
                menu,
                CMD_SIZE_384,
                "尺寸：384px（默认大号）",
                self.cfg.size_px == 384,
            );
            add(
                menu,
                CMD_SIZE_448,
                "尺寸：448px（加大）",
                self.cfg.size_px == 448,
            );
            add(
                menu,
                CMD_SIZE_512,
                "尺寸：512px（超大桌面）",
                self.cfg.size_px == 512,
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());

            add(menu, CMD_TOPMOST, "置顶显示", self.cfg.always_on_top);
            add(menu, CMD_DOCK_CORNER, "停靠到任务栏上方", false);
            let pause_txt = if self.cfg.paused {
                "继续动画"
            } else {
                "暂停动画"
            };
            add(menu, CMD_PAUSE, pause_txt, self.cfg.paused);
            add(menu, CMD_STATS, "查看运行资源", false);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(menu, CMD_EXIT, "退出 LayPaw", false);

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            self.menu_open = true;
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                hwnd,
                null(),
            );
            self.menu_open = false;
            self.last_tick = Instant::now();
            self.update_timer_cadence(hwnd);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if cmd != 0 {
                self.handle_command(hwnd, cmd as usize);
            }
        }
    }

    fn handle_command(&mut self, hwnd: HWND, cmd: usize) {
        if cmd >= CMD_SWITCH_BASE && cmd < CMD_SWITCH_BASE + self.menu_pets.len() {
            let target_id = self.menu_pets[cmd - CMD_SWITCH_BASE].pet_id.clone();
            if let Err(err) = self.switch_pet(hwnd, &target_id) {
                show_error_dialog("LayPaw 切换宠物失败", &err);
            }
            self.update_timer_cadence(hwnd);
            return;
        }

        if self.cfg.paused && matches!(cmd, CMD_PET | CMD_SLEEP | CMD_LETTER) {
            return;
        }
        if matches!(
            cmd,
            CMD_AUTO
                | CMD_DOCK_CORNER
                | CMD_SLEEP
                | CMD_PET
                | CMD_LETTER
                | CMD_SIZE_192
                | CMD_SIZE_256
                | CMD_SIZE_320
                | CMD_SIZE_384
                | CMD_SIZE_448
                | CMD_SIZE_512
        ) {
            self.life.interrupt();
        }
        match cmd {
            CMD_AUTO => {
                self.cfg.autonomous = !self.cfg.autonomous;
                if self.cfg.autonomous {
                    self.life = Life::new(self.sim.time.to_bits().wrapping_add(173));
                }
                self.render_and_present(hwnd);
                self.save_cfg();
            }
            CMD_PET => {
                if let Some(bank) = self.pack.clips.as_ref() {
                    self.sim.trigger_click_reaction(3.2);
                    self.clip_player.on_click(bank);
                } else {
                    self.sim.trigger_pet(2.4);
                }
                self.render_and_present(hwnd);
            }
            CMD_LETTER => {
                self.sim.toggle_letter();
                self.render_and_present(hwnd);
            }
            CMD_SLEEP => {
                self.sim.toggle_sleep();
                self.render_and_present(hwnd);
            }
            CMD_IMPORT_PET => {
                self.import_pet_flow(hwnd);
            }
            CMD_SIZE_192 => self.set_size(hwnd, 192),
            CMD_SIZE_256 => self.set_size(hwnd, 256),
            CMD_SIZE_320 => self.set_size(hwnd, 320),
            CMD_SIZE_384 => self.set_size(hwnd, 384),
            CMD_SIZE_448 => self.set_size(hwnd, 448),
            CMD_SIZE_512 => self.set_size(hwnd, 512),
            CMD_TOPMOST => self.toggle_topmost(hwnd),
            CMD_DOCK_CORNER => self.dock_to_corner(hwnd),
            CMD_PAUSE => {
                self.cfg.paused = !self.cfg.paused;
                self.last_tick = Instant::now();
                if !self.cfg.paused && self.sim.state == PetState::Paused {
                    self.sim.set_paused(false);
                }
                self.save_cfg();
                self.render_and_present(hwnd);
            }
            CMD_STATS => {
                let (ws_mb, priv_mb) = query_process_memory_mb();
                let fps = self.target_fps();
                let txt = format!(
                    "LayPaw 活体 2.5D 桌宠（原生版）\n\n\
                    当前宠物：{} ({})\n\
                    当前尺寸：{}×{} px\n\
                    目标帧率：{} FPS\n\
                    单帧渲染耗时：{:.2} ms\n\
                    工作集内存：{:.1} MB\n\
                    专用提交内存：{:.1} MB",
                    self.pack.rig.display_name,
                    self.pack.pet_id,
                    self.cfg.size_px,
                    self.cfg.size_px,
                    fps,
                    self.last_render_ms,
                    ws_mb,
                    priv_mb
                );
                let wt = to_wide("LayPaw 运行状态");
                let wm = to_wide(&txt);
                unsafe {
                    MessageBoxW(hwnd, wm.as_ptr(), wt.as_ptr(), MB_OK | MB_ICONINFORMATION);
                }
            }
            CMD_EXIT => unsafe {
                DestroyWindow(hwnd);
            },
            _ => {}
        }
        self.update_timer_cadence(hwnd);
    }
}

fn fill_tray_nid(hwnd: HWND, icon: HICON, display_name: &str) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = icon;
    let tip = format!("LayPaw · {}（右键导入/切换/菜单）", display_name);
    for (i, code) in tip.encode_utf16().take(127).enumerate() {
        nid.szTip[i] = code;
    }
    nid
}

fn add_tray_icon(hwnd: HWND, icon: HICON, display_name: &str) -> bool {
    let nid = fill_tray_nid(hwnd, icon, display_name);
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 }
}

fn update_tray_icon(hwnd: HWND, icon: HICON, display_name: &str) {
    let nid = fill_tray_nid(hwnd, icon, display_name);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_NCHITTEST => {
            let sx = (lparam as i32) & 0xFFFF;
            let sx = (sx << 16) >> 16;
            let sy = ((lparam as i32) >> 16) & 0xFFFF;
            let sy = (sy << 16) >> 16;
            let lx = sx - state.cfg.x;
            let ly = sy - state.cfg.y;
            if state.renderer.alpha_at(lx, ly) >= 18 {
                HTCLIENT
            } else {
                HTTRANSPARENT
            }
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            if !state.cfg.paused {
                state.life.interrupt();
            }
            state.lbutton_down = true;
            state.dragging = false;
            state.press_pt = pt;
            state.win_start_x = state.cfg.x;
            state.win_start_y = state.cfg.y;
            state.prev_drag_x = pt.x;
            SetCapture(hwnd);
            0
        }
        WM_LBUTTONDBLCLK => {
            state.lbutton_down = false;
            state.dragging = false;
            ReleaseCapture();
            if !state.cfg.paused {
                state.life.interrupt();
                if let Some(bank) = state.pack.clips.as_ref() {
                    let area = monitor_work_area_at(
                        state.cfg.x + state.cfg.size_px / 2,
                        state.cfg.y + state.cfg.size_px / 2,
                    );
                    state.sim.trigger_click_reaction(2.4);
                    state
                        .clip_player
                        .on_double_click(bank, state.cfg.x, state.cfg.size_px, area);
                } else {
                    state.sim.toggle_letter();
                }
            }
            state.render_and_present(hwnd);
            state.update_timer_cadence(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as DWORD,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme) != 0 {
                    state.tracking_leave = true;
                }
            }
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            if state.lbutton_down {
                let dx = pt.x - state.press_pt.x;
                let dy = pt.y - state.press_pt.y;
                if !state.dragging && (dx.abs() + dy.abs() > 5) {
                    state.dragging = true;
                    state.life.interrupt();
                    state.sim.begin_drag();
                }
                if state.dragging {
                    let work = monitor_work_area_at(pt.x, pt.y);
                    let (nx, ny) = clamp_to_work_area(
                        state.win_start_x + dx,
                        state.win_start_y + dy,
                        state.cfg.size_px,
                        work,
                    );
                    state.cfg.x = nx;
                    state.cfg.y = ny;
                    state.sim.on_drag_delta(pt.x - state.prev_drag_x);
                    state.prev_drag_x = pt.x;
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            } else {
                let lx = (pt.x - state.cfg.x) as f32 / (state.cfg.size_px as f32);
                let ly = (pt.y - state.cfg.y) as f32 / (state.cfg.size_px as f32);
                if !state.life.active() && !state.cfg.paused {
                    state.sim.on_hover_move(lx, ly);
                } else {
                    state.sim.clear_hover();
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            state.sim.clear_hover();
            0
        }
        WM_LBUTTONUP => {
            if state.lbutton_down {
                state.lbutton_down = false;
                ReleaseCapture();
                if state.dragging {
                    state.dragging = false;
                    state.sim.end_drag();
                    state.cfg.has_saved_pos = true;
                    state.save_cfg();
                } else {
                    if !state.cfg.paused {
                        if let Some(bank) = state.pack.clips.as_ref() {
                            state.sim.trigger_click_reaction(3.2);
                            state.clip_player.on_click(bank);
                        } else {
                            state.sim.trigger_pet(2.2);
                        }
                    }
                }
                state.render_and_present(hwnd);
                state.update_timer_cadence(hwnd);
            }
            0
        }
        WM_RBUTTONUP => {
            state.show_context_menu(hwnd);
            0
        }
        WM_APP_TRAY => {
            let sub_msg = (lparam as u32) & 0xFFFF;
            if sub_msg == WM_RBUTTONUP {
                state.show_context_menu(hwnd);
            } else if sub_msg == WM_LBUTTONDBLCLK && !state.cfg.paused {
                state.life.interrupt();
                if let Some(bank) = state.pack.clips.as_ref() {
                    state.sim.trigger_click_reaction(3.2);
                    state.clip_player.on_click(bank);
                } else {
                    state.sim.trigger_pet(2.0);
                }
                state.render_and_present(hwnd);
            }
            0
        }
        WM_COMMAND => {
            state.handle_command(hwnd, wparam & 0xFFFF);
            0
        }
        WM_TIMER => {
            if wparam == TIMER_ANIM_ID {
                if let Some(perf) = state.idle_perf.as_ref() {
                    if perf.start.elapsed().as_secs_f32() >= perf.target_secs {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        return 0;
                    }
                }
            }
            if wparam == TIMER_ANIM_ID && !state.session_locked {
                let now = Instant::now();
                let dt = (now - state.last_tick).as_secs_f32().min(0.125);
                state.last_tick = now;
                state.animate(hwnd, dt);
                if let Some(test) = state.probe.as_mut() {
                    let mut r: RECT = zeroed();
                    test.correct &= GetWindowRect(hwnd, &mut r) != 0
                        && r.left == state.cfg.x
                        && r.top == state.cfg.y;
                    test.max_move = test.max_move.max((r.left - test.initial).abs());
                    test.ticks += 1;
                    if state.life.mood == Mood::Walk {
                        test.frames |= 1 << ((state.life.phase * 8.) as u8 % 8);
                    } else if test.max_move > 0 && state.life.mood == Mood::Sit {
                        test.settled = true;
                    }
                    if test.start.elapsed().as_secs_f32() >= 6.0 {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
                if let Some(perf) = state.idle_perf.as_mut() {
                    perf.ticks += 1;
                    if perf.ticks % 24 == 0 || perf.ticks == 1 {
                        let (ws, prv) = query_process_memory_mb();
                        perf.max_ws_mb = perf.max_ws_mb.max(ws);
                        perf.max_priv_mb = perf.max_priv_mb.max(prv);
                    }
                    if perf.start.elapsed().as_secs_f32() >= perf.target_secs {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
                state.update_timer_cadence(hwnd);
            }
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            state.life.interrupt();
            let work = monitor_work_area_at(
                state.cfg.x + state.cfg.size_px / 2,
                state.cfg.y + state.cfg.size_px / 2,
            );
            let (cx, cy) = clamp_to_work_area(state.cfg.x, state.cfg.y, state.cfg.size_px, work);
            if cx != state.cfg.x || cy != state.cfg.y {
                state.cfg.x = cx;
                state.cfg.y = cy;
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    cx,
                    cy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            0
        }
        WM_WTSSESSION_CHANGE => {
            if wparam == WTS_SESSION_LOCK {
                state.session_locked = true;
                state.update_timer_cadence(hwnd);
            } else if wparam == WTS_SESSION_UNLOCK {
                state.session_locked = false;
                state.last_tick = Instant::now();
                state.update_timer_cadence(hwnd);
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_ANIM_ID);
            WTSUnRegisterSessionNotification(hwnd);
            if state.tray_added {
                remove_tray_icon(hwnd);
                state.tray_added = false;
            }
            if !state.tray_icon.is_null() {
                DestroyIcon(state.tray_icon);
                state.tray_icon = null_mut();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_pet_window(
    assets_root: PathBuf,
    pack: PetPack,
    cfg: AppConfig,
    cfg_path: PathBuf,
    smoke_test: bool,
    test_clock: bool,
    idle_perf_secs: Option<f32>,
) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let h_instance = GetModuleHandleW(null());
        let cls_name = to_wide("LayPawDesktopPetWindow");
        let win_title = to_wide("LayPaw");

        let cursor_hand = LoadCursorW(null_mut(), IDC_HAND);
        let tray_icon = create_cat_tray_icon(&pack.idle);

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as UINT,
            style: CS_DBLCLKS,
            lpfnWndProc: wnd_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: h_instance,
            hIcon: tray_icon,
            hCursor: cursor_hand,
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: tray_icon,
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("RegisterClassExW failed".into());
        }

        let mut cfg = cfg;
        let work = if cfg.has_saved_pos {
            monitor_work_area_at(cfg.x + cfg.size_px / 2, cfg.y + cfg.size_px / 2)
        } else {
            primary_work_area()
        };
        if !cfg.has_saved_pos {
            let (dx, dy) = default_dock_position(cfg.size_px, work);
            cfg.x = dx;
            cfg.y = dy;
        } else {
            let (cx, cy) = clamp_to_work_area(cfg.x, cfg.y, cfg.size_px, work);
            cfg.x = cx;
            cfg.y = cy;
        }

        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos();
        let mut life = Life::new(seed);
        if test_clock {
            life.force_walk_soon();
        }
        let clip_player = ClipPlayer::new(seed ^ 0x9E37_79B9);
        let motion = Motion::load()?;
        if smoke_test || test_clock {
            cfg.paused = false;
            cfg.autonomous = true;
        }
        let mut sim = PetSim::new();
        sim.set_paused(cfg.paused);
        let renderer = PetRenderer::new(cfg.size_px);
        let dib = DibSurface::new(cfg.size_px)?;

        let ex_style =
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | if cfg.always_on_top { WS_EX_TOPMOST } else { 0 };
        let hwnd = CreateWindowExW(
            ex_style,
            cls_name.as_ptr(),
            win_title.as_ptr(),
            WS_POPUP,
            cfg.x,
            cfg.y,
            cfg.size_px,
            cfg.size_px,
            null_mut(),
            null_mut(),
            h_instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".into());
        }

        let tray_label = pack.rig.display_name.clone();
        let mut state = Box::new(AppState {
            assets_root,
            pack,
            sim,
            motion,
            clip_player,
            life,
            menu_open: false,
            cursor: None,
            probe: test_clock.then(|| TimerProbe {
                start: Instant::now(),
                initial: cfg.x,
                max_move: 0,
                frames: 0,
                ticks: 0,
                correct: true,
                settled: false,
            }),
            idle_perf: idle_perf_secs.map(|target_secs| IdlePerfProbe {
                start: Instant::now(),
                target_secs,
                start_cpu_100ns: query_process_cpu_100ns(),
                ticks: 0,
                max_ws_mb: 0.0,
                max_priv_mb: 0.0,
            }),
            renderer,
            dib,
            cfg,
            cfg_path,
            tray_icon,
            tray_added: false,
            session_locked: false,
            menu_pets: Vec::new(),
            lbutton_down: false,
            dragging: false,
            press_pt: POINT::default(),
            win_start_x: 0,
            win_start_y: 0,
            prev_drag_x: 0,
            tracking_leave: false,
            last_tick: Instant::now(),
            current_timer_ms: 0,
            last_render_ms: 0.0,
        });

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state as *mut AppState) as isize);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        state.tray_added = add_tray_icon(hwnd, state.tray_icon, &tray_label);
        state.render_and_present(hwnd);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        if smoke_test {
            for i in 0..120 {
                state.animate(hwnd, 1. / 24.);
                if i == 66 {
                    let before = state.cfg.x;
                    state.cfg.paused = true;
                    state.animate(hwnd, 0.1);
                    state.cfg.paused = false;
                    state.session_locked = true;
                    state.animate(hwnd, 0.1);
                    state.session_locked = false;
                    if state.cfg.x != before {
                        return Err("pause failed".into());
                    }
                }
            }
            let (ws_mb, priv_mb) = query_process_memory_mb();
            println!(
                "SMOKE_TEST_OK pet={} size={}x{} tray_added={} last_render_ms={:.3} working_set_mb={:.2} private_mb={:.2}",
                state.pack.pet_id,
                state.cfg.size_px,
                state.cfg.size_px,
                state.tray_added,
                state.last_render_ms,
                ws_mb,
                priv_mb
            );
            DestroyWindow(hwnd);
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return Ok(());
        }

        state.update_timer_cadence(hwnd);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(test) = state.probe {
            println!("WM_TIMER_TEST elapsed={:.2} ticks={} travel_px={} frames={} actual_window_ok={} settled={}",test.start.elapsed().as_secs_f32(),test.ticks,test.max_move,test.frames.count_ones(),test.correct,test.settled);
            if test.max_move < state.cfg.size_px / 2
                || !test.correct
                || !test.settled
                || test.frames != 255
            {
                return Err("Timer test failed".into());
            }
        }
        if let Some(perf) = state.idle_perf {
            let elapsed = perf.start.elapsed().as_secs_f64().max(0.001);
            let cpu_secs =
                query_process_cpu_100ns().saturating_sub(perf.start_cpu_100ns) as f64 / 10_000_000.0;
            let cpu_1core_pct = 100.0 * cpu_secs / elapsed;
            let cores = std::thread::available_parallelism()
                .map(|n| n.get() as f64)
                .unwrap_or(1.0);
            let cpu_system_pct = cpu_1core_pct / cores;
            let (ws_mb, priv_mb) = query_process_memory_mb();
            println!(
                "IDLE_PERF_TEST_OK pet={} elapsed_s={:.2} ticks={} cpu_1core_pct={:.3} cpu_system_pct={:.3} ws_mb={:.2} peak_ws_mb={:.2} priv_mb={:.2} peak_priv_mb={:.2}",
                state.pack.pet_id,
                elapsed,
                perf.ticks,
                cpu_1core_pct,
                cpu_system_pct,
                ws_mb,
                perf.max_ws_mb.max(ws_mb),
                priv_mb,
                perf.max_priv_mb.max(priv_mb),
            );
        }
        Ok(())
    }
}

pub fn run_desktop_app(
    assets_root: PathBuf,
    pack: PetPack,
    cfg: AppConfig,
    cfg_path: PathBuf,
) -> Result<(), String> {
    create_pet_window(assets_root, pack, cfg, cfg_path, false, false, None)
}

pub fn run_smoke_test(
    assets_root: PathBuf,
    pack: PetPack,
    cfg: AppConfig,
    cfg_path: PathBuf,
) -> Result<(), String> {
    create_pet_window(assets_root, pack, cfg, cfg_path, true, false, None)
}

pub fn test_timer(
    root: PathBuf,
    pack: PetPack,
    cfg: AppConfig,
    path: PathBuf,
) -> Result<(), String> {
    create_pet_window(root, pack, cfg, path, false, true, None)
}

pub fn run_idle_perf_test(
    root: PathBuf,
    pack: PetPack,
    mut cfg: AppConfig,
    path: PathBuf,
    secs: f32,
) -> Result<(), String> {
    cfg.paused = false;
    cfg.autonomous = false;
    create_pet_window(root, pack, cfg, path, false, false, Some(secs.clamp(0.5, 3600.0)))
}
