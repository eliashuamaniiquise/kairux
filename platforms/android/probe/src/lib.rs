//! Android packaging diagnostic native library.
//!
//! **This is not the Kairux graphics host.** It only demonstrates that a
//! Rust `cdylib` linked against the `kairux` crate loads on the
//! phone, exports the symbol `NativeActivity` looks for, and
//! can run the engine in memory (frame + render) inside
//! the activity process. It does not create windows, present
//! pixels, or process real input: that is Phase 7.6.3+.
//!
//! FFI contract cross-checked against the official NDK header
//! (`android/native_activity.h`):
//! `void ANativeActivity_onCreate(ANativeActivity*, void*,
//! size_t)`. No structure definition is copied:
//! the opaque parameters are `*mut c_void`. The body is
//! wrapped in `catch_unwind` so that no Rust panic
//! crosses the `extern "C"` boundary (unwinding into C code
//! would be UB); any failure is absorbed and the activity
//! ends without content, which is the honest behavior
//! of a diagnostic, not of a functional application.

use std::ffi::c_void;
use std::panic::AssertUnwindSafe;

use kairux::{
    Frame,
    material::MaterialTheme,
    widgets::column,
};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_print(prio: i32, tag: *const std::ffi::c_char, fmt: *const std::ffi::c_char, ...) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn ANativeActivity_onCreate(
    _activity: *mut c_void,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    // SAFETY: static C literals; the log is entry diagnostics.
    unsafe {
        __android_log_print(
            4,
            c"kairux-probe".as_ptr(),
            c"probe ANativeActivity_onCreate".as_ptr(),
        );
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let theme = MaterialTheme::light();
        let mut frame = Frame::new(393, 873, theme.colors.surface)?;
        frame.resize_physical_with_density(1080, 2400, 2.75)?;
        let view = column([theme.text("Kairux probe")]);
        frame.render(&view)?;
        Ok::<(), Box<dyn std::error::Error>>(())
    }));
}
