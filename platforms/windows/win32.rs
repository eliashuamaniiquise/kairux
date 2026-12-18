// WinUser.h / WinGDI.h / LibLoaderAPI.h / Imm.h ABI
// declarations (WIN-01). Signatures follow the official
// Microsoft documentation for each function.
use std::ffi::c_void;

pub(super) type Hwnd = *mut c_void;
pub(super) type Hdc = *mut c_void;
pub(super) type Instance = *mut c_void;
pub(super) type WParam = usize;
pub(super) type LParam = isize;
type WindowProc = unsafe extern "system" fn(Hwnd, u32, WParam, LParam) -> isize;

pub(super) const WM_DESTROY: u32 = 0x0002;
pub(super) const WM_SIZE: u32 = 0x0005;
/// `WM_SIZE` wParam values (WinUser.h).
pub(super) const SIZE_RESTORED: usize = 0;
pub(super) const SIZE_MINIMIZED: usize = 1;
pub(super) const SIZE_MAXIMIZED: usize = 2;
/// `WM_DPICHANGED`: lParam points to a suggested RECT.
pub(super) const WM_DPICHANGED: u32 = 0x02e0;
pub(super) const WM_SETFOCUS: u32 = 0x0007;
pub(super) const WM_KILLFOCUS: u32 = 0x0008;
pub(super) const WM_PAINT: u32 = 0x000f;
pub(super) const WM_NCDESTROY: u32 = 0x0082;
pub(super) const WM_KEYDOWN: u32 = 0x0100;
pub(super) const WM_KEYUP: u32 = 0x0101;
pub(super) const WM_CHAR: u32 = 0x0102;
pub(super) const WM_DEADCHAR: u32 = 0x0103;
pub(super) const WM_SYSKEYDOWN: u32 = 0x0104;
pub(super) const WM_SYSKEYUP: u32 = 0x0105;
pub(super) const WM_SYSCHAR: u32 = 0x0106;
pub(super) const WM_UNICHAR: u32 = 0x0109;
pub(super) const WM_IME_STARTCOMPOSITION: u32 = 0x010d;
pub(super) const WM_IME_ENDCOMPOSITION: u32 = 0x010e;
pub(super) const WM_IME_COMPOSITION: u32 = 0x010f;
pub(super) const WM_LBUTTONDOWN: u32 = 0x0201;
pub(super) const WM_LBUTTONUP: u32 = 0x0202;
/// Mouse wheel: wParam high word is the signed delta
/// (multiples of 120 per notch); lParam packs the pointer
/// position in SCREEN coordinates.
pub(super) const WM_MOUSEWHEEL: u32 = 0x020a;
pub(super) const WM_MOUSEHWHEEL: u32 = 0x020e;
/// `WM_IME_COMPOSITION` lParam bit: a committed result
/// string is available via `ImmGetCompositionStringW`.
pub(super) const GCS_RESULTSTR: isize = 0x0800;
pub(super) const CF_UNICODETEXT: u32 = 13;
pub(super) const GMEM_MOVEABLE: u32 = 0x0002;
pub(super) const WS_CAPTION: u32 = 0x00c0_0000;
pub(super) const WS_SYSMENU: u32 = 0x0008_0000;
pub(super) const WS_MINIMIZEBOX: u32 = 0x0002_0000;
/// Resizable frame + maximize box (KCP.01B): without
/// WS_THICKFRAME the OS never offers interactive resizing
/// regardless of WM_SIZE handling.
pub(super) const WS_THICKFRAME: u32 = 0x0004_0000;
pub(super) const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
/// SetWindowPos flags used to apply a WM_DPICHANGED
/// suggested rectangle without disturbing z-order/focus.
pub(super) const SWP_NOZORDER: u32 = 0x0004;
pub(super) const SWP_NOACTIVATE: u32 = 0x0010;
pub(super) const CW_USEDEFAULT: i32 = i32::MIN;
pub(super) const SW_SHOW: i32 = 5;
pub(super) const IDC_ARROW: usize = 32512;
pub(super) const DIB_RGB_COLORS: u32 = 0;
pub(super) const BI_RGB: u32 = 0;
pub(super) const SRCCOPY: u32 = 0x00cc_0020;

