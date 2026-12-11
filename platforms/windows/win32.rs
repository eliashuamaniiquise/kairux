// Declaraciones del ABI de WinUser.h, WinGDI.h y LibLoaderAPI.h.
use std::ffi::c_void;

pub(super) type Hwnd = *mut c_void;
pub(super) type Hdc = *mut c_void;
pub(super) type Instance = *mut c_void;
pub(super) type WParam = usize;
pub(super) type LParam = isize;
type WindowProc = unsafe extern "system" fn(Hwnd, u32, WParam, LParam) -> isize;

pub(super) const WM_DESTROY: u32 = 0x0002;
pub(super) const WM_PAINT: u32 = 0x000f;
pub(super) const WM_NCDESTROY: u32 = 0x0082;
pub(super) const WM_LBUTTONDOWN: u32 = 0x0201;
pub(super) const WM_LBUTTONUP: u32 = 0x0202;
pub(super) const WS_CAPTION: u32 = 0x00c0_0000;
pub(super) const WS_SYSMENU: u32 = 0x0008_0000;
pub(super) const WS_MINIMIZEBOX: u32 = 0x0002_0000;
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
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Message {
    pub hwnd: Hwnd,
    pub message: u32,
    wparam: WParam,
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
    pub(super) fn PostQuitMessage(exit_code: i32);
    pub(super) fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: i32) -> i32;
    pub(super) fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> Hdc;
    pub(super) fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> i32;
    pub(super) fn SetPropW(hwnd: Hwnd, name: *const u16, value: *mut c_void) -> i32;
    pub(super) fn GetPropW(hwnd: Hwnd, name: *const u16) -> *mut c_void;
    pub(super) fn RemovePropW(hwnd: Hwnd, name: *const u16) -> *mut c_void;
    pub(super) fn GetCapture() -> Hwnd;
    pub(super) fn SetCapture(hwnd: Hwnd) -> Hwnd;
    pub(super) fn ReleaseCapture() -> i32;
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
