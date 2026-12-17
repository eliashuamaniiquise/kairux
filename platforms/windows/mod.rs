//! Native Win32 window with GDI RGB-buffer presentation
//! and native-input translation (WIN-01): the host owns
//! message pumping and Win32 translation only; editing,
//! focus and shortcut resolution stay in the Runtime,
//! mirroring the Linux adapter contract.
mod win32;

use std::{cell::RefCell, io, ptr, sync::OnceLock};

use crate::editing::{Clipboard, ClipboardService};
use crate::runtime::{
    AppConfig, Application, Event, EventOutcome, KeyChord, KeyCode, KeyModifiers, PointerButton,
    Runtime, SurfaceMetrics,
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
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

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
    // KCP.01A adapter: this host does not yet propagate
    // WM_SIZE/WM_DPICHANGED (deferred to KCP.01B), so the
    // window is created at the requested size and that size
    // is the actual surface by construction. Construct the
    // Runtime against explicit surface metrics (density 1.0,
    // exactly as before) so the shared contract holds and a
    // future host-first geometry query slots in here.
    let (logical_width, logical_height) = config.dimensions();
    let surface = SurfaceMetrics::new(logical_width, logical_height, 1.0)?;
    let mut runtime = Runtime::new_with_surface_metrics(config, application, surface)?;
    crate::app::discover_fallback_fonts(&mut runtime);
    let class: Vec<_> = "Kairux.Surface.1".encode_utf16().chain([0]).collect();
    let bitmap = Bitmap::new(runtime.frame(), scale)?;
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
    let bitmap_ptr = ptr::from_ref(&bitmap).cast_mut().cast();
    if unsafe { SetPropW(hwnd, BITMAP_PROPERTY.as_ptr(), bitmap_ptr) } == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };

    // Single clipboard contract (WIN-01): the Runtime
    // resolves Ctrl+C/X/V centrally against this provider.
    runtime.provide_service(std::sync::Arc::new(ClipboardService(std::sync::Arc::new(
        WinClipboard,
    ))));
    // Pending high surrogate across WM_CHAR messages.
    let mut surrogates = SurrogateState::default();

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
            _ => {
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                Ok(EventOutcome::default())
            }
        }?;
        let repaint = outcome.render_needed;
        if repaint {
            runtime.render()?;
            bitmap.update(runtime.frame());
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }
}
