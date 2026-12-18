//! Native Win32 window with GDI RGB-buffer presentation
//! and native-input translation (WIN-01): the host owns
//! message pumping and Win32 translation only; editing,
//! focus and shortcut resolution stay in the Runtime,
//! mirroring the Linux adapter contract.
mod win32;

use std::{cell::RefCell, io, ptr, sync::OnceLock};

use crate::editing::{Clipboard, ClipboardService};
use crate::runtime::{
    AppConfig, Application, DensitySource, Event, EventOutcome, KeyChord, KeyCode, KeyModifiers,
    PointerButton, Runtime, SurfaceMetrics,
};
use crate::windows_input::{
    KeyAction, SurrogateState, classify, decode_utf16le_bytes, modifiers_from_states,
    truncate_utf16_units,
};
use crate::{Color, Frame};
use win32::*;

// The window property holds the bitmap for the message loop.
const BITMAP_PROPERTY: [u16; 12] = {
    const NAME: &[u8; 12] = b"Kairux.DIB1\0";
    let mut wide = [0; NAME.len()];
    let mut index = 0;
    while index < NAME.len() {
        wide[index] = NAME[index] as u16;
        index += 1;
    }
    wide
};
/// Resizable window (KCP.01B): WS_THICKFRAME enables
/// interactive resizing and WS_MAXIMIZEBOX the maximize
/// button, alongside the existing caption/system/minimize
/// affordances. Outer geometry is derived from the client
/// size via AdjustWindowRectEx at creation.
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME | WS_MAXIMIZEBOX;

struct Bitmap {
    pixels: RefCell<Vec<u32>>,
    info: BitmapInfo,
    dest_width: i32,
    dest_height: i32,
}

impl Bitmap {
    fn new(frame: &Frame, scale: usize) -> io::Result<Self> {
        let (width, height) = frame.dimensions();
        let dest_width = scaled_extent(width, scale)?;
        let dest_height = scaled_extent(height, scale)?;
        let (pixel_width, pixel_height) = frame.pixel_dimensions();
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(frame.pixels().len())
            .map_err(io::Error::other)?;
        pixels.resize(frame.pixels().len(), 0);

        Ok(Self {
            pixels: RefCell::new(pixels),
            info: BitmapInfo {
                header: BitmapHeader {
                    size: size_of::<BitmapHeader>() as u32,
                    width: pixel_width as i32,
                    height: -(pixel_height as i32),
                    planes: 1,
                    bit_count: 32,
                    compression: BI_RGB,
                    size_image: 0,
                    x_pixels_per_meter: 0,
                    y_pixels_per_meter: 0,
                    colors_used: 0,
                    colors_important: 0,
                },
                colors: [0; 4],
            },
            dest_width,
            dest_height,
        })
    }

    fn update(&self, frame: &Frame) {
        for (pixel, &Color(red, green, blue)) in
            self.pixels.borrow_mut().iter_mut().zip(frame.pixels())
        {
            *pixel = u32::from_le_bytes([blue, green, red, 0]);
        }
    }

