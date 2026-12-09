use std::ffi::{c_char, c_void};

pub type Id = *mut c_void;
pub type Sel = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

#[repr(C)]
pub struct Super {
    pub receiver: Id,
    pub superclass: Id,
}

#[link(name = "objc")]
unsafe extern "C" {
    pub fn objc_getClass(name: *const c_char) -> Id;
    pub fn objc_getProtocol(name: *const c_char) -> Id;
    pub fn class_addProtocol(class: Id, protocol: Id) -> bool;
    pub fn sel_registerName(name: *const c_char) -> Sel;
    pub fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    pub fn objc_registerClassPair(class: Id);
    pub fn class_addMethod(
        class: Id,
        selector: Sel,
        implementation: *const c_void,
        types: *const c_char,
    ) -> bool;
    pub fn objc_setAssociatedObject(object: Id, key: *const c_void, value: Id, policy: usize);
    pub fn objc_getAssociatedObject(object: Id, key: *const c_void) -> Id;
    pub fn objc_msgSend();
    pub fn objc_msgSendSuper();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {
    pub fn UIApplicationMain(argc: i32, argv: *mut *mut c_char, principal: Id, delegate: Id)
    -> i32;
    pub fn UIAccessibilityIsReduceMotionEnabled() -> bool;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub static NSRunLoopCommonModes: Id;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFDataCreate(allocator: Id, bytes: *const u8, len: isize) -> Id;
    pub fn CFRelease(object: Id);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGColorSpaceCreateDeviceRGB() -> Id;
    pub fn CGColorSpaceRelease(space: Id);
    pub fn CGDataProviderCreateWithCFData(data: Id) -> Id;
    pub fn CGDataProviderRelease(provider: Id);
    pub fn CGImageCreate(
        width: usize,
        height: usize,
        bits: usize,
        pixel_bits: usize,
        stride: usize,
        space: Id,
        bitmap: u32,
        provider: Id,
        decode: *const f64,
        interpolate: bool,
        intent: i32,
    ) -> Id;
    pub fn CGImageRelease(image: Id);
}

macro_rules! send {
    ($object:expr, $selector:expr => $result:ty $(, $arg:expr => $argument:ty)* $(,)?) => {{
        let call: unsafe extern "C" fn(Id, Sel $(, $argument)*) -> $result =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        call($object, sel_registerName($selector.as_ptr()) $(, $arg)*)
    }};
}
pub(super) use send;

pub unsafe fn bounds(view: Id) -> Rect {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        send!(view, c"bounds" => Rect)
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let mut rect = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
        call(&mut rect, view, sel_registerName(c"bounds".as_ptr()));
        rect
    }
}
