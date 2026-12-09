//! Adaptador UIKit. La aplicación, las escenas y la vista se registran desde Rust.
mod ffi;

use std::{
    ffi::{CStr, c_void},
    ptr,
};

use crate::Surface;
use ffi::*;

static STATE: u8 = 0;
static WINDOW: u8 = 1;
const RETAIN: usize = 1;

struct Canvas {
    app: Surface,
    dark: bool,
    rgba: Vec<u8>,
    link: Id,
    last: Option<f64>,
}

unsafe fn canvas(view: Id) -> Option<&'static mut Canvas> {
    unsafe {
        let value = objc_getAssociatedObject(view, (&raw const STATE).cast());
        let stored = send!(value, c"pointerValue" => *mut Canvas);
        stored.as_mut()
    }
}

unsafe fn dark_mode(view: Id) -> bool {
    unsafe {
        let traits = send!(view, c"traitCollection" => Id);
        send!(traits, c"userInterfaceStyle" => isize) == 2
    }
}

unsafe fn create_canvas(view: Id) -> Option<&'static mut Canvas> {
    let dark = unsafe { dark_mode(view) };
    let app = Surface::new(dark, 0, unsafe { UIAccessibilityIsReduceMotionEnabled() }).ok()?;
    let state = Box::into_raw(Box::new(Canvas {
        app,
        dark,
        rgba: Vec::new(),
        link: ptr::null_mut(),
        last: None,
    }));
    unsafe {
        let value = send!(objc_getClass(c"NSValue".as_ptr()), c"valueWithPointer:" => Id, state.cast() => Id);
        objc_setAssociatedObject(view, (&raw const STATE).cast(), value, RETAIN);
        state.as_mut()
    }
}

unsafe extern "C" fn draw(view: Id, _: Sel, _: Rect) {
    let Some(canvas) = (unsafe { canvas(view).or_else(|| create_canvas(view)) }) else {
        return;
    };
    let dark = unsafe { dark_mode(view) };
    if dark != canvas.dark {
        let selected = canvas.app.school.selection().map_or(0, |id| id.0);
        if let Ok(app) = Surface::new(dark, selected, unsafe {
            UIAccessibilityIsReduceMotionEnabled()
        }) {
            canvas.app = app;
            canvas.dark = dark;
        }
    }

    let rect = unsafe { bounds(view) };
    let width = rect.size.width.ceil() as usize;
    let height = rect.size.height.ceil() as usize;
    let density = if unsafe { send!(view, c"contentScaleFactor" => f64) } >= 1.75 {
        2
    } else {
        1
    };
    if width == 0 || height == 0 || !canvas.app.resize(width, height, density) {
        return;
    }
    let (width, height) = canvas.app.frame.pixel_dimensions();
    let stride = width * 4;
    canvas.rgba.resize(stride * height, 0);
    if !canvas.app.rgba(&mut canvas.rgba, stride) {
        return;
    }

    unsafe {
        let data = CFDataCreate(
            ptr::null_mut(),
            canvas.rgba.as_ptr(),
            canvas.rgba.len() as isize,
        );
        if data.is_null() {
            return;
        }
        let provider = CGDataProviderCreateWithCFData(data);
        CFRelease(data);
        if provider.is_null() {
            return;
        }
        let space = CGColorSpaceCreateDeviceRGB();
        let image = if space.is_null() {
            ptr::null_mut()
        } else {
            let image = CGImageCreate(
                width,
                height,
                8,
                32,
                stride,
                space,
                1,
                provider,
                ptr::null(),
                true,
                0,
            );
            CGColorSpaceRelease(space);
            image
        };
        CGDataProviderRelease(provider);
        if !image.is_null() {
            let bitmap =
                send!(objc_getClass(c"UIImage".as_ptr()), c"imageWithCGImage:" => Id, image => Id);
            send!(bitmap, c"drawInRect:" => (), rect => Rect);
            CGImageRelease(image);
        }
    }
}

fn stop(canvas: &mut Canvas) {
    if !canvas.link.is_null() {
        unsafe { send!(canvas.link, c"invalidate" => ()) };
        canvas.link = ptr::null_mut();
    }
    canvas.last = None;
}