    fn paint(&self, hdc: Hdc) {
        // Win32 may send synchronous messages; the callback
        // only reads the buffer, never mutates it.
        if let Ok(pixels) = self.pixels.try_borrow() {
            unsafe {
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    self.dest_width,
                    self.dest_height,
                    0,
                    0,
                    self.info.header.width,
                    -self.info.header.height,
                    pixels.as_ptr().cast(),
                    &self.info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }
    }
}

struct Window(Hwnd);

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                RemovePropW(self.0, BITMAP_PROPERTY.as_ptr());
                DestroyWindow(self.0);
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wparam: WParam,
    lparam: LParam,
) -> isize {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut paint = PaintStruct::default();
                let hdc = BeginPaint(hwnd, &mut paint);
                if !hdc.is_null() {
                    let bitmap = GetPropW(hwnd, BITMAP_PROPERTY.as_ptr()).cast::<Bitmap>();
                    // run keeps the bitmap until the window removes the property.
                    if let Some(bitmap) = bitmap.as_ref() {
                        bitmap.paint(hdc);
                    }
                    EndPaint(hwnd, &paint);
                }
                0
            }
            WM_DESTROY => {
                if !GetPropW(hwnd, BITMAP_PROPERTY.as_ptr()).is_null() {
                    PostQuitMessage(0);
                }
                0
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, BITMAP_PROPERTY.as_ptr());
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // Text reaches the Runtime through the loop's
            // WM_CHAR path only; swallowing WM_UNICHAR here
            // prevents the same character arriving twice.
            // Dead-key presses emit nothing (the OS holds
            // the pending composition until WM_CHAR).
            WM_UNICHAR | WM_DEADCHAR => 0,
            // Alt-key pass-throughs reach here through
            // DispatchMessage; mnemonics stay with the OS.
            WM_SYSCHAR => DefWindowProcW(hwnd, msg, wparam, lparam),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn register_class(instance: Instance, name: &[u16]) -> io::Result<()> {
    static REGISTRATION: OnceLock<Result<(), i32>> = OnceLock::new();
    match *REGISTRATION.get_or_init(|| {
        let class = WindowClass {
            style: 0,
            proc: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: ptr::null_mut(),
            cursor: unsafe { LoadCursorW(ptr::null_mut(), ptr::without_provenance(IDC_ARROW)) },
            background: ptr::null_mut(),
            menu_name: ptr::null(),
            class_name: name.as_ptr(),
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
        } else {
            Ok(())
        }
    }) {
        Ok(()) => Ok(()),
        Err(code) => Err(io::Error::from_raw_os_error(code)),
    }
}

fn scaled_extent(extent: usize, scale: usize) -> io::Result<i32> {
    extent
        .checked_mul(scale)
        .filter(|&pixels| (1..=i16::MAX as usize).contains(&pixels))
        .map(|pixels| pixels as i32)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid Win32 dimensions"))
}

/// Pure WM_SIZE translation outcome (KCP.01B, unit-tested
/// on Windows): apply the metrics, or suspend presentation
/// without touching the frame.
enum SizeTransition {
    Apply(SurfaceMetrics),
    Suspend,
}

/// Translates a `WM_SIZE` wParam plus the *actual* client
/// extent (from `GetClientRect`, never the packed lParam or
/// the outer window rectangle) into a surface transition.
///
/// Minimized windows and zero-sized client areas suspend:
/// no zero-sized framebuffer or bitmap is ever allocated
/// for them, and application state is untouched. Density
/// remains the configured `scale` (the same conversion the
/// startup path used); per-monitor DPI policy is KCP.01C.
fn size_transition(wparam: usize, client: (i32, i32), scale: usize) -> SizeTransition {
    if wparam == SIZE_MINIMIZED {
        return SizeTransition::Suspend;
    }
    // SIZE_RESTORED and SIZE_MAXIMIZED both present at the
    // client size; the client rectangle below is the
    // authority either way.
    let _presenting_size = wparam == SIZE_RESTORED || wparam == SIZE_MAXIMIZED;
    let (width, height) = client;
    if width <= 0 || height <= 0 {
        return SizeTransition::Suspend;
    }
    match SurfaceMetrics::new(width as usize, height as usize, scale as f32) {
        Ok(metrics) => SizeTransition::Apply(metrics),
        // Invalid requested density (e.g. scale 0 through the
        // host API): treat the surface as unavailable rather
        // than failing the message loop.
        Err(_) => SizeTransition::Suspend,
    }
}

