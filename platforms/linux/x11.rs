// Las declaraciones siguen el ABI de Xlib.h y Xutil.h.
pub(super) use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub(super) type Display = c_void;
pub(super) type XImage = c_void;
pub(super) type Window = c_ulong;
type Atom = c_ulong;
type GC = *mut c_void;
/// Contexto de método de entrada (opaco en Xlib.h: `struct _XIC*`).
pub(super) type Xic = *mut c_void;
/// Conexión de método de entrada (opaco: `struct _XIM*`).
pub(super) type Xim = *mut c_void;
/// KeySym de Xlib.h (`unsigned long`).
pub(super) type KeySym = c_ulong;

pub(super) const KEY_PRESS: c_int = 2;
pub(super) const BUTTON_PRESS: c_int = 4;
pub(super) const BUTTON_RELEASE: c_int = 5;
pub(super) const MOTION_NOTIFY: c_int = 6;
pub(super) const EXPOSE: c_int = 12;
pub(super) const FOCUS_IN: c_int = 9;
pub(super) const FOCUS_OUT: c_int = 10;
pub(super) const DESTROY_NOTIFY: c_int = 17;
pub(super) const LEAVE_NOTIFY: c_int = 8;
pub(super) const CONFIGURE_NOTIFY: c_int = 22;
pub(super) const MIN_SIZE: c_long = 1 << 4;
pub(super) const CLIENT_MESSAGE: c_int = 33;
pub(super) const PRIMARY_BUTTON: c_uint = 1;
pub(super) const WHEEL_UP: c_uint = 4;
pub(super) const WHEEL_DOWN: c_uint = 5;
pub(super) const WHEEL_LEFT: c_uint = 6;
pub(super) const WHEEL_RIGHT: c_uint = 7;
pub(super) const Z_PIXMAP: c_int = 2;
pub(super) const TRUE_COLOR: c_int = 4;
/// KeyPressMask (1<<0) habilita la entrada de teclado del
/// adaptador (`keyboard.rs`); KeyReleaseMask no se selecciona:
/// no existe consumidor de KeyRelease. PointerMotion (1<<6) y
/// ButtonMotion (1<<8) habilitan el arrastre de controles con
/// captura (`PointerMove`); el Runtime sin captura los ignora
/// sin coste de render.
pub(super) const WINDOW_EVENTS: c_long = (1 << 0)
    | (1 << 2)
    | (1 << 3)
    | (1 << 5)
    | (1 << 6)
    | (1 << 8)
    | (1 << 15)
    | (1 << 17)
    | (1 << 21);

/// X cursorfont shapes (cursorfont.h), Phase 07G.
pub(super) const XC_HAND2: c_uint = 30;
pub(super) const XC_XTERM: c_uint = 132;
pub(super) const XC_CROSSHAIR: c_uint = 34;
pub(super) const XC_FLEUR: c_uint = 52;
pub(super) const XC_SB_H_DOUBLE_ARROW: c_uint = 108;
pub(super) const XC_SB_V_DOUBLE_ARROW: c_uint = 110;
pub(super) const XC_PIRATE: c_uint = 92;

/// Máscaras de modificadores de `XKeyEvent.state` (X.h).
pub(super) const SHIFT_MASK: c_uint = 1 << 0;
pub(super) const CONTROL_MASK: c_uint = 1 << 2;
pub(super) const MOD1_MASK: c_uint = 1 << 3;
pub(super) const MOD5_MASK: c_uint = 1 << 7;

/// Estados de `Xutf8LookupString`/`XmbLookupString` (Xlib.h).
pub(super) const LOOKUP_NONE: c_int = 1;
pub(super) const LOOKUP_CHARS: c_int = 2;
// LOOKUP_KEYSYM = 3: sin caracteres; lo cubre la rama `None`.
pub(super) const LOOKUP_BOTH: c_int = 4;
pub(super) const BUFFER_OVERFLOW: c_int = -1;

/// Estilo pedido a XCreateIC: sin preedit ni status visibles
/// (XIMPreeditNothing | XIMStatusNothing; solo texto confirmado).
pub(super) const XIM_STYLE_NOTHING: c_ulong = 0x0008 | 0x0400;

