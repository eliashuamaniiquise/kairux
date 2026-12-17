//! AppKit window and presentation of the Kairux buffer via NSImageView.
mod objc;

use std::{io, ptr};

use crate::runtime::{AppConfig, Application, Event, PointerButton, Runtime, SurfaceMetrics};
use crate::{Color, Frame};
use objc::*;

const WINDOW_STYLE: usize = (1 << 0) | (1 << 1) | (1 << 2); // Titled, closable, miniaturizable.
const BACKING_BUFFERED: usize = 2;
const ACTIVATION_REGULAR: isize = 0;
const LEFT_MOUSE_DOWN: usize = 1;
const LEFT_MOUSE_UP: usize = 2;

struct Object(Id);

impl Object {
    /// Owns an `alloc`/`init` pair (PLA-03/H-13): when init
    /// fails (`nil` result), the `alloc` object's +1 retain
    /// is released instead of leaking one reference per
    /// failed initialization. Messaging `nil` is a no-op in
    /// Objective-C, so a failed alloc is also safe here.
    fn own_init(allocated: Id, initialized: Id, message: &'static str) -> io::Result<Self> {
        if initialized.is_null() {
            // SAFETY: `allocated` came from `alloc` (+1) or
            // is nil (messaging nil is a no-op).
            unsafe { send!(allocated, c"release" => ()) };
            Err(io::Error::other(message))
        } else {
            Ok(Self(initialized))
        }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // Object instances come from alloc/init or new.
        unsafe { send!(self.0, c"release" => ()) };
    }
}

struct Pool(Id);

impl Pool {
    fn new() -> Self {
        unsafe { Self(send!(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"new" => Id)) }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { send!(self.0, c"drain" => ()) };
    }
}

fn scaled_extent(extent: usize, scale: usize) -> io::Result<usize> {
    extent
        .checked_mul(scale)
        .filter(|&points| (1..=i16::MAX as usize).contains(&points))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "dimensiones AppKit inválidas"))
}

fn present(view: Id, frame: &Frame, size: Size) -> io::Result<()> {
    let width = size.width as usize;
    let height = size.height as usize;
    let stride = width * 4;
    let byte_count = stride * height;
    // AppKit reserves and owns the RGBA rows. The representation keeps its buffer alive.
    let bitmap = unsafe {
        let allocated = send!(objc_getClass(c"NSBitmapImageRep".as_ptr()), c"alloc" => Id);
        Object::own_init(
            allocated,
            send!(allocated,
                c"initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bytesPerRow:bitsPerPixel:" => Id,
                ptr::null_mut() => *mut *mut u8,
                width as isize => isize,
                height as isize => isize,
                8 => isize,
                4 => isize,
                YES => Bool,
                NO => Bool,
                NSDeviceRGBColorSpace => Id,
                stride as isize => isize,
                32 => isize,
            ),
            "could not create the AppKit bitmap",
        )?
    };
    let data = unsafe { send!(bitmap.0, c"bitmapData" => *mut u8) };
    if data.is_null() {
        return Err(io::Error::other("AppKit no reservó los píxeles"));
    }
    let output = unsafe { std::slice::from_raw_parts_mut(data, byte_count) };
    let (source_width, source_height) = frame.pixel_dimensions();
    for (y, row) in output.chunks_exact_mut(stride).enumerate() {
        let source = &frame.pixels()[y * source_height / height * source_width..][..source_width];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let Color(r, g, b) = source[x * source_width / width];
            *pixel = [r, g, b, 255];
        }
    }
    unsafe {
        let allocated = send!(objc_getClass(c"NSImage".as_ptr()), c"alloc" => Id);
        let image = Object::own_init(
            allocated,
            send!(allocated, c"initWithSize:" => Id, size => Size),
            "could not create the AppKit image",
        )?;
        send!(image.0, c"addRepresentation:" => (), bitmap.0 => Id);
        send!(view, c"setImage:" => (), image.0 => Id);
    }
    Ok(())
}

fn pointer_position(point: Point, size: Size, scale: usize) -> (usize, usize) {
    let coordinate = |position: f64, extent: f64| {
        if position >= 0.0 && position < extent {
            position as usize / scale
        } else {
            usize::MAX
        }
    };
    // AppKit counts Y from the bottom edge of the window.
    (
        coordinate(point.x, size.width),
        coordinate(size.height - point.y, size.height),
    )
}

