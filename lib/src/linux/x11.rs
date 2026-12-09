// Las declaraciones siguen el ABI de Xlib.h y Xutil.h.
pub(super) use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub(super) type Display = c_void;
pub(super) type XImage = c_void;
type Window = c_ulong;
type Atom = c_ulong;
type GC = *mut c_void;

pub(super) const BUTTON_PRESS: c_int = 4;
pub(super) const BUTTON_RELEASE: c_int = 5;
pub(super) const EXPOSE: c_int = 12;
pub(super) const DESTROY_NOTIFY: c_int = 17;
pub(super) const CONFIGURE_NOTIFY: c_int = 22;
pub(super) const MIN_SIZE: c_long = 1 << 4;
pub(super) const CLIENT_MESSAGE: c_int = 33;
pub(super) const PRIMARY_BUTTON: c_uint = 1;
pub(super) const WHEEL_UP: c_uint = 4;
pub(super) const WHEEL_DOWN: c_uint = 5;
pub(super) const Z_PIXMAP: c_int = 2;
pub(super) const TRUE_COLOR: c_int = 4;
pub(super) const WINDOW_EVENTS: c_long = (1 << 2) | (1 << 3) | (1 << 15) | (1 << 17);

#[repr(C)]
pub(super) struct Visual {
    ext_data: *mut c_void,
    visual_id: c_ulong,
    pub class: c_int,
    pub red_mask: c_ulong,
    pub green_mask: c_ulong,
    pub blue_mask: c_ulong,
    bits_per_rgb: c_int,
    map_entries: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ButtonEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    pub x: c_int,
    pub y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    pub button: c_uint,
    same_screen: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ClientMessage {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    pub window: Window,
    pub message_type: Atom,
    pub format: c_int,
    // Miembro long[5] de XClientMessageEvent.data para format == 32.
    pub data: [c_long; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ConfigureEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    event: Window,
    pub window: Window,
    x: c_int,
    y: c_int,
    pub width: c_int,
    pub height: c_int,
    border_width: c_int,
    above: Window,
    override_redirect: c_int,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct SizeHints {
    pub flags: c_long,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    pub min_width: c_int,
    pub min_height: c_int,
    max_width: c_int,
    max_height: c_int,
    width_increment: c_int,
    height_increment: c_int,
    min_aspect: [c_int; 2],
    max_aspect: [c_int; 2],
    base_width: c_int,
    base_height: c_int,
    win_gravity: c_int,
}

impl SizeHints {
    pub fn minimum(width: c_int, height: c_int) -> Self {
        Self {
            flags: MIN_SIZE,
            min_width: width,
            min_height: height,
            ..Self::default()
        }
    }
}

#[repr(C)]
pub(super) union XEvent {
    pub kind: c_int,
    pub button: ButtonEvent,
    pub client: ClientMessage,
    pub configure: ConfigureEvent,
    pub pad: [c_long; 24],
}

#[link(name = "X11")]
unsafe extern "C" {
    pub(super) fn XOpenDisplay(name: *const c_char) -> *mut Display;
    pub(super) fn XCloseDisplay(display: *mut Display) -> c_int;
    pub(super) fn XDefaultScreen(display: *mut Display) -> c_int;
    pub(super) fn XDefaultVisual(display: *mut Display, screen: c_int) -> *mut Visual;
    pub(super) fn XDefaultDepth(display: *mut Display, screen: c_int) -> c_int;
    pub(super) fn XDefaultGC(display: *mut Display, screen: c_int) -> GC;
    pub(super) fn XRootWindow(display: *mut Display, screen: c_int) -> Window;
    pub(super) fn XInternAtom(
        display: *mut Display,
        name: *const c_char,
        only_if_exists: c_int,
    ) -> Atom;
    pub(super) fn XCreateSimpleWindow(
        display: *mut Display,
        parent: Window,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border_width: c_uint,
        border: c_ulong,
        background: c_ulong,
    ) -> Window;
    pub(super) fn XStoreName(display: *mut Display, window: Window, name: *const c_char) -> c_int;
    pub(super) fn XSetWMNormalHints(display: *mut Display, window: Window, hints: *mut SizeHints);
    pub(super) fn XSetWMProtocols(
        display: *mut Display,
        window: Window,
        protocols: *mut Atom,
        count: c_int,
    ) -> c_int;
    pub(super) fn XSelectInput(display: *mut Display, window: Window, mask: c_long) -> c_int;
    pub(super) fn XMapWindow(display: *mut Display, window: Window) -> c_int;
    pub(super) fn XNextEvent(display: *mut Display, event: *mut XEvent) -> c_int;
    pub(super) fn XFlush(display: *mut Display) -> c_int;
    pub(super) fn XCreateImage(
        display: *mut Display,
        visual: *mut Visual,
        depth: c_uint,
        format: c_int,
        offset: c_int,
        data: *mut c_char,
        width: c_uint,
        height: c_uint,
        bitmap_pad: c_int,
        bytes_per_line: c_int,
    ) -> *mut XImage;
    pub(super) fn XDestroyImage(image: *mut XImage) -> c_int;
    pub(super) fn XPutPixel(image: *mut XImage, x: c_int, y: c_int, pixel: c_ulong) -> c_int;
    pub(super) fn XPutImage(
        display: *mut Display,
        window: Window,
        gc: GC,
        image: *mut XImage,
        src_x: c_int,
        src_y: c_int,
        dest_x: c_int,
        dest_y: c_int,
        width: c_uint,
        height: c_uint,
    ) -> c_int;
}

unsafe extern "C" {
    pub(super) fn calloc(count: usize, size: usize) -> *mut c_void;
    pub(super) fn free(pointer: *mut c_void);
}