/// Current drawable client extent. A failed query reports
/// `(0, 0)`, which `size_transition` classifies as suspend.
///
/// # Safety invariants
///
/// `hwnd` is the live window created and owned by `run`;
/// the rectangle outlives the call.
fn client_extent(hwnd: Hwnd) -> (i32, i32) {
    let mut rect = Rect::default();
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return (0, 0);
    }
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// Applies the current client metrics through the single
/// canonical surface path (`Runtime::resize_surface`):
/// recreates the presentation bitmap in place when (and
/// only when) the surface actually changed, and tracks
/// presentation suspension separately from application
/// lifetime. Used by WM_SIZE, WM_DPICHANGED and the
/// post-creation reconciliation with the same semantics.
fn reconcile_client_surface<A: Application>(
    runtime: &mut Runtime<A>,
    bitmap: &mut Bitmap,
    hwnd: Hwnd,
    scale: usize,
    suspended: &mut bool,
) -> io::Result<EventOutcome> {
    match size_transition(SIZE_RESTORED, client_extent(hwnd), scale) {
        SizeTransition::Apply(metrics) => {
            *suspended = false;
            let outcome = runtime.resize_surface(metrics)?;
            if outcome.render_needed {
                // In-place replacement: the window property
                // keeps pointing at this allocation, and the
                // old pixel buffer drops with the assignment
                // (no stale pointer, no stretching of the old
                // frame into the new client area).
                *bitmap = Bitmap::new(runtime.frame(), scale)?;
            }
            Ok(outcome)
        }
        SizeTransition::Suspend => {
            *suspended = true;
            Ok(EventOutcome::default())
        }
    }
}

/// Decodes one wheel message's whole-notch steps from the
/// wParam high word, carrying sub-notch remainders across
/// events (KCP.01G follow-up: high-resolution wheels emit
/// fractional deltas that must not be dropped). One notch
/// is 120 delta units (WinUser.h).
fn wheel_steps(wparam: usize, remainder: &mut i32) -> i32 {
    let delta = ((wparam >> 16) as u16 as i16) as i32;
    let total = *remainder + delta;
    let steps = total / 120;
    *remainder = total - steps * 120;
    steps
}

/// Logical pixels per wheel notch, mirroring the Linux
/// host's `WHEEL_STEP` so both hosts scroll identically.
const WHEEL_STEP_LOGICAL_PX: isize = 18;

fn pointer_position(position: LParam, scale: usize) -> (usize, usize) {
    // Win32 packs X and Y as signed 16-bit integers.
    let coordinate =
        |signed: i16| usize::try_from(signed).map_or(usize::MAX, |value| value / scale);
    (
        coordinate(position as i16),
        coordinate((position >> 16) as i16),
    )
}

/// Upper bound (UTF-16 code units) honored by the
/// clipboard provider in both directions.
const MAX_CLIPBOARD_UNITS: usize = 262_144;

/// Modifier snapshot for the message being processed.
/// `GetKeyState` reflects the queue state at retrieval,
/// which is the state the current message belongs to.
fn key_modifiers_snapshot() -> KeyModifiers {
    let down = |vk: i32| unsafe { GetKeyState(vk) } < 0;
    modifiers_from_states(
        down(0x10),               // VK_SHIFT
        down(0x11),               // VK_CONTROL
        down(0x12),               // VK_MENU
        down(0x5b) || down(0x5c), // VK_LWIN / VK_RWIN
        down(0xa5),               // VK_RMENU: AltGr on international layouts
    )
}

/// Committed IME result string for the current
/// composition, if any (WIN-01 narrow IME scope: only
/// `GCS_RESULTSTR` commits are consumed; in-progress
/// composition display stays deferred). Bounded read.
fn ime_result_text(hwnd: Hwnd) -> Option<String> {
    unsafe {
        let context = ImmGetContext(hwnd);
        if context.is_null() {
            return None;
        }
        let needed = ImmGetCompositionStringW(context, GCS_RESULTSTR as u32, ptr::null_mut(), 0);
        let text = if needed > 0 && needed <= 16_384 {
            let mut buffer = vec![0u8; needed as usize];
            let copied = ImmGetCompositionStringW(
                context,
                GCS_RESULTSTR as u32,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            );
            if copied > 0 {
                buffer.truncate(copied as usize);
                Some(decode_utf16le_bytes(&buffer))
            } else {
                None
            }
        } else {
            None
        };
        ImmReleaseContext(hwnd, context);
        text
    }
}

/// `CF_UNICODETEXT` clipboard provider with correct
/// ownership: after a successful `SetClipboardData` the
/// system owns the handle (never freed here); on failure
/// the handle is freed. Reads are size-bounded.
struct WinClipboard;