/// `LC_ALL` de glibc (verificado por sonda C: 6).
pub(super) const LC_ALL: c_int = 6;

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
    pub time: c_ulong,
    pub x: c_int,
    pub y: c_int,
    x_root: c_int,
    y_root: c_int,
    pub state: c_uint,
    pub button: c_uint,
    same_screen: c_int,
}

/// `XKeyEvent` from Xlib.h (96 bytes; offsets verified with a
/// C probe: state at 80, keycode at 84).
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct KeyEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: Window,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    pub state: c_uint,
    pub keycode: c_uint,
    same_screen: c_int,
}

/// `XComposeStatus` de Xutil.h (16 bytes): estado de
/// composición de la ruta sin XIM (`XLookupString`).
#[repr(C)]
#[derive(Default)]
pub(super) struct ComposeStatus {
    compose_ptr: *mut c_void,
    chars_matched: c_int,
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

/// `fd_set` de glibc: 1024 descriptores en 16 palabras.
#[repr(C)]
pub(super) struct FdSet {
    pub(super) bits: [c_ulong; 16],
}

#[repr(C)]
pub(super) struct Timeval {
    pub(super) tv_sec: c_long,
    pub(super) tv_usec: c_long,
}

#[repr(C)]
pub(super) union XEvent {
    pub kind: c_int,
    pub button: ButtonEvent,
    pub key: KeyEvent,
    pub client: ClientMessage,
    pub configure: ConfigureEvent,
    pub pad: [c_long; 24],
}

#[link(name = "X11")]
unsafe extern "C" {
    pub(super) fn XInitThreads() -> c_int;
    pub(super) fn XSetErrorHandler(
        handler: Option<unsafe extern "C" fn(*mut Display, *mut c_void) -> c_int>,
    ) -> Option<unsafe extern "C" fn(*mut Display, *mut c_void) -> c_int>;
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
    pub(super) fn XPending(display: *mut Display) -> c_int;
    pub(super) fn XConnectionNumber(display: *mut Display) -> c_int;
    pub(super) fn XFlush(display: *mut Display) -> c_int;
    pub(super) fn XCreateFontCursor(display: *mut Display, shape: c_uint) -> c_ulong;
    pub(super) fn XDefineCursor(display: *mut Display, window: Window, cursor: c_ulong) -> c_int;
    pub(super) fn XUndefineCursor(display: *mut Display, window: Window) -> c_int;
    // --- Método de entrada (XIM/XIC) y traducción de teclas ---
    pub(super) fn XSetLocaleModifiers(modifiers: *const c_char) -> *mut c_char;
    pub(super) fn XOpenIM(
        display: *mut Display,
        rdb: *mut c_void,
        res_name: *mut c_char,
        res_class: *mut c_char,
    ) -> Xim;
    pub(super) fn XCloseIM(im: Xim) -> c_int;
    pub(super) fn XCreateIC(im: Xim, ...) -> Xic;
    pub(super) fn XDestroyIC(ic: Xic);
    pub(super) fn XSetICFocus(ic: Xic);
    pub(super) fn XUnsetICFocus(ic: Xic);
    pub(super) fn XFilterEvent(event: *mut XEvent, window: Window) -> c_int;
    pub(super) fn Xutf8LookupString(
        ic: Xic,
        event: *const KeyEvent,
        buffer: *mut c_char,
        bytes_buffer: c_int,
        keysym_return: *mut KeySym,
        status_return: *mut c_int,
    ) -> c_int;
    pub(super) fn XLookupString(
        event: *const KeyEvent,
        buffer: *mut c_char,
        bytes_buffer: c_int,
        keysym_return: *mut KeySym,
        status_in_out: *mut ComposeStatus,
    ) -> c_int;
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
    pub(super) fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
    pub(super) fn calloc(count: usize, size: usize) -> *mut c_void;
    pub(super) fn free(pointer: *mut c_void);
    pub(super) fn select(
        nfds: c_int,
        readfds: *mut FdSet,
        writefds: *mut FdSet,
        exceptfds: *mut FdSet,
        timeout: *mut Timeval,
    ) -> c_int;
    pub(super) fn fcntl(fd: c_int, cmd: c_int, arg: c_int) -> c_int;
}

/// `fcntl` commands/flags used to make the async wake pipe
/// non-blocking (Phase 07E).
pub(super) const F_GETFL: c_int = 3;
pub(super) const F_SETFL: c_int = 4;
pub(super) const O_NONBLOCK: c_int = 2048;
