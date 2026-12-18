//! AppKit window and presentation of the Kairux buffer via NSImageView.
mod objc;

use std::{io, ptr};

use crate::runtime::{
    AppConfig, Application, DensitySource, Event, PointerButton, Runtime, SurfaceMetrics,
};
use crate::{Color, Frame};
use objc::*;

// Titled, closable, miniaturizable, resizable
// (NSResizableWindowMask, KCP.01B): without bit 3 AppKit
// never offers interactive resizing.
const WINDOW_STYLE: usize = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3);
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
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid AppKit dimensions"))
}

fn present(view: Id, frame: &Frame, size: Size) -> io::Result<()> {
    let width = size.width as usize;
    let height = size.height as usize;
    if width == 0 || height == 0 {
        // Temporarily unavailable surface: keep the last
        // presented image; never allocate a zero-sized rep.
        return Ok(());
    }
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

/// Converts AppKit points to logical coordinates with the
/// *current effective density* (KCP.01B: previously the
/// configured integer scale, which disagrees with the
/// surface whenever backing scale differs from it).
fn pointer_position(point: Point, size: Size, density: f32) -> (usize, usize) {
    let coordinate = |position: f64, extent: f64| {
        if position >= 0.0 && position < extent && density > 0.0 {
            (position / f64::from(density)) as usize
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

/// Pure content-points → [`SurfaceMetrics`] conversion
/// (KCP.01B, unit-tested): physical size is the AppKit
/// point size scaled by the actual backing scale factor,
/// rounded; logical size then derives by the shared frame
/// rule. An unusable backing scale (non-finite, zero, or
/// beyond the supported bound) falls back to the
/// configured scale.
fn metrics_from_content(
    size: Size,
    backing_scale: f64,
    fallback_scale: usize,
) -> io::Result<SurfaceMetrics> {
    if !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 0.0
        || size.height <= 0.0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "AppKit content size must be positive",
        ));
    }
    let backing_ok = backing_scale.is_finite()
        && backing_scale > 0.0
        && backing_scale <= f64::from(SurfaceMetrics::MAX_DENSITY);
    let density_source = if backing_ok {
        backing_scale
    } else {
        fallback_scale as f64
    };
    let to_physical = |points: f64| (points * density_source).round() as usize;
    SurfaceMetrics::new(
        to_physical(size.width),
        to_physical(size.height),
        density_source as f32,
    )
}

/// Current content-area size in AppKit points.
///
/// # Safety invariants
///
/// `window` is the live `NSWindow` owned by `run`, queried
/// on the main thread. ABI: `NSRect` is 32 bytes — on
/// x86_64 macOS (SysV) it is returned through a hidden
/// sret pointer, on arm64 it is returned in registers;
/// each form calls `objc_msgSend` with exactly that
/// signature. Other architectures report a zero size,
/// which the caller classifies as unavailable.
fn content_size(window: Id) -> Size {
    #[cfg(target_arch = "x86_64")]
    {
        let mut rect = Rect {
            origin: Point { x: 0.0, y: 0.0 },
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        };
        // SAFETY: same address-of-objc_msgSend cast the
        // `send!` macro performs, here with the sret form.
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
        // SAFETY: sret form per the x86_64 macOS PCS for a
        // 32-byte struct return; `rect` outlives the call.
        unsafe { call(&mut rect, window, sel_registerName(c"contentRect".as_ptr())) };
        rect.size
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: arm64 PCS returns NSRect in registers.
        unsafe { send!(window, c"contentRect" => Rect) }.size
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = window;
        Size {
            width: 0.0,
            height: 0.0,
        }
    }
}

/// Queries the window's actual content metrics: point
/// size plus backing scale factor converted to physical
/// pixels (KCP.01B §19 preparation; complete monitor
/// transition policy remains later KCP work).
///
/// # Safety invariants
///
/// Same lifetime/thread requirements as `content_size`;
/// `backingScaleFactor` is a scalar `double` getter.
fn query_surface(window: Id, fallback_scale: usize) -> io::Result<(Size, SurfaceMetrics)> {
    let size = content_size(window);
    let backing = unsafe { send!(window, c"backingScaleFactor" => f64) };
    Ok((size, metrics_from_content(size, backing, fallback_scale)?))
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
                // KCP.01B: the handler runs for every event
                // (it reconciles surface metrics first, then
                // consumes mouse clicks); unhandled events
                // keep their previous routing to AppKit.
                let handled = handle_event(event, kind, send!(event, c"window" => Id) == window)?;
                if !handled {
                    send!(app, c"sendEvent:" => (), event => Id);
                }
            } else {
                // No event this iteration: still reconcile,
                // so an externally imposed change (e.g. a
                // backing-scale transition delivered without
                // an input event) is picked up.
                handle_event(ptr::null_mut(), 0, false)?;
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
    let (width, height) = config.dimensions();
    let requested_size = Size {
        width: scaled_extent(width, scale)? as f64,
        height: scaled_extent(height, scale)? as f64,
    };
    let rect = Rect {
        origin: Point { x: 0.0, y: 0.0 },
        size: requested_size,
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

    // KCP.01B host-first metrics: the window exists now, so
    // query its actual content rect and backing scale
    // before constructing the Runtime — the first build
    // observes real surface metrics. A failed query falls
    // back to the requested rect at the configured scale;
    // the reconciliation below corrects it on the next
    // event-loop iteration.
    // KCP.01D provenance (diagnostics only): a successful
    // query reports the measured backing scale; the
    // fallback path records explicit/fallback honestly.
    // Full monitor/scale policy remains KCP.01F.
    let (initial_size, initial_metrics, density_source) = match query_surface(window.0, scale) {
        Ok((size, metrics)) => (size, metrics, DensitySource::NativeScale),
        Err(_) => {
            let source = if config.scale_explicit() {
                DensitySource::ExplicitOverride
            } else {
                DensitySource::Fallback
            };
            (
                requested_size,
                metrics_from_content(requested_size, scale as f64, scale)?,
                source,
            )
        }
    };
    let initial_density = initial_metrics.density();
    let mut runtime = Runtime::new_with_surface_and_density_source(
        config,
        application,
        initial_metrics,
        density_source,
        None,
        crate::widgets::WindowInsets::ZERO,
    )?;
    crate::app::discover_fallback_fonts(&mut runtime);
    let mut current_size = initial_size;
    let mut current_density = initial_density;
    let mut surface_suspended = false;

    present(view.0, runtime.frame(), current_size)?;
    unsafe {
        send!(window.0, c"center" => ());
        send!(window.0, c"makeKeyAndOrderFront:" => (), ptr::null_mut() => Id);
        send!(app, c"activateIgnoringOtherApps:" => (), YES => Bool);
    }
    let window_id = window.0;
    let view_id = view.0;
    let result = event_loop(app, window.0, |event, kind, belongs_to_window| {
        // Surface reconciliation first (KCP.01B): a finished
        // live resize (AppKit tracking ends inside sendEvent)
        // or a backing-scale change is applied through the
        // canonical resize_surface path before the pointer
        // event below is converted with fresh metrics.
        // Minimized windows suspend presentation only; an
        // unavailable/invalid query keeps the last surface
        // and application state untouched.
        let minimized = unsafe { send!(window_id, c"isMiniaturized" => Bool) } != NO;
        if minimized {
            surface_suspended = true;
        } else if let Ok((new_size, metrics)) = query_surface(window_id, scale) {
            let changed = new_size.width != current_size.width
                || new_size.height != current_size.height
                || metrics.density() != current_density;
            if changed {
                runtime.set_density_source(DensitySource::NativeScale);
                let outcome = runtime.resize_surface(metrics)?;
                current_size = new_size;
                current_density = metrics.density();
                surface_suspended = false;
                if outcome.render_needed {
                    runtime.render()?;
                }
                present(view_id, runtime.frame(), current_size)?;
            } else if surface_suspended {
                surface_suspended = false;
                present(view_id, runtime.frame(), current_size)?;
            }
        }
        if event.is_null() || (kind != LEFT_MOUSE_DOWN && kind != LEFT_MOUSE_UP) {
            return Ok(false);
        }
        let key = unsafe { send!(window_id, c"isKeyWindow" => Bool) } != NO;
        let (x, y) = if belongs_to_window && key && !surface_suspended {
            let point = unsafe { send!(event, c"locationInWindow" => Point) };
            pointer_position(point, current_size, current_density)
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
        if repaint && !surface_suspended {
            runtime.render()?;
            present(view_id, runtime.frame(), current_size)?;
        }
        // Content clicks belong to Kairux. AppKit keeps the window frame,
        // title-bar controls, and activation.
        Ok(x != usize::MAX && y != usize::MAX)
    });
    unsafe { send!(window.0, c"orderOut:" => (), ptr::null_mut() => Id) };
    result
}

/// KCP.01B content-metrics conversion contracts. Pure
/// logic; runs wherever the macOS target is tested.
#[cfg(test)]
mod metrics_tests {
    use super::{Point, Size, metrics_from_content, pointer_position};

    fn size(width: f64, height: f64) -> Size {
        Size { width, height }
    }

    #[test]
    fn backing_scale_two_doubles_physical_keeps_logical_points() {
        let metrics = metrics_from_content(size(800.0, 600.0), 2.0, 1).unwrap();
        assert_eq!(metrics.physical_width(), 1600);
        assert_eq!(metrics.physical_height(), 1200);
        assert_eq!(metrics.density(), 2.0);
        assert_eq!(metrics.logical_dimensions(), (800, 600));
    }

    #[test]
    fn fractional_backing_scale_rounds_physical() {
        let metrics = metrics_from_content(size(100.0, 50.0), 1.25, 1).unwrap();
        assert_eq!(metrics.physical_width(), 125);
        assert_eq!(metrics.physical_height(), 63);
        assert_eq!(metrics.density(), 1.25);
    }

    #[test]
    fn unusable_backing_falls_back_to_configured_scale() {
        for backing in [0.0, -1.0, f64::NAN, f64::INFINITY, 99.0] {
            let metrics = metrics_from_content(size(800.0, 600.0), backing, 2).unwrap();
            assert_eq!(metrics.density(), 2.0, "backing {backing}");
            assert_eq!(metrics.physical_width(), 1600);
        }
    }

    #[test]
    fn nonpositive_or_nonfinite_points_are_rejected() {
        for bad in [
            size(0.0, 600.0),
            size(800.0, 0.0),
            size(-1.0, 600.0),
            size(f64::NAN, 600.0),
            size(800.0, f64::INFINITY),
        ] {
            assert!(metrics_from_content(bad, 2.0, 1).is_err());
        }
    }

    #[test]
    fn zero_fallback_scale_is_rejected() {
        assert!(metrics_from_content(size(800.0, 600.0), 0.0, 0).is_err());
    }

    /// KCP.01C: AppKit points are logical already at
    /// density 1; at backing scale 2 the same point maps
    /// to half the logical value. Y is measured from the
    /// bottom in AppKit and flipped to the top origin.
    #[test]
    fn pointer_position_divides_points_by_density_once() {
        let bounds = size(200.0, 100.0);
        // Bottom row in AppKit coords (y just above the
        // bottom edge) -> last logical row after the flip,
        // divided by density: 99.5/2 truncates to 49.
        let (x, y) = pointer_position(Point { x: 0.0, y: 0.5 }, bounds, 2.0);
        assert_eq!((x, y), (0, 49));
        // Near top-right in AppKit points (y close to height).
        let (x, y) = pointer_position(Point { x: 199.0, y: 99.0 }, bounds, 2.0);
        assert_eq!((x, y), (99, 0));
        // Density 1 is the identity on points.
        let (x, y) = pointer_position(Point { x: 10.0, y: 90.0 }, bounds, 1.0);
        assert_eq!((x, y), (10, 10));
        // Outside points are the sentinel, never clamped in.
        let (x, y) = pointer_position(Point { x: 200.0, y: 50.0 }, bounds, 1.0);
        assert_eq!((x, y), (usize::MAX, 50));
    }
}
