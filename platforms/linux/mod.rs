//! Native presentation via X11, with a TrueColor visual.
mod clipboard;
mod keyboard;
mod x11;

use std::time::{Duration, Instant};
use std::{io, ptr};

use crate::runtime::{
    AppConfig, Application, CursorKind, Event, EventOutcome, KeyModifiers, PointerButton,
    PointerDevice, PointerId, Runtime, SurfaceMetrics,
};
use crate::{Color, Frame};
use clipboard::X11Clipboard;
use keyboard::{KeyAction, KeyboardInput};
use x11::*;

const WHEEL_STEP: isize = 18;

struct Connection(*mut Display);

impl Drop for Connection {
    fn drop(&mut self) {
        // Closing also releases this connection's X11 windows and resources.
        unsafe { XCloseDisplay(self.0) };
    }
}

struct Image {
    raw: *mut XImage,
    width: c_uint,
    height: c_uint,
}

impl Drop for Image {
    fn drop(&mut self) {
        // XDestroyImage frees the image and the buffer obtained with calloc.
        unsafe { XDestroyImage(self.raw) };
    }
}

fn scaled_extent(extent: usize, scale: usize) -> io::Result<c_uint> {
    extent
        .checked_mul(scale)
        .filter(|&pixels| (1..=i16::MAX as usize).contains(&pixels))
        .map(|pixels| pixels as c_uint)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "dimensiones X11 inválidas"))
}

fn channel(value: u8, mask: c_ulong) -> c_ulong {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = (mask >> shift) as u128;
    ((((u128::from(value) * max + 127) / 255) as c_ulong) << shift) & mask
}

fn cursor_shape(kind: CursorKind) -> Option<c_uint> {
    Some(match kind {
        CursorKind::Default => return None,
        CursorKind::Pointer => XC_HAND2,
        CursorKind::Text => XC_XTERM,
        CursorKind::Crosshair => XC_CROSSHAIR,
        CursorKind::Grab | CursorKind::Grabbing => XC_FLEUR,
        CursorKind::ResizeHorizontal => XC_SB_H_DOUBLE_ARROW,
        CursorKind::ResizeVertical => XC_SB_V_DOUBLE_ARROW,
        CursorKind::NotAllowed => XC_PIRATE,
    })
}

/// Applies the Runtime's current cursor natively (Phase
/// 07G), creating font cursors lazily and only redefining
/// when the kind changes. `Default` undefines (inherited).
fn apply_cursor<A: Application>(
    display: *mut Display,
    window: Window,
    runtime: &Runtime<A>,
    cache: &mut std::collections::HashMap<CursorKind, c_ulong>,
    last: &mut Option<CursorKind>,
) {
    let kind = runtime.current_cursor();
    if *last == Some(kind) {
        return;
    }
    match cursor_shape(kind) {
        None => {
            unsafe { XUndefineCursor(display, window) };
        }
        Some(shape) => {
            let cursor = *cache
                .entry(kind)
                .or_insert_with(|| unsafe { XCreateFontCursor(display, shape) });
            if cursor != 0 {
                unsafe { XDefineCursor(display, window, cursor) };
            }
        }
    }
    *last = Some(kind);
}

fn pixel(Color(red, green, blue): Color, visual: &Visual) -> c_ulong {
    channel(red, visual.red_mask)
        | channel(green, visual.green_mask)
        | channel(blue, visual.blue_mask)
}

impl Image {
    fn new(
        display: *mut Display,
        visual: *mut Visual,
        depth: c_int,
        width: c_uint,
        height: c_uint,
    ) -> io::Result<Self> {
        // X11 supports up to 32 bits per pixel. With 32-bit alignment,
        // four bytes per pixel also cover each row's padding.
        let data = unsafe { calloc(width as usize * height as usize, 4) };
        if data.is_null() {
            return Err(io::Error::other("no se pudo reservar la imagen X11"));
        }
        let image = unsafe {
            XCreateImage(
                display,
                visual,
                depth as c_uint,
                Z_PIXMAP,
                0,
                data.cast(),
                width,
                height,
                32,
                0,
            )
        };
        if image.is_null() {
            unsafe { free(data) };
            return Err(io::Error::other("no se pudo crear la imagen X11"));
        }
        Ok(Self {
            raw: image,
            width,
            height,
        })
    }