#[repr(C)]
#[derive(Default)]
pub(super) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Message {
    pub hwnd: Hwnd,
    pub message: u32,
    pub wparam: WParam,
    pub lparam: LParam,
    time: u32,
    point: Point,
    private: u32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct PaintStruct {
    hdc: Hdc,
    erase: i32,
    rect: Rect,
    restore: i32,
    incremental_update: i32,
    reserved: [u8; 32],
}

#[repr(C)]
pub(super) struct WindowClass {
    pub style: u32,
    pub proc: Option<WindowProc>,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: Instance,
    pub icon: *mut c_void,
    pub cursor: *mut c_void,
    pub background: *mut c_void,
    pub menu_name: *const u16,
    pub class_name: *const u16,
}

#[repr(C)]
pub(super) struct BitmapHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pixels_per_meter: i32,
    pub y_pixels_per_meter: i32,
    pub colors_used: u32,
    pub colors_important: u32,
}

#[repr(C)]
pub(super) struct BitmapInfo {
    pub header: BitmapHeader,
    pub colors: [u8; 4],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn GetModuleHandleW(name: *const u16) -> Instance;
    pub(super) fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    pub(super) fn GlobalFree(handle: *mut c_void) -> *mut c_void;
    pub(super) fn GlobalLock(handle: *mut c_void) -> *mut c_void;
    pub(super) fn GlobalUnlock(handle: *mut c_void) -> i32;
    pub(super) fn GlobalSize(handle: *mut c_void) -> usize;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn RegisterClassW(class: *const WindowClass) -> u16;
    pub(super) fn LoadCursorW(instance: Instance, name: *const u16) -> *mut c_void;
    pub(super) fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    pub(super) fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: Instance,
        param: *mut c_void,
    ) -> Hwnd;
    pub(super) fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub(super) fn IsWindow(hwnd: Hwnd) -> i32;
    pub(super) fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
    pub(super) fn GetMessageW(msg: *mut Message, hwnd: Hwnd, min: u32, max: u32) -> i32;
    pub(super) fn DispatchMessageW(msg: *const Message) -> isize;
    pub(super) fn TranslateMessage(msg: *const Message) -> i32;
    pub(super) fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: WParam, lparam: LParam) -> isize;
    /// Converts screen coordinates to client coordinates
    /// in place (WM_MOUSEWHEEL lParam is in screen space).
    pub(super) fn ScreenToClient(hwnd: Hwnd, point: *mut Point) -> i32;
    pub(super) fn PostQuitMessage(exit_code: i32);
    pub(super) fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: i32) -> i32;
    /// Authoritative drawable-area size (KCP.01B): the
    /// client rectangle, never the outer window rectangle.
    pub(super) fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    pub(super) fn SetWindowPos(
        hwnd: Hwnd,
        insert_after: *mut c_void,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    pub(super) fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> Hdc;
    pub(super) fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> i32;
    pub(super) fn SetPropW(hwnd: Hwnd, name: *const u16, value: *mut c_void) -> i32;
    pub(super) fn GetPropW(hwnd: Hwnd, name: *const u16) -> *mut c_void;
    pub(super) fn RemovePropW(hwnd: Hwnd, name: *const u16) -> *mut c_void;
    pub(super) fn GetCapture() -> Hwnd;
    pub(super) fn SetCapture(hwnd: Hwnd) -> Hwnd;
    pub(super) fn ReleaseCapture() -> i32;
    /// Modifier snapshot for the message being processed:
    /// a negative return means the key is down.
    pub(super) fn GetKeyState(virtual_key: i32) -> i16;
    pub(super) fn OpenClipboard(owner: Hwnd) -> i32;
    pub(super) fn CloseClipboard() -> i32;
    pub(super) fn EmptyClipboard() -> i32;
    pub(super) fn SetClipboardData(format: u32, data: *mut c_void) -> *mut c_void;
    pub(super) fn GetClipboardData(format: u32) -> *mut c_void;
    pub(super) fn IsClipboardFormatAvailable(format: u32) -> i32;
}

#[link(name = "imm32")]
unsafe extern "system" {
    pub(super) fn ImmGetContext(hwnd: Hwnd) -> *mut c_void;
    pub(super) fn ImmReleaseContext(hwnd: Hwnd, context: *mut c_void) -> i32;
    /// Returns the byte count copied (or required when the
    /// buffer is null/too small).
    pub(super) fn ImmGetCompositionStringW(
        context: *mut c_void,
        index: u32,
        buffer: *mut c_void,
        buffer_bytes: usize,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub(super) fn StretchDIBits(
        hdc: Hdc,
        dest_x: i32,
        dest_y: i32,
        dest_width: i32,
        dest_height: i32,
        src_x: i32,
        src_y: i32,
        src_width: i32,
        src_height: i32,
        bits: *const c_void,
        info: *const BitmapInfo,
        usage: u32,
        raster_op: u32,
    ) -> i32;
}