unsafe extern "C" fn animate(view: Id, _: Sel, link: Id) {
    let Some(canvas) = (unsafe { canvas(view) }) else {
        return;
    };
    let time = unsafe { send!(link, c"timestamp" => f64) };
    let elapsed = canvas
        .last
        .map_or(16, |last| ((time - last) * 1000.0).clamp(1.0, 100.0) as u32);
    canvas.last = Some(time);
    if canvas.app.tick(elapsed) {
        unsafe { send!(view, c"setNeedsDisplay" => ()) };
    } else {
        stop(canvas);
    }
}

unsafe fn touch(view: Id, touches: Id, phase: i32) {
    let Some(canvas) = (unsafe { canvas(view) }) else {
        return;
    };
    unsafe {
        let touch = send!(touches, c"anyObject" => Id);
        if touch.is_null() {
            return;
        }
        if phase == 0 || phase == 3 {
            stop(canvas);
        }
        let point = send!(touch, c"locationInView:" => Point, view => Id);
        let time = send!(touch, c"timestamp" => f64);
        if canvas.app.pointer(
            phase,
            point.x.floor() as i32,
            point.y.floor() as i32,
            (time * 1000.0) as u64,
        ) {
            send!(view, c"setNeedsDisplay" => ());
        }
        if phase == 1 && canvas.link.is_null() {
            let selector = sel_registerName(c"altavistaFrame:".as_ptr());
            let link = send!(objc_getClass(c"CADisplayLink".as_ptr()), c"displayLinkWithTarget:selector:" => Id, view => Id, selector => Sel);
            let loop_id = send!(objc_getClass(c"NSRunLoop".as_ptr()), c"mainRunLoop" => Id);
            canvas.link = link;
            send!(link, c"addToRunLoop:forMode:" => (), loop_id => Id, NSRunLoopCommonModes => Id);
        }
    }
}

macro_rules! touches {
    ($name:ident, $phase:expr) => {
        unsafe extern "C" fn $name(view: Id, _: Sel, touches: Id, _: Id) {
            unsafe { touch(view, touches, $phase) };
        }
    };
}
touches!(began, 0);
touches!(ended, 1);
touches!(moved, 2);
touches!(cancelled, 3);

unsafe extern "C" fn traits_changed(view: Id, selector: Sel, previous: Id) {
    unsafe {
        let mut parent = Super {
            receiver: view,
            superclass: objc_getClass(c"UIView".as_ptr()),
        };
        let call: unsafe extern "C" fn(*mut Super, Sel, Id) =
            std::mem::transmute(objc_msgSendSuper as unsafe extern "C" fn());
        call(&mut parent, selector, previous);
        send!(view, c"setNeedsDisplay" => ());
    }
}

unsafe extern "C" fn detached(view: Id, _: Sel) {
    if unsafe { send!(view, c"window" => Id) }.is_null()
        && let Some(canvas) = unsafe { canvas(view) }
    {
        stop(canvas);
    }
}

unsafe extern "C" fn deallocate(view: Id, _: Sel) {
    unsafe {
        if let Some(canvas) = canvas(view) {
            let mut owned = Box::from_raw(ptr::from_mut(canvas));
            stop(&mut owned);
        }
        let mut parent = Super {
            receiver: view,
            superclass: objc_getClass(c"UIView".as_ptr()),
        };
        let call: unsafe extern "C" fn(*mut Super, Sel) =
            std::mem::transmute(objc_msgSendSuper as unsafe extern "C" fn());
        call(&mut parent, sel_registerName(c"dealloc".as_ptr()));
    }
}

