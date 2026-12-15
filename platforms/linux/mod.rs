//! Presentación nativa mediante X11, con un visual TrueColor.
mod clipboard;
mod keyboard;
mod x11;

use std::time::{Duration, Instant};
use std::{io, ptr};

use crate::runtime::{
    Application, CursorKind, Event, EventOutcome, KeyModifiers, PointerButton, PointerDevice,
    PointerId, Runtime,
};
use crate::{Color, Frame};
use clipboard::X11Clipboard;
use keyboard::{KeyAction, KeyboardInput};
use x11::*;

const WHEEL_STEP: isize = 18;

struct Connection(*mut Display);

impl Drop for Connection {
    fn drop(&mut self) {
        // El cierre libera también las ventanas y recursos X11 de esta conexión.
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
        // XDestroyImage libera la imagen y el búfer obtenido con calloc.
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
        // X11 admite hasta 32 bits por píxel. Con alineación de 32 bits,
        // cuatro bytes por píxel también cubren el relleno de cada fila.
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

/// Espera hasta que la conexión X11 tenga actividad o venza
/// el timeout (`None` = bloqueo indefinido). Reintenta tras
/// EINTR recalculando el tiempo restante.
pub(super) fn wait_for_x_input(
    display: *mut Display,
    timeout: Option<Duration>,
    wake_fd: Option<i32>,
) -> io::Result<()> {
    let fd = unsafe { XConnectionNumber(display) };
    if !(0..1024).contains(&fd) {
        // Descriptor fuera del rango de fd_set: degrada a no
        // esperar aquí; XNextEvent bloqueará como antes.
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

/// Muestra un búfer en una ventana X11 y ejecuta el bucle de eventos hasta su cierre.
/// Redimensionar vuelve a componer el árbol actual con el nuevo espacio disponible.
/// Tras un clic, la aplicación puede actualizar su estado y devolver una nueva vista.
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

pub fn run<A: Application>(runtime: Runtime<A>, scale: usize) -> io::Result<()> {
    // The display may be touched by Vulkan WSI/driver threads
    // during surface creation; initialize Xlib threading
    // before opening it (SEC-09/H-09).
    unsafe {
        XInitThreads();
        XSetErrorHandler(Some(x_error_handler));
    }
    let (width, height) = runtime.dimensions();
    let width = scaled_extent(width, scale)?;
    let height = scaled_extent(height, scale)?;
    let display = unsafe { XOpenDisplay(ptr::null()) };
    if display.is_null() {
        return Err(io::Error::other(
            "no se pudo abrir el servidor X11; revisa DISPLAY",
        ));
    }
    let _connection = Connection(display);
    // Shadow the parameter so it drops *before* `_connection`
    // (SEC-08/H-09): the frame's GPU teardown (swapchain and
    // VkSurfaceKHR destruction) must complete while the X
    // display is still open. Parameters otherwise drop after
    // locals, which destroyed the surface after XCloseDisplay.
    let mut runtime = runtime;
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

    // Todos estos recursos pertenecen a la conexión y al screen predeterminado.
    let screen = unsafe { XDefaultScreen(display) };
    let visual_ptr = unsafe { XDefaultVisual(display, screen) };
    let visual = unsafe { visual_ptr.as_ref() }
        .filter(|visual| visual.class == TRUE_COLOR)
        .ok_or_else(|| io::Error::other("Kairux requiere un visual X11 TrueColor"))?;
    let depth = unsafe { XDefaultDepth(display, screen) };
    let gc = unsafe { XDefaultGC(display, screen) };
    let mut delete = unsafe { XInternAtom(display, c"WM_DELETE_WINDOW".as_ptr(), 0) };
    let protocols = unsafe { XInternAtom(display, c"WM_PROTOCOLS".as_ptr(), 0) };

    let mut image = Image::new(display, visual_ptr, depth, width, height)?;
    if !runtime.frame().presents_natively() {
        image.update(runtime.frame(), scale, visual);
    }
    let window = unsafe {
        XCreateSimpleWindow(
            display,
            XRootWindow(display, screen),
            0,
            0,
            width,
            height,
            0,
            0,
            pixel(runtime.frame().background(), visual),
        )
    };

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
        natural_width.saturating_mul(scale).clamp(1, width as usize) as c_int,
        natural_height
            .saturating_mul(scale)
            .clamp(1, height as usize) as c_int,
    );
    unsafe {
        XStoreName(display, window, runtime.config().title().as_ptr());
        XSetWMNormalHints(display, window, &mut size_hints);
        if XSetWMProtocols(display, window, &mut delete, 1) == 0 {
            return Err(io::Error::other(
                "no se pudo registrar el cierre de la ventana X11",
            ));
        }
        XSelectInput(display, window, WINDOW_EVENTS);
        XMapWindow(display, window);
    }
    // Contexto de entrada de la ventana (XIM; degrada a
    // XLookupString sin XIM). Se declara tras la conexión para
    // destruirse antes de cerrar el display al salir de `run`.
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
    // (and its swapchain surface) is gone via the shadowed
    // runtime binding below; `window` was created on it
    // above and outlives the attach period.
    let surface = unsafe { crate::NativeSurface::xlib(display.cast(), window) };
    if runtime.frame_mut().set_native_surface(&surface) {
        native_size = (width, height);
        runtime.dispatch(Event::Resize {
            width: (width as usize).div_ceil(scale),
            height: (height as usize).div_ceil(scale),
            density: scale as f32,
        })?;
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
        // Primero, eventos ya bufferizados por Xlib; si no hay,
        // esperar sobre el descriptor con el timeout del
        // scheduler (indefinido sin trabajo temporal: sin busy
        // waiting ni polling en reposo).
        if let Some(queued) = clipboard.take_pending() {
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
            // XNextEvent inicializa el miembro activo de la unión para cada tipo.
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
                if runtime.frame().presents_natively() {
                    if (width, height) != native_size {
                        native_size = (width, height);
                        runtime.dispatch(Event::Resize {
                            width: (width as usize).div_ceil(scale),
                            height: (height as usize).div_ceil(scale),
                            density: scale as f32,
                        })?;
                        runtime.render()?;
                    }
                    continue;
                }
                if (width, height) == (image.width, image.height) {
                    continue;
                }
                let next_image = Image::new(display, visual_ptr, depth, width, height)?;
                runtime.dispatch(Event::Resize {
                    width: (width as usize).div_ceil(scale),
                    height: (height as usize).div_ceil(scale),
                    density: 1.0,
                })?;
                runtime.render()?;
                next_image.update(runtime.frame(), scale, visual);
                image = next_image;
                present(&image, runtime.frame().presents_natively());
            }
            KEY_PRESS => {
                // Una pulsación ⇒ como máximo una acción del
                // contrato (texto confirmado, comando, foco o
                // nada); sin efecto ⇒ sin render (contrato de
                // dispatch: outcome por defecto).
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
                // Una liberación fuera de la ventana también cancela la pulsación.
                let logical = |value, extent| {
                    usize::try_from(value)
                        .ok()
                        .filter(|&value| value < extent as usize)
                        .map_or(usize::MAX, |value| value / scale)
                };
                let x = logical(pointer.x, image.width);
                let y = logical(pointer.y, image.height);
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
                let logical = |value, extent| {
                    usize::try_from(value)
                        .ok()
                        .filter(|&value| value < extent as usize)
                        .map_or(usize::MAX, |value| value / scale)
                };
                let x = logical(pointer.x, image.width);
                let y = logical(pointer.y, image.height);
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
                // Sin foco, la liberación puede perderse en otra
                // ventana: la pulsación se cancela de verdad.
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

        // Descubrir trabajo temporal iniciado por el evento
        // (p. ej. una animación lanzada en on_click): si el
        // intervalo ya venció, tick renderiza y se presenta.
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