impl Clipboard for WinClipboard {
    fn set_text(&self, text: &str) {
        let units = truncate_utf16_units(text, MAX_CLIPBOARD_UNITS);
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, (units.len() + 1) * 2);
            if handle.is_null() {
                return;
            }
            let locked = GlobalLock(handle).cast::<u16>();
            if locked.is_null() {
                GlobalFree(handle);
                return;
            }
            ptr::copy_nonoverlapping(units.as_ptr(), locked, units.len());
            *locked.add(units.len()) = 0;
            GlobalUnlock(handle);
            if OpenClipboard(ptr::null_mut()) == 0 {
                GlobalFree(handle);
                return;
            }
            EmptyClipboard();
            if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                // Ownership stayed with us: free it.
                GlobalFree(handle);
            }
            CloseClipboard();
        }
    }

    fn get_text(&self) -> Option<String> {
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return None;
            }
            if OpenClipboard(ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                CloseClipboard();
                return None;
            }
            let locked = GlobalLock(handle).cast::<u16>();
            if locked.is_null() {
                CloseClipboard();
                return None;
            }
            let capacity = (GlobalSize(handle) / 2).min(MAX_CLIPBOARD_UNITS);
            let slice = std::slice::from_raw_parts(locked, capacity);
            let end = slice
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(slice.len());
            let text = String::from_utf16_lossy(&slice[..end]);
            GlobalUnlock(handle);
            CloseClipboard();
            Some(text)
        }
    }
}