    fn update(&self, frame: &Frame, scale: usize, visual: &Visual) {
        let (width, _) = frame.dimensions();
        let (physical_width, _) = frame.pixel_dimensions();
        let density = physical_width / width;
        if density != 1 {
            for y in 0..self.height as usize {
                let source_y = y * density / scale;
                let row = &frame.pixels()[source_y * physical_width..][..physical_width];
                for x in 0..self.width as usize {
                    let color = row[x * density / scale];
                    unsafe { XPutPixel(self.raw, x as c_int, y as c_int, pixel(color, visual)) };
                }
            }
            return;
        }
        for (y, row) in frame.pixels().chunks_exact(width).enumerate() {
            for (x, &color) in row.iter().enumerate() {
                let value = pixel(color, visual);
                let left = x * scale;
                let top = y * scale;
                let right = (left + scale).min(self.width as usize);
                let bottom = (top + scale).min(self.height as usize);
                for py in top..bottom {
                    for px in left..right {
                        unsafe { XPutPixel(self.raw, px as c_int, py as c_int, value) };
                    }
                }
            }
        }
    }
}

/// Waits until the X11 connection has activity or the
/// timeout expires (`None` = block indefinitely). Retries after
/// EINTR, recalculating the remaining time.
pub(super) fn wait_for_x_input(
    display: *mut Display,
    timeout: Option<Duration>,
    wake_fd: Option<i32>,
) -> io::Result<()> {
    let fd = unsafe { XConnectionNumber(display) };
    if !(0..1024).contains(&fd) {
        // Descriptor outside the fd_set range: degrade to not
        // waiting here; XNextEvent will block as before.
        return Ok(());
    }
    let wake_fd = wake_fd.filter(|fd| (0..1024).contains(fd));
    let start = Instant::now();
    loop {
        let mut set = FdSet { bits: [0; 16] };
        set.bits[(fd as usize) / 64] = 1 << ((fd as usize) % 64);
        if let Some(wake) = wake_fd {
            set.bits[(wake as usize) / 64] |= 1 << ((wake as usize) % 64);
        }
        let nfds = wake_fd.map_or(fd + 1, |wake| fd.max(wake) + 1);
        let mut timeval = timeout.map(|limit| {
            let remaining = limit.saturating_sub(start.elapsed());
            Timeval {
                tv_sec: remaining.as_secs() as c_long,
                tv_usec: remaining.subsec_micros() as c_long,
            }
        });
        let result = unsafe {
            select(
                nfds,
                &mut set,
                ptr::null_mut(),
                ptr::null_mut(),
                timeval
                    .as_mut()
                    .map_or(ptr::null_mut(), |value| value as *mut Timeval),
            )
        };
        if result >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Displays a buffer in an X11 window and runs the event loop until it closes.
/// Resizing recomposes the current tree with the new available space.
/// After a click, the application can update its state and return a new view.
/// X11 modifier mask to logical modifiers (M05.1 normalization):
/// Shift bit 0, Control bit 2, Mod1 (Alt) bit 3, Mod4 (Meta) bit 6,
/// Mod5 (AltGr) bit 7 of the X event `state` field.
fn x_modifiers(state: u32) -> KeyModifiers {
    KeyModifiers {
        shift: state & (1 << 0) != 0,
        control: state & (1 << 2) != 0,
        alt: state & (1 << 3) != 0,
        meta: state & (1 << 6) != 0,
        alt_gr: state & (1 << 7) != 0,
    }
}

/// Non-exiting X protocol-error handler (SEC-09/H-09): the
/// default Xlib handler calls `exit(1)` on protocol errors,
/// killing the host for recoverable server errors. Returning
/// normally lets Xlib continue; the error is recorded to
/// stderr for diagnosis. (IO errors on a dead connection
/// cannot return per Xlib contract and keep the default
/// fatal behavior.) The event pointer is not dereferenced:
/// only the fact of the error is recorded.
unsafe extern "C" fn x_error_handler(_display: *mut Display, _event: *mut c_void) -> c_int {
    eprintln!("[kairux] X11 protocol error received (continuing)");
    0
}

/// The single Linux physical→logical metrics conversion
/// (KCP.01A): initial construction and every resize branch
/// (CPU mirror and native GPU) derive their
/// [`SurfaceMetrics`] here, so the backends can never
/// disagree about density. (Before KCP.01A the CPU resize
/// branch emitted density 1.0 while the GPU branch emitted
/// the configured `scale`.) Logical size derives by
/// rounding — the frame surface rule — and is exact at
/// `scale = 1`.
fn linux_surface_metrics(
    physical_width: c_uint,
    physical_height: c_uint,
    scale: usize,
) -> io::Result<SurfaceMetrics> {
    SurfaceMetrics::new(
        physical_width as usize,
        physical_height as usize,
        scale as f32,
    )
}

/// Converts one X11 physical pixel coordinate to logical
/// pixels (KCP.01C): `floor(physical / scale)` — the same
/// density the surface metrics carry, applied exactly
/// once — with the `usize::MAX` sentinel for positions
/// outside the physical image extent (negative or beyond).
/// `scale` is nonzero here because `linux_surface_metrics`
/// validated it before the event loop started.
fn logical_pointer(value: c_int, extent: c_uint, scale: usize) -> usize {
    usize::try_from(value)
        .ok()
        .filter(|&value| value < extent as usize)
        .map_or(usize::MAX, |value| value / scale)
}

/// Bounded wait for the window manager's initial size
/// assignment after mapping (KCP.01A host-first geometry).
///
/// Drains events until the first `ConfigureNotify` for
/// `window` (followed by any already-pending successors, so
/// the last assignment wins) or the deadline expires.
/// Non-configure events received meanwhile are queued for
/// replay by the main loop, never dropped. On timeout the
/// server-side geometry is queried directly; if that also
/// fails, the requested size is the fallback — the first
/// later `ConfigureNotify` still corrects it through the
/// normal resize path.
///
/// # Safety invariants
///
/// `display` is the live connection owned by the caller and
/// `window` was just created and mapped on it; both outlive
/// this call. Reading `event.configure` happens only when
/// `event.kind == CONFIGURE_NOTIFY`, selecting the active
/// union member per the Xlib contract.
fn await_initial_geometry(
    display: *mut Display,
    window: Window,
    requested_width: c_uint,
    requested_height: c_uint,
) -> io::Result<(std::collections::VecDeque<XEvent>, c_uint, c_uint)> {
    let deadline = Instant::now() + Duration::from_millis(1000);
    // Tiling/compositing window managers commonly send an
    // initial ConfigureNotify echoing the requested size
    // and only then their assigned size a few milliseconds
    // later (observed under niri: ~20ms). So an assignment
    // equal to the request is trusted only after a quiet
    // grace window with no further configure; an assignment
    // that differs from the request is trusted as soon as
    // pending events drain. Worst-case added startup latency
    // is the grace window on non-reconfiguring managers;
    // the 1s deadline bounds the no-configure case.
    const REQUESTED_SIZE_GRACE: Duration = Duration::from_millis(100);
    let start = Instant::now();
    let mut queued = std::collections::VecDeque::new();
    let mut assigned: Option<(c_uint, c_uint)> = None;
    let mut last_configure_at: Option<Instant> = None;
    let mut event = XEvent { pad: [0; 24] };
    loop {
        if unsafe { XPending(display) } > 0 {
            unsafe { XNextEvent(display, &mut event) };
            if unsafe { event.kind } == CONFIGURE_NOTIFY {
                let config = unsafe { event.configure };
                if config.window == window
                    && (1..=u16::MAX as c_int).contains(&config.width)
                    && (1..=u16::MAX as c_int).contains(&config.height)
                {
                    assigned = Some((config.width as c_uint, config.height as c_uint));
                    last_configure_at = Some(Instant::now());
                }
            } else {
                // SAFETY: XEvent is plain-old-data (every
                // member is a repr(C) data struct), so
                // duplicating the initialized bytes for
                // replay neither drops nor double-owns.
                queued.push_back(unsafe { ptr::read(&event) });
            }
        } else {
            let requested_size = (requested_width, requested_height);
            let settled = match (assigned, last_configure_at) {
                (Some(size), _) if size != requested_size => true,
                (Some(_), Some(at)) => at.elapsed() >= REQUESTED_SIZE_GRACE,
                _ => false,
            };
            if settled || start.elapsed() >= Duration::from_millis(1000) {
                break;
            }
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(25));
            wait_for_x_input(display, Some(wait), None)?;
        }
    }
    if let Some((width, height)) = assigned {
        return Ok((queued, width, height));
    }
    let (mut root, mut x, mut y, mut border) = (0 as Window, 0 as c_int, 0 as c_int, 0 as c_uint);
    let (mut width, mut height) = (0 as c_uint, 0 as c_uint);
    let queried = unsafe {
        XGetGeometry(
            display,
            window,
            &mut root,
            &mut x,
            &mut y,
            &mut width,
            &mut height,
            &mut border,
        )
    };
    if queried != 0
        && (1..=u16::MAX as c_uint).contains(&width)
        && (1..=u16::MAX as c_uint).contains(&height)
    {
        Ok((queued, width, height))
    } else {
        Ok((queued, requested_width, requested_height))
    }
}

pub fn run<A: Application>(config: AppConfig, application: A, scale: usize) -> io::Result<()> {
    // The display may be touched by Vulkan WSI/driver threads
    // during surface creation; initialize Xlib threading
    // before opening it (SEC-09/H-09).
    unsafe {
        XInitThreads();
        XSetErrorHandler(Some(x_error_handler));
    }
    let (logical_width, logical_height) = config.dimensions();
    let requested_width = scaled_extent(logical_width, scale)?;
    let requested_height = scaled_extent(logical_height, scale)?;
    let title = config.title().to_owned();
    let display = unsafe { XOpenDisplay(ptr::null()) };
    if display.is_null() {
        return Err(io::Error::other(
            "could not open the X11 server; check DISPLAY",
        ));
    }
    let _connection = Connection(display);
    // Drop order (SEC-08/H-09): `runtime` is declared after
    // `_connection` below, so it drops first — the frame's
    // GPU teardown (swapchain and VkSurfaceKHR destruction)
    // completes while the X display is still open.

    // All of these resources belong to the connection and the default screen.
    let screen = unsafe { XDefaultScreen(display) };
    let visual_ptr = unsafe { XDefaultVisual(display, screen) };
    let visual = unsafe { visual_ptr.as_ref() }
        .filter(|visual| visual.class == TRUE_COLOR)
        .ok_or_else(|| io::Error::other("Kairux requires a TrueColor X11 visual"))?;
    let depth = unsafe { XDefaultDepth(display, screen) };
    let gc = unsafe { XDefaultGC(display, screen) };
    let mut delete = unsafe { XInternAtom(display, c"WM_DELETE_WINDOW".as_ptr(), 0) };
    let protocols = unsafe { XInternAtom(display, c"WM_PROTOCOLS".as_ptr(), 0) };

    // KCP.01A host-first startup: create and map the window
    // at the *requested* size (the configuration
    // preference), learn the size the window system
    // actually assigned, and only then construct the
    // Runtime against those surface metrics — the first
    // application build already observes the real viewport
    // instead of a fabricated preference size.
    let window = unsafe {
        XCreateSimpleWindow(
            display,
            XRootWindow(display, screen),
            0,
            0,
            requested_width,
            requested_height,
            0,
            0,
            pixel(config.theme().colors.surface, visual),
        )
    };
    unsafe {
        XStoreName(display, window, title.as_ptr());
        XSelectInput(display, window, WINDOW_EVENTS);
        XMapWindow(display, window);
        XFlush(display);
    }
    let (mut early_events, actual_width, actual_height) =
        await_initial_geometry(display, window, requested_width, requested_height)?;
    let surface_metrics = linux_surface_metrics(actual_width, actual_height, scale)?;
    let mut runtime = Runtime::new_with_surface_metrics(config, application, surface_metrics)?;
    crate::app::discover_fallback_fonts(&mut runtime);
    // System appearance contract (M07.1): there is no
    // dependency-free X11/Wayland source for the user's
    // color-scheme preference, so Linux hosts report it
    // through the documented `KAIRUX_SYSTEM_THEME=dark|light`
    // environment override, read once at startup (no
    // polling). Anything else keeps the deterministic
    // fallback (System resolves to light).
    match std::env::var("KAIRUX_SYSTEM_THEME").as_deref() {
        Ok("dark") => runtime.set_system_appearance(true),
        Ok("light") => runtime.set_system_appearance(false),
        _ => {}
    }

    let mut image = Image::new(display, visual_ptr, depth, actual_width, actual_height)?;
    if !runtime.frame().presents_natively() {
        image.update(runtime.frame(), scale, visual);
    }

    let present = |image: &Image, native: bool| unsafe {
        if native {
            // The GPU backend already presented via swapchain
            // in finish_frame; nothing to blit (and the CPU
            // mirror is intentionally stale in this mode).
            XFlush(display);
            return;
        }
        XPutImage(
            display,
            window,
            gc,
            image.raw,
            0,
            0,
            0,
            0,
            image.width,
            image.height,
        );
        XFlush(display);
    };

    let (natural_width, natural_height) = runtime.intrinsic_size().map_err(io::Error::other)?;
    let mut size_hints = SizeHints::minimum(
        natural_width
            .saturating_mul(scale)
            .clamp(1, actual_width as usize) as c_int,
        natural_height
            .saturating_mul(scale)
            .clamp(1, actual_height as usize) as c_int,
    );
    unsafe {
        XSetWMNormalHints(display, window, &mut size_hints);
        if XSetWMProtocols(display, window, &mut delete, 1) == 0 {
            return Err(io::Error::other("could not register X11 window close"));
        }
    }
    // Window input context (XIM; degrades to
    // XLookupString without XIM). Declared after the connection so it is
    // destroyed before the display is closed on exit from `run`.
    let keyboard = KeyboardInput::new(display, window);

    // M10.2: X11 CLIPBOARD provider behind the single
    // ClipboardService contract. Selection requests are
    // served from the event loop below; conversions during
    // paste stash unrelated events for ordered replay.
    let clipboard = std::sync::Arc::new(X11Clipboard::new(display, window));
    {
        let provider: std::sync::Arc<dyn crate::editing::Clipboard> = clipboard.clone();
        runtime.provide_service(std::sync::Arc::new(crate::editing::ClipboardService(
            provider,
        )));
    }

    // Native GPU presentation when the backend accepts the
    // window (Vulkan/Xlib surface + swapchain). On any
    // failure the host keeps the CPU mirror path below.
    let mut native_size = (0u32, 0u32);
    // SAFETY: `display` is the live XOpenDisplay connection
    // owned by `_connection`, kept until after the frame
    // (and its swapchain surface) is gone via the runtime
    // local declared after `_connection`; `window` was
    // created on it above and outlives the attach period.
    let surface = unsafe { crate::NativeSurface::xlib(display.cast(), window) };
    if runtime.frame_mut().set_native_surface(&surface) {
        native_size = (actual_width, actual_height);
        // No Resize dispatch (KCP.01A): the frame was
        // constructed at exactly these surface metrics, so
        // a dispatch would be a duplicate-unchanged no-op.
        // Render the first frame directly.
        runtime.render()?;
    }

    // Async wake pipe (Phase 07E): task completions write
    // one byte via the Runtime wake callback; the wait
    // selects on it alongside the X connection, so results
    // wake the loop without polling.
    let (mut wake_reader, wake_writer) = std::io::pipe()?;
    {
        let fd = std::os::fd::AsRawFd::as_raw_fd(&wake_reader);
        let flags = unsafe { fcntl(fd, F_GETFL, 0) };
        if flags >= 0 {
            unsafe { fcntl(fd, F_SETFL, flags | O_NONBLOCK) };
        }
    }
    let wake_writer = std::sync::Arc::new(std::sync::Mutex::new(wake_writer));
    runtime.set_wake_callback(move || {
        if let Ok(mut writer) = wake_writer.lock() {
            use std::io::Write;
            let _ = writer.write_all(b"w");
        }
    });
    let wake_fd = std::os::fd::AsRawFd::as_raw_fd(&wake_reader);

    let mut event = XEvent { pad: [0; 24] };
    let mut primary_down = false;
    let mut cursor_cache: std::collections::HashMap<CursorKind, c_ulong> =
        std::collections::HashMap::new();
    let mut last_cursor: Option<CursorKind> = None;
    loop {
        // First, events already buffered by Xlib; if none,
        // wait on the descriptor with the scheduler's
        // timeout (indefinite with no temporal work: no busy
        // waiting or polling at rest).
        if let Some(queued) = early_events.pop_front() {
            event = queued;
        } else if let Some(queued) = clipboard.take_pending() {
            event = queued;
        } else if unsafe { XPending(display) } == 0 {
            wait_for_x_input(display, runtime.frame_wait(Instant::now()), Some(wake_fd))?;
            {
                use std::io::Read;
                let mut buf = [0u8; 64];
                while wake_reader.read(&mut buf).is_ok_and(|n| n > 0) {}
            }
            if runtime.is_active() {
                let outcome = runtime.tick(Instant::now())?;
                if outcome.rendered {
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
            }
            continue;
        } else {
            // XNextEvent initializes the active union member for each type.
            unsafe { XNextEvent(display, &mut event) };
        }
        let kind = unsafe { event.kind };
        match kind {
            EXPOSE => {
                if runtime.frame().presents_natively() {
                    runtime.render()?;
                } else {
                    present(&image, false);
                }
            }
            CONFIGURE_NOTIFY => {
                let config = unsafe { event.configure };
                if config.window != window
                    || !(1..=u16::MAX as c_int).contains(&config.width)
                    || !(1..=u16::MAX as c_int).contains(&config.height)
                {
                    continue;
                }
                let width = config.width as c_uint;
                let height = config.height as c_uint;
                // Single metrics conversion for both backends
                // (KCP.01A): the CPU branch previously emitted
                // density 1.0 while the GPU branch emitted the
                // configured scale, so the same window resize
                // produced different logical sizes per backend.
                let metrics = linux_surface_metrics(width, height, scale)?;
                if runtime.frame().presents_natively() {
                    if (width, height) != native_size {
                        native_size = (width, height);
                        // KCP.01B: exact physical metrics through
                        // the shared surface path (was the logical
                        // Event::Resize reconstruction).
                        runtime.resize_surface(metrics)?;
                        runtime.render()?;
                    }
                    continue;
                }
                if (width, height) == (image.width, image.height) {
                    continue;
                }
                let next_image = Image::new(display, visual_ptr, depth, width, height)?;
                runtime.resize_surface(metrics)?;
                runtime.render()?;
                next_image.update(runtime.frame(), scale, visual);
                image = next_image;
                present(&image, runtime.frame().presents_natively());
            }
            KEY_PRESS => {
                // One press ⇒ at most one contract action
                // (confirmed text, command, focus, or
                // nothing); no effect ⇒ no render (dispatch
                // contract: default outcome).
                let key_outcome = match keyboard.translate(&mut event, window) {
                    // Typed keys (Phase 07G): the Runtime
                    // resolves shortcuts, focus traversal,
                    // text editing and activation.
                    KeyAction::Key(chord) => runtime.dispatch(Event::Key { chord })?,
                    KeyAction::Text(text) => runtime.dispatch(Event::TextInput(text))?,
                    KeyAction::None => EventOutcome::default(),
                };
                if key_outcome.render_needed {
                    runtime.render()?;
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
                apply_cursor(
                    display,
                    window,
                    &runtime,
                    &mut cursor_cache,
                    &mut last_cursor,
                );
            }
            BUTTON_PRESS | BUTTON_RELEASE => {
                let pointer = unsafe { event.button };
                // A release outside the window also cancels the press.
                let x = logical_pointer(pointer.x, image.width, scale);
                let y = logical_pointer(pointer.y, image.height, scale);
                let outcome = match (kind, pointer.button) {
                    (BUTTON_PRESS, PRIMARY_BUTTON) => {
                        primary_down = true;
                        runtime.dispatch(Event::PointerDown {
                            button: PointerButton::Primary,
                            pointer: PointerId::PRIMARY,
                            device: PointerDevice::Mouse,
                            // X11 event time is a millisecond timestamp.
                            time_us: pointer.time.saturating_mul(1_000),
                            modifiers: x_modifiers(pointer.state),
                            x,
                            y,
                        })
                    }
                    (BUTTON_RELEASE, PRIMARY_BUTTON) => {
                        primary_down = false;
                        runtime.dispatch(Event::PointerUp {
                            button: PointerButton::Primary,
                            pointer: PointerId::PRIMARY,
                            device: PointerDevice::Mouse,
                            time_us: pointer.time.saturating_mul(1_000),
                            modifiers: x_modifiers(pointer.state),
                            x,
                            y,
                        })
                    }
                    (BUTTON_PRESS, WHEEL_UP | WHEEL_DOWN) => {
                        let step = if pointer.button == WHEEL_UP {
                            -WHEEL_STEP
                        } else {
                            WHEEL_STEP
                        };
                        // Shift swaps axes at the host boundary (M05.3).
                        let (delta, horizontal_delta) = if x_modifiers(pointer.state).shift {
                            (0, step)
                        } else {
                            (step, 0)
                        };
                        runtime.dispatch(Event::Scroll {
                            x,
                            y,
                            delta,
                            horizontal_delta,
                        })
                    }
                    (BUTTON_PRESS, WHEEL_LEFT | WHEEL_RIGHT) => {
                        let step = if pointer.button == WHEEL_LEFT {
                            -WHEEL_STEP
                        } else {
                            WHEEL_STEP
                        };
                        let (delta, horizontal_delta) = if x_modifiers(pointer.state).shift {
                            (step, 0)
                        } else {
                            (0, step)
                        };
                        runtime.dispatch(Event::Scroll {
                            x,
                            y,
                            delta,
                            horizontal_delta,
                        })
                    }
                    _ => Ok(Default::default()),
                }?;
                let repaint = outcome.render_needed;
                if repaint {
                    runtime.render()?;
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
                apply_cursor(
                    display,
                    window,
                    &runtime,
                    &mut cursor_cache,
                    &mut last_cursor,
                );
            }
            MOTION_NOTIFY => {
                // `event.button` and the motion event share
                // the prefix with x/y at the same offsets
                // (XButtonEvent/XMotionEvent structs).
                let pointer = unsafe { event.button };
                let x = logical_pointer(pointer.x, image.width, scale);
                let y = logical_pointer(pointer.y, image.height, scale);
                // Motion while the primary button is down is a
                // tracked contact move (M05.1 arena), never hover
                // (GST-10); free motion is Hover (Phase 07G).
                let outcome = if primary_down {
                    runtime.dispatch(Event::PointerMove {
                        button: PointerButton::Primary,
                        pointer: PointerId::PRIMARY,
                        device: PointerDevice::Mouse,
                        time_us: pointer.time.saturating_mul(1_000),
                        modifiers: x_modifiers(pointer.state),
                        x,
                        y,
                    })?
                } else {
                    runtime.dispatch(Event::Hover {
                        x,
                        y,
                        device: PointerDevice::Mouse,
                        pointer: PointerId::PRIMARY,
                        time_us: pointer.time.saturating_mul(1_000),
                    })?
                };
                if outcome.render_needed {
                    runtime.render()?;
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
                apply_cursor(
                    display,
                    window,
                    &runtime,
                    &mut cursor_cache,
                    &mut last_cursor,
                );
            }
            LEAVE_NOTIFY => {
                if runtime
                    .dispatch(Event::PointerLeave {
                        device: PointerDevice::Mouse,
                        pointer: PointerId::PRIMARY,
                        time_us: unsafe { event.button }.time.saturating_mul(1_000),
                    })?
                    .render_needed
                {
                    runtime.render()?;
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
                apply_cursor(
                    display,
                    window,
                    &runtime,
                    &mut cursor_cache,
                    &mut last_cursor,
                );
            }
            FOCUS_IN => {
                keyboard.set_focus(true);
                runtime.set_window_focused(true);
            }
            FOCUS_OUT => {
                keyboard.set_focus(false);
                runtime.set_window_focused(false);
                // Without focus, the release can be lost in another
                // window: the press is genuinely cancelled.
                if runtime
                    .dispatch(Event::PointerCancel {
                        pointer: kairux::runtime::PointerId::PRIMARY,
                        time_us: 0,
                    })?
                    .render_needed
                {
                    runtime.render()?;
                    if !runtime.frame().presents_natively() {
                        image.update(runtime.frame(), scale, visual);
                    }
                    present(&image, runtime.frame().presents_natively());
                }
            }
            CLIENT_MESSAGE => {
                let message = unsafe { event.client };
                if message.window == window
                    && message.message_type == protocols
                    && message.format == 32
                    && message.data[0] as c_ulong == delete
                {
                    // Detach first: idles the device and
                    // destroys the swapchain/surface while
                    // the display and window are still alive.
                    runtime.frame_mut().clear_native_surface();
                    runtime.terminate()?;
                    return Ok(());
                }
            }
            DESTROY_NOTIFY => {
                runtime.frame_mut().clear_native_surface();
                runtime.terminate()?;
                return Ok(());
            }
            SELECTION_REQUEST => {
                let request = unsafe { event.selection_request };
                clipboard.handle_selection_request(request);
            }
            SELECTION_CLEAR => {
                clipboard.handle_selection_clear();
            }
            SELECTION_NOTIFY => {
                // Stale conversion result (e.g. after a timed-out
                // paste): drop the scratch property.
                clipboard.discard_conversion_property();
            }
            _ => {}
        }

        // Discover temporal work started by the event
        // (e.g. an animation launched in on_click): if the
        // interval has already elapsed, tick renders and presents.
        if runtime.is_active() {
            let outcome = runtime.tick(Instant::now())?;
            if outcome.rendered {
                if !runtime.frame().presents_natively() {
                    image.update(runtime.frame(), scale, visual);
                }
                present(&image, runtime.frame().presents_natively());
            }
        }
    }
}

#[cfg(test)]
mod surface_metrics_tests {
    use super::linux_surface_metrics;

    /// KCP.01A §17: the CPU and GPU resize branches share
    /// this single conversion, so density and logical size
    /// are backend-independent by construction. Pin the
    /// conversion itself (including the rounding rule).
    #[test]
    fn linux_metrics_are_backend_independent() {
        let unit = linux_surface_metrics(954, 1072, 1).unwrap();
        assert_eq!(unit.physical_width(), 954);
        assert_eq!(unit.physical_height(), 1072);
        assert_eq!(unit.density(), 1.0);
        assert_eq!(unit.logical_dimensions(), (954, 1072));

        let scaled = linux_surface_metrics(1273, 801, 2).unwrap();
        assert_eq!(scaled.density(), 2.0);
        // 1273/2 = 636.5 -> round 637; 801/2 = 400.5 -> 401.
        assert_eq!(scaled.logical_dimensions(), (637, 401));

        let thirds = linux_surface_metrics(1000, 999, 3).unwrap();
        assert_eq!(thirds.density(), 3.0);
        assert_eq!(thirds.logical_dimensions(), (333, 333));
    }

    #[test]
    fn linux_metrics_reject_zero_scale() {
        assert!(linux_surface_metrics(800, 600, 0).is_err());
        assert!(linux_surface_metrics(0, 600, 1).is_err());
        assert!(linux_surface_metrics(800, 0, 1).is_err());
    }

    /// KCP.01C pointer contract: floor division by the
    /// same density the surface metrics carry, sentinel
    /// outside the physical extent, no double conversion.
    #[test]
    fn linux_pointer_conversion() {
        use super::logical_pointer;
        assert_eq!(logical_pointer(0, 1273, 2), 0);
        assert_eq!(logical_pointer(1272, 1273, 2), 636);
        assert_eq!(logical_pointer(1273, 1273, 2), usize::MAX);
        assert_eq!(logical_pointer(-1, 1273, 2), usize::MAX);
        assert_eq!(logical_pointer(100, 800, 1), 100);
        assert_eq!(logical_pointer(801, 800, 1), usize::MAX);
    }
}