unsafe extern "C" fn connect(delegate: Id, _: Sel, scene: Id, _: Id, _: Id) {
    unsafe {
        let window = send!(objc_getClass(c"UIWindow".as_ptr()), c"alloc" => Id);
        let window = send!(window, c"initWithWindowScene:" => Id, scene => Id);
        let controller = send!(objc_getClass(c"UIViewController".as_ptr()), c"new" => Id);
        let parent = send!(controller, c"view" => Id);
        let view = send!(objc_getClass(c"AltavistaCanvas".as_ptr()), c"alloc" => Id);
        let view = send!(view, c"initWithFrame:" => Id, Rect::default() => Rect);
        let background = send!(objc_getClass(c"UIColor".as_ptr()), c"systemBackgroundColor" => Id);
        send!(parent, c"setBackgroundColor:" => (), background => Id);
        send!(view, c"setContentMode:" => (), 3_isize => isize);
        send!(view, c"setTranslatesAutoresizingMaskIntoConstraints:" => (), false => bool);
        send!(parent, c"addSubview:" => (), view => Id);
        let safe = send!(parent, c"safeAreaLayoutGuide" => Id);
        for anchor_name in [
            c"leadingAnchor",
            c"trailingAnchor",
            c"topAnchor",
            c"bottomAnchor",
        ] {
            let anchor = send!(view, anchor_name => Id);
            let safe_anchor = send!(safe, anchor_name => Id);
            let constraint = send!(anchor, c"constraintEqualToAnchor:" => Id, safe_anchor => Id);
            send!(constraint, c"setActive:" => (), true => bool);
        }
        send!(window, c"setRootViewController:" => (), controller => Id);
        objc_setAssociatedObject(delegate, (&raw const WINDOW).cast(), window, RETAIN);
        send!(window, c"makeKeyAndVisible" => ());
        send!(view, c"release" => ());
        send!(controller, c"release" => ());
        send!(window, c"release" => ());
    }
}

fn register(
    parent: &CStr,
    name: &CStr,
    protocol: Option<&CStr>,
    methods: &[(&CStr, *const c_void, &CStr)],
) {
    unsafe {
        let superclass = objc_getClass(parent.as_ptr());
        assert!(!superclass.is_null());
        let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        assert!(!class.is_null());
        if let Some(protocol) = protocol {
            let handle = objc_getProtocol(protocol.as_ptr());
            assert!(!handle.is_null() && class_addProtocol(class, handle));
        }
        for (selector, implementation, signature) in methods {
            assert!(class_addMethod(
                class,
                sel_registerName(selector.as_ptr()),
                *implementation,
                signature.as_ptr()
            ));
        }
        objc_registerClassPair(class);
    }
}

pub fn run() {
    register(
        c"NSObject",
        c"AltavistaAppDelegate",
        Some(c"UIApplicationDelegate"),
        &[],
    );
    register(
        c"NSObject",
        c"AltavistaSceneDelegate",
        Some(c"UIWindowSceneDelegate"),
        &[(
            c"scene:willConnectToSession:options:",
            connect as *const c_void,
            c"v@:@@@",
        )],
    );
    register(
        c"UIView",
        c"AltavistaCanvas",
        None,
        &[
            (
                c"drawRect:",
                draw as *const c_void,
                c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}",
            ),
            (c"touchesBegan:withEvent:", began as *const c_void, c"v@:@@"),
            (c"touchesEnded:withEvent:", ended as *const c_void, c"v@:@@"),
            (c"touchesMoved:withEvent:", moved as *const c_void, c"v@:@@"),
            (
                c"touchesCancelled:withEvent:",
                cancelled as *const c_void,
                c"v@:@@",
            ),
            (c"altavistaFrame:", animate as *const c_void, c"v@:@"),
            (c"didMoveToWindow", detached as *const c_void, c"v@:"),
            (
                c"traitCollectionDidChange:",
                traits_changed as *const c_void,
                c"v@:@",
            ),
            (c"dealloc", deallocate as *const c_void, c"v@:"),
        ],
    );
    unsafe {
        let pool = send!(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"new" => Id);
        let name = send!(
            objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:" => Id,
            c"AltavistaAppDelegate".as_ptr() => *const std::ffi::c_char,
        );
        let args: Vec<_> = std::env::args()
            .filter_map(|arg| std::ffi::CString::new(arg).ok())
            .collect();
        let mut argv: Vec<_> = args.iter().map(|arg| arg.as_ptr().cast_mut()).collect();
        let argc = argv.len() as i32;
        argv.push(ptr::null_mut());
        UIApplicationMain(argc, argv.as_mut_ptr(), ptr::null_mut(), name);
        send!(pool, c"drain" => ());
    }
}