/// Opens a Win32 window on the UI thread and processes its
/// messages until close. After an input event the
/// application may update state and return a new view.
pub fn run<A: Application>(config: AppConfig, application: A, scale: usize) -> io::Result<()> {
    let title: Vec<_> = config
        .title()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect();
    // KCP.01B: the Runtime is constructed before the window
    // (as in KCP.01A) at the requested size, then reconciled
    // against the actual client rectangle immediately after
    // creation below — creation-time WM_SIZE notifications
    // go to the window procedure, so no pending-metrics
    // state is needed and no global Runtime pointer exists.
    // Density remains the configured scale conversion
    // (metrics at density 1.0 for the requested logical
    // size, exactly as before); per-monitor DPI policy is
    // KCP.01C.
    let (logical_width, logical_height) = config.dimensions();
    let surface = SurfaceMetrics::new(logical_width, logical_height, 1.0)?;
    // KCP.01D provenance (diagnostics only): the density
    // stays the configured scale; explicitness decides
    // the label. Native DPI policy remains KCP.01E.
    let density_source = if config.scale_explicit() {
        DensitySource::ExplicitOverride
    } else {
        DensitySource::Fallback
    };
    let mut runtime = Runtime::new_with_surface_and_density_source(
        config,
        application,
        surface,
        density_source,
        None,
        crate::widgets::WindowInsets::ZERO,
    )?;
    crate::app::discover_fallback_fonts(&mut runtime);
    let class: Vec<_> = "Kairux.Surface.1".encode_utf16().chain([0]).collect();
    // Boxed so resize recreation keeps the allocation the
    // window property points at (KCP.01B presentation resize).
    let mut bitmap = Box::new(Bitmap::new(runtime.frame(), scale)?);
    bitmap.update(runtime.frame());

    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    if instance.is_null() {
        return Err(io::Error::last_os_error());
    }
    register_class(instance, &class)?;
    let mut rect = Rect {
        right: bitmap.dest_width,
        bottom: bitmap.dest_height,
        ..Rect::default()
    };
    if unsafe { AdjustWindowRectEx(&mut rect, STYLE, 0, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _window = Window(hwnd);
    let bitmap_ptr = ptr::from_ref(bitmap.as_ref()).cast_mut().cast();
    if unsafe { SetPropW(hwnd, BITMAP_PROPERTY.as_ptr(), bitmap_ptr) } == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };
    // Initial reconciliation (KCP.01B): apply the actual
    // client metrics now, before the message loop. If the
    // window system assigned a different client size than
    // requested, this performs the one correction rebuild
    // through the canonical path; identical metrics are a
    // duplicate no-op.
    let mut surface_suspended = false;
    let initial = reconcile_client_surface(
        &mut runtime,
        &mut bitmap,
        hwnd,
        scale,
        &mut surface_suspended,
    )?;
    if initial.render_needed && !surface_suspended {
        runtime.render()?;
        bitmap.update(runtime.frame());
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }

    // Single clipboard contract (WIN-01): the Runtime
    // resolves Ctrl+C/X/V centrally against this provider.
    runtime.provide_service(std::sync::Arc::new(ClipboardService(std::sync::Arc::new(
        WinClipboard,
    ))));
    // Pending high surrogate across WM_CHAR messages.
    let mut surrogates = SurrogateState::default();
    // Sub-notch wheel remainders (KCP.01G follow-up).
    let mut wheel_remainder: i32 = 0;
    let mut wheel_h_remainder: i32 = 0;

    let mut message = Message::default();
    loop {
        match unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } {
            -1 => return Err(io::Error::last_os_error()),
            0 => return Ok(()),
            _ => {}
        }
        let outcome = match (message.hwnd == hwnd, message.message) {
            (true, WM_SETFOCUS) => {
                surrogates.reset();
                runtime.set_window_focused(true);
                Ok(EventOutcome::default())
            }
            (true, WM_KILLFOCUS) => {
                surrogates.reset();
                runtime.set_window_focused(false);
                Ok(EventOutcome::default())
            }
            (true, WM_SIZE) => {
                // Authoritative metrics come from
                // GetClientRect inside the transition, never
                // from the packed lParam (16-bit fields) or
                // the outer window rectangle. Minimized or
                // zero-sized clients suspend presentation
                // only; application state and tasks continue.
                match size_transition(message.wparam, client_extent(hwnd), scale) {
                    SizeTransition::Suspend => {
                        surface_suspended = true;
                        Ok(EventOutcome::default())
                    }
                    SizeTransition::Apply(metrics) => {
                        surface_suspended = false;
                        let outcome = runtime.resize_surface(metrics)?;
                        if outcome.render_needed {
                            *bitmap = Bitmap::new(runtime.frame(), scale)?;
                        }
                        Ok(outcome)
                    }
                }
            }
            (true, WM_DPICHANGED) => {
                // Minimum plumbing (KCP.01B): honor the
                // OS-suggested rectangle, then reconcile the
                // actual client metrics at the unchanged
                // effective density. This process declares no
                // DPI-awareness context (pre-existing), so
                // per-monitor fractional density and pointer
                // parity remain KCP.01C work; no system-wide
                // or post-creation awareness transition is
                // attempted.
                //
                // SAFETY: WM_DPICHANGED lParam is a pointer to
                // the suggested RECT owned by the message, per
                // WinUser.h; it is read synchronously here.
                let suggested = unsafe { &*(message.lparam as *const Rect) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                reconcile_client_surface(
                    &mut runtime,
                    &mut bitmap,
                    hwnd,
                    scale,
                    &mut surface_suspended,
                )
            }
            (true, WM_KEYDOWN | WM_SYSKEYDOWN) => {
                let vk = message.wparam as u32;
                let modifiers = key_modifiers_snapshot();
                // Key repeat arrives as repeated WM_KEYDOWN
                // messages and is dispatched like any press;
                // the Runtime owns repeat semantics.
                match classify(vk, modifiers) {
                    KeyAction::PassThrough => {
                        // System shortcuts (Alt+F4, Alt+Space,
                        // Windows-key combos): default OS
                        // processing, no translation by us.
                        unsafe {
                            DispatchMessageW(&message);
                        }
                        Ok(EventOutcome::default())
                    }
                    KeyAction::Control(code) => {
                        surrogates.reset();
                        runtime.dispatch(Event::Key {
                            chord: KeyChord { code, modifiers },
                        })
                    }
                    KeyAction::TypedChar(ch) => {
                        surrogates.reset();
                        runtime.dispatch(Event::Key {
                            chord: KeyChord {
                                code: KeyCode::Char(ch),
                                modifiers,
                            },
                        })
                    }
                    KeyAction::Text => {
                        // Let the OS layout engine produce
                        // WM_CHAR/WM_DEADCHAR (dead-key
                        // composition included); the queued
                        // WM_CHAR becomes the text action.
                        unsafe {
                            TranslateMessage(&message);
                        }
                        Ok(EventOutcome::default())
                    }
                    KeyAction::None => Ok(EventOutcome::default()),
                }
            }
            (true, WM_KEYUP | WM_SYSKEYUP) => {
                // The Runtime contract has no release event;
                // modifiers are re-snapshotted per press.
                Ok(EventOutcome::default())
            }
            (true, WM_CHAR) => {
                let unit = message.wparam as u16;
                if unit < 0x20 {
                    // Control bytes never insert text; the
                    // named keys were handled at WM_KEYDOWN
                    // and intentionally not translated.
                    surrogates.reset();
                    Ok(EventOutcome::default())
                } else {
                    match surrogates.feed(unit) {
                        Some(ch) => {
                            let modifiers = key_modifiers_snapshot();
                            runtime.dispatch(Event::Key {
                                chord: KeyChord {
                                    code: KeyCode::Char(ch),
                                    modifiers,
                                },
                            })
                        }
                        None => Ok(EventOutcome::default()),
                    }
                }
            }
            (true, WM_DEADCHAR) => Ok(EventOutcome::default()),
            (true, WM_UNICHAR) => Ok(EventOutcome::default()),
            (true, WM_IME_STARTCOMPOSITION) => {
                surrogates.reset();
                Ok(EventOutcome::default())
            }
            (true, WM_IME_COMPOSITION) => {
                if message.lparam & GCS_RESULTSTR != 0
                    && let Some(text) = ime_result_text(hwnd)
                    && !text.is_empty()
                {
                    runtime.dispatch(Event::TextInput(text))
                } else {
                    Ok(EventOutcome::default())
                }
            }
            (true, WM_IME_ENDCOMPOSITION) => Ok(EventOutcome::default()),
            (true, WM_LBUTTONDOWN) => {
                unsafe { SetCapture(hwnd) };
                let (x, y) = pointer_position(message.lparam, scale);
                runtime.dispatch(Event::PointerDown {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })
            }
            (true, WM_LBUTTONUP) => {
                let captured = unsafe { GetCapture() } == hwnd;
                let (x, y) = if captured {
                    unsafe { ReleaseCapture() };
                    pointer_position(message.lparam, scale)
                } else {
                    (usize::MAX, usize::MAX)
                };
                runtime.dispatch(Event::PointerUp {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })
            }
            (true, WM_MOUSEWHEEL) | (true, WM_MOUSEHWHEEL) => {
                // KCP.01G follow-up: mouse wheel parity with
                // the Linux host. lParam is in SCREEN
                // coordinates; convert to client first.
                let horizontal = message.message == WM_MOUSEHWHEEL;
                let remainder = if horizontal {
                    &mut wheel_h_remainder
                } else {
                    &mut wheel_remainder
                };
                let steps = wheel_steps(message.wparam, remainder);
                if steps == 0 {
                    Ok(EventOutcome::default())
                } else {
                    let mut point = Point {
                        x: message.lparam as i32,
                        y: (message.lparam >> 16) as i32,
                    };
                    // SAFETY: `point` is a stack local;
                    // `hwnd` is the owned window.
                    let inside = unsafe { ScreenToClient(hwnd, &mut point) } != 0
                        && point.x >= 0
                        && point.y >= 0;
                    if !inside {
                        Ok(EventOutcome::default())
                    } else {
                        // Sign mirrors Linux X11: wheel away
                        // (positive delta) scrolls content up
                        // (negative Event delta); horizontal
                        // wheel right (positive) scrolls right.
                        let vertical = if horizontal {
                            0
                        } else {
                            (-steps as isize) * WHEEL_STEP_LOGICAL_PX
                        };
                        let horizontal_delta = if horizontal {
                            (steps as isize) * WHEEL_STEP_LOGICAL_PX
                        } else {
                            0
                        };
                        runtime.dispatch(Event::Scroll {
                            x: (point.x as usize) / scale,
                            y: (point.y as usize) / scale,
                            delta: vertical,
                            horizontal_delta,
                        })
                    }
                }
            }
            _ => {
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                Ok(EventOutcome::default())
            }
        }?;
        // While the surface is suspended (minimized or
        // zero-sized) nothing is presented and no bitmap is
        // touched; the Runtime and tasks keep their own
        // lifecycle. Restoration clears the flag via WM_SIZE
        // and the reconciled outcome repaints below.
        let repaint = outcome.render_needed && !surface_suspended;
        if repaint {
            runtime.render()?;
            bitmap.update(runtime.frame());
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }
}

/// KCP.01B WM_SIZE translation contracts. These run only on
/// Windows; they pin the pure classification the message
/// loop applies per notification.
#[cfg(test)]
mod size_transition_tests {
    use super::{
        SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, SizeTransition, pointer_position,
        size_transition, wheel_steps,
    };

    /// KCP.01C: LGWORD-packed client coordinates convert
    /// by floor division with the configured scale — the
    /// same density the surface metrics carry.
    #[test]
    fn pointer_position_truncates_by_scale() {
        // lParam packs signed 16-bit x (low word), y (high).
        let packed = |x: i16, y: i16| -> isize {
            ((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize
        };
        assert_eq!(pointer_position(packed(0, 0), 2), (0, 0));
        assert_eq!(pointer_position(packed(1272, 801), 2), (636, 400));
        assert_eq!(pointer_position(packed(-1, 10), 1).0, usize::MAX);
        assert_eq!(pointer_position(packed(100, 100), 1), (100, 100));
    }

    #[test]
    fn minimized_suspends_even_with_stale_extent() {
        assert!(matches!(
            size_transition(SIZE_MINIMIZED, (800, 600), 1),
            SizeTransition::Suspend
        ));
    }

    #[test]
    fn zero_client_suspends_without_allocation() {
        assert!(matches!(
            size_transition(SIZE_RESTORED, (0, 0), 1),
            SizeTransition::Suspend
        ));
        assert!(matches!(
            size_transition(SIZE_RESTORED, (800, 0), 1),
            SizeTransition::Suspend
        ));
    }

    #[test]
    fn restored_and_maximized_apply_client_metrics() {
        for wparam in [SIZE_RESTORED, SIZE_MAXIMIZED] {
            match size_transition(wparam, (1024, 768), 1) {
                SizeTransition::Apply(metrics) => {
                    assert_eq!(metrics.physical_width(), 1024);
                    assert_eq!(metrics.physical_height(), 768);
                    assert_eq!(metrics.density(), 1.0);
                    assert_eq!(metrics.logical_dimensions(), (1024, 768));
                }
                SizeTransition::Suspend => panic!("valid client area must apply"),
            }
        }
    }

    #[test]
    fn scaled_density_uses_config_scale() {
        match size_transition(SIZE_RESTORED, (1600, 900), 2) {
            SizeTransition::Apply(metrics) => {
                assert_eq!(metrics.density(), 2.0);
                assert_eq!(metrics.logical_dimensions(), (800, 450));
            }
            SizeTransition::Suspend => panic!("valid client area must apply"),
        }
    }

    #[test]
    fn wheel_steps_accumulate_sub_notch_deltas() {
        let encode = |delta: i16| (delta as u16 as usize) << 16;
        let mut remainder = 0i32;
        assert_eq!(wheel_steps(encode(120), &mut remainder), 1);
        assert_eq!(wheel_steps(encode(60), &mut remainder), 0);
        assert_eq!(wheel_steps(encode(60), &mut remainder), 1);
        assert_eq!(wheel_steps(encode(-120), &mut remainder), -1);
        assert_eq!(wheel_steps(encode(-240), &mut remainder), -2);
        assert_eq!(remainder, 0);
    }

    #[test]
    fn zero_scale_suspends_instead_of_panicking() {
        assert!(matches!(
            size_transition(SIZE_RESTORED, (800, 600), 0),
            SizeTransition::Suspend
        ));
    }
}