fn event_loop(
    app: Id,
    window: Id,
    mut handle_event: impl FnMut(Id, usize, bool) -> io::Result<bool>,
) -> io::Result<()> {
    let deadline = unsafe { send!(objc_getClass(c"NSDate".as_ptr()), c"distantFuture" => Id) };
    loop {
        let _pool = Pool::new();
        unsafe {
            let visible = send!(window, c"isVisible" => Bool) != NO;
            let minimized = send!(window, c"isMiniaturized" => Bool) != NO;
            let hidden = send!(app, c"isHidden" => Bool) != NO;
            if !visible && !minimized && !hidden {
                return Ok(());
            }

            let event = send!(
                app, c"nextEventMatchingMask:untilDate:inMode:dequeue:" => Id,
                usize::MAX => usize, deadline => Id, NSDefaultRunLoopMode => Id, YES => Bool,
            );
            if !event.is_null() {
                let kind = send!(event, c"type" => usize);
                let handled = matches!(kind, LEFT_MOUSE_DOWN | LEFT_MOUSE_UP)
                    && handle_event(event, kind, send!(event, c"window" => Id) == window)?;
                if !handled {
                    send!(app, c"sendEvent:" => (), event => Id);
                }
            }
            send!(app, c"updateWindows" => ());
        }
    }
}

/// Opens an AppKit window on the main thread and delivers clicks to the engine.
pub fn run<A: Application>(config: AppConfig, application: A, scale: usize) -> io::Result<()> {
    let title = config.title().to_owned();
    if unsafe { pthread_main_np() } == 0 {
        return Err(io::Error::other("AppKit requires the main thread"));
    }
    // KCP.01A adapter: this host does not yet install a
    // resize delegate or read backingScaleFactor (deferred
    // to KCP.01B), so the window is created at the requested
    // size and that size is the actual surface by
    // construction. Construct the Runtime against explicit
    // surface metrics (density 1.0, exactly as before) so
    // the shared contract holds.
    let (width, height) = config.dimensions();
    let surface = SurfaceMetrics::new(width, height, 1.0)?;
    let mut runtime = Runtime::new_with_surface_metrics(config, application, surface)?;
    crate::app::discover_fallback_fonts(&mut runtime);
    let size = Size {
        width: scaled_extent(width, scale)? as f64,
        height: scaled_extent(height, scale)? as f64,
    };
    let rect = Rect {
        origin: Point { x: 0.0, y: 0.0 },
        size,
    };
    let _pool = Pool::new();

    // AppKit owns NSApplication; the window and view have local owners.
    let (app, window, view) = unsafe {
        let app = send!(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication" => Id);
        if app.is_null()
            || send!(app, c"setActivationPolicy:" => Bool, ACTIVATION_REGULAR => isize) == NO
        {
            return Err(io::Error::other("could not start AppKit"));
        }
        send!(app, c"finishLaunching" => ());
        let allocated = send!(objc_getClass(c"NSWindow".as_ptr()), c"alloc" => Id);
        let window = Object::own_init(
            allocated,
            send!(allocated, c"initWithContentRect:styleMask:backing:defer:" => Id,
                rect => Rect, WINDOW_STYLE => usize, BACKING_BUFFERED => usize, NO => Bool,
            ),
            "could not create the AppKit window",
        )?;
        send!(window.0, c"setReleasedWhenClosed:" => (), NO => Bool);
        let label = send!(
            objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:" => Id,
            title.as_ptr() => *const std::ffi::c_char,
        );
        if !label.is_null() {
            send!(window.0, c"setTitle:" => (), label => Id);
        }
        let allocated = send!(objc_getClass(c"NSImageView".as_ptr()), c"alloc" => Id);
        let view = Object::own_init(
            allocated,
            send!(allocated, c"initWithFrame:" => Id, rect => Rect),
            "could not create the AppKit view",
        )?;
        send!(window.0, c"setContentView:" => (), view.0 => Id);
        (app, window, view)
    };

    present(view.0, runtime.frame(), size)?;
    unsafe {
        send!(window.0, c"center" => ());
        send!(window.0, c"makeKeyAndOrderFront:" => (), ptr::null_mut() => Id);
        send!(app, c"activateIgnoringOtherApps:" => (), YES => Bool);
    }
    let result = event_loop(app, window.0, |event, kind, belongs_to_window| {
        let key = unsafe { send!(window.0, c"isKeyWindow" => Bool) } != NO;
        let (x, y) = if belongs_to_window && key {
            let point = unsafe { send!(event, c"locationInWindow" => Point) };
            pointer_position(point, size, scale)
        } else {
            (usize::MAX, usize::MAX)
        };
        let repaint = if kind == LEFT_MOUSE_DOWN {
            runtime
                .dispatch(Event::PointerDown {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })?
                .render_needed
        } else {
            runtime
                .dispatch(Event::PointerUp {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })?
                .render_needed
        };
        if repaint {
            runtime.render()?;
            present(view.0, runtime.frame(), size)?;
        }
        // Content clicks belong to Kairux. AppKit keeps the window frame,
        // title-bar controls, and activation.
        Ok(x != usize::MAX && y != usize::MAX)
    });
    unsafe { send!(window.0, c"orderOut:" => (), ptr::null_mut() => Id) };
    result
}
