use std::ffi::{c_char, c_int, c_void};

pub(super) type Id = *mut c_void;
pub(super) type Sel = *const c_void;

#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;

#[cfg(target_arch = "aarch64")]
pub(super) const YES: Bool = true;
#[cfg(target_arch = "aarch64")]
pub(super) const NO: Bool = false;
#[cfg(target_arch = "x86_64")]
pub(super) const YES: Bool = 1;
#[cfg(target_arch = "x86_64")]
pub(super) const NO: Bool = 0;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Rect {
    pub origin: Point,
    pub size: Size,
}

#[link(name = "objc")]
unsafe extern "C" {
    pub(super) fn objc_getClass(name: *const c_char) -> Id;
    pub(super) fn sel_registerName(name: *const c_char) -> Sel;
    pub(super) fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    pub(super) static NSDeviceRGBColorSpace: Id;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub(super) static NSDefaultRunLoopMode: Id;
}

unsafe extern "C" {
    pub(super) fn pthread_main_np() -> c_int;
}

// objc_msgSend utiliza el convenio de llamada de la firma concreta de cada selector.
macro_rules! send {
    ($object:expr, $selector:expr => $result:ty $(, $arg:expr => $argument:ty)* $(,)?) => {{
        let call: unsafe extern "C" fn(Id, Sel $(, $argument)*) -> $result =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        call($object, sel_registerName($selector.as_ptr()) $(, $arg)*)
    }};
}
pub(super) use send;
