//! Minimal NDK FFI declarations, cross-checked field by
//! field against the installed headers (see
//! `tests_abi/probe.c`, run on the phone to pin sizes and
//! offsets).
//!
//! Only structs/functions with a real consumer in the host
//! are declared. Foreign opaque types (`ANativeWindow`,
//! `AInputQueue`, `AInputEvent`, `ALooper`, `AConfiguration`)
//! are represented as `*mut c_void`: their representation
//! is never copied nor dereferenced.

use std::ffi::{c_char, c_int, c_void};

pub(super) type ALooperCallback =
    unsafe extern "C" fn(fd: c_int, events: c_int, data: *mut c_void) -> c_int;

#[repr(C)]
pub(super) struct ANativeActivityCallbacks {
    pub(super) on_start: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_resume: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_save_instance_state:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    pub(super) on_pause: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_stop: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_destroy: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_window_focus_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    pub(super) on_native_window_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_native_window_resized:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_native_window_redraw_needed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_native_window_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_input_queue_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_input_queue_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut c_void)>,
    pub(super) on_content_rect_changed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *const ARect)>,
    pub(super) on_configuration_changed: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    pub(super) on_low_memory: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
}

#[repr(C)]
pub(super) struct ANativeActivity {
    pub(super) callbacks: *mut ANativeActivityCallbacks,
    pub(super) vm: *mut c_void,
    pub(super) env: *mut c_void,
    pub(super) clazz: *mut c_void,
    pub(super) internal_data_path: *const c_char,
    pub(super) external_data_path: *const c_char,
    pub(super) sdk_version: c_int,
    pub(super) instance: *mut c_void,
    pub(super) asset_manager: *mut c_void,
    pub(super) obb_path: *const c_char,
}

/// `ARect` from android/rect.h: four i32s in order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ARect {
    pub(super) left: c_int,
    pub(super) top: c_int,
    pub(super) right: c_int,
    pub(super) bottom: c_int,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct ANativeWindowBuffer {
    pub(super) width: c_int,
    pub(super) height: c_int,
    pub(super) stride: c_int,
    pub(super) format: c_int,
    pub(super) bits: *mut c_void,
    pub(super) reserved: [u32; 6],
}

pub(super) const WINDOW_FORMAT_RGBA_8888: c_int = 1;
pub(super) const AINPUT_EVENT_TYPE_MOTION: c_int = 2;
pub(super) const AINPUT_EVENT_TYPE_KEY: c_int = 1;
pub(super) const AMOTION_ACTION_DOWN: c_int = 0;
pub(super) const AMOTION_ACTION_UP: c_int = 1;
pub(super) const AMOTION_ACTION_MOVE: c_int = 2;
pub(super) const AMOTION_ACTION_CANCEL: c_int = 3;
pub(super) const AMOTION_ACTION_POINTER_DOWN: c_int = 5;
pub(super) const AMOTION_ACTION_POINTER_UP: c_int = 6;
pub(super) const AMOTION_ACTION_MASK: c_int = 0xff;
pub(super) const AMOTION_ACTION_HOVER_MOVE: c_int = 7;
pub(super) const AMOTION_ACTION_SCROLL: c_int = 8;
pub(super) const AMOTION_AXIS_HSCROLL: c_int = 9;
pub(super) const AMOTION_AXIS_VSCROLL: c_int = 10;
pub(super) const AMOTION_ACTION_HOVER_ENTER: c_int = 9;
pub(super) const AMOTION_ACTION_HOVER_EXIT: c_int = 10;
pub(super) const AKEY_EVENT_ACTION_DOWN: c_int = 0;
/// AMotionEvent tool types (input.h).
pub(super) const AMOTION_TOOL_TYPE_FINGER: c_int = 1;
pub(super) const AMOTION_TOOL_TYPE_STYLUS: c_int = 2;
pub(super) const AMOTION_TOOL_TYPE_MOUSE: c_int = 3;
pub(super) const AMOTION_TOOL_TYPE_ERASER: c_int = 4;
pub(super) const ANDROID_LOG_INFO: c_int = 4;

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    pub(super) fn ANativeWindow_acquire(window: *mut c_void);
    pub(super) fn ANativeWindow_release(window: *mut c_void);
    pub(super) fn ANativeWindow_getWidth(window: *mut c_void) -> c_int;
    pub(super) fn ANativeWindow_getHeight(window: *mut c_void) -> c_int;
    pub(super) fn ANativeWindow_setBuffersGeometry(
        window: *mut c_void,
        width: c_int,
        height: c_int,
        format: c_int,
    ) -> c_int;
    pub(super) fn ANativeWindow_lock(
        window: *mut c_void,
        out_buffer: *mut ANativeWindowBuffer,
        in_out_dirty_bounds: *mut ARect,
    ) -> c_int;
    pub(super) fn ANativeWindow_unlockAndPost(window: *mut c_void) -> c_int;

    pub(super) fn AInputQueue_attachLooper(
        queue: *mut c_void,
        looper: *mut c_void,
        ident: c_int,
        callback: ALooperCallback,
        data: *mut c_void,
    );
    pub(super) fn AInputQueue_detachLooper(queue: *mut c_void);
    pub(super) fn AInputQueue_hasEvents(queue: *mut c_void) -> c_int;
    pub(super) fn AInputQueue_getEvent(queue: *mut c_void, out_event: *mut *mut c_void) -> c_int;
    pub(super) fn AInputQueue_finishEvent(queue: *mut c_void, event: *mut c_void, handled: c_int);
    pub(super) fn AInputEvent_getType(event: *const c_void) -> c_int;
    pub(super) fn AMotionEvent_getAction(event: *const c_void) -> c_int;
    pub(super) fn AMotionEvent_getPointerCount(event: *const c_void) -> usize;
    pub(super) fn AMotionEvent_getPointerId(event: *const c_void, index: usize) -> c_int;
    pub(super) fn AMotionEvent_getX(event: *const c_void, index: usize) -> f32;
    pub(super) fn AMotionEvent_getY(event: *const c_void, index: usize) -> f32;
    pub(super) fn AMotionEvent_getToolType(event: *const c_void, index: usize) -> c_int;
    // NDK order is (event, axis, pointer_index) — NOT
    // (event, index, axis): with the swapped declaration
    // the axis constant (VSCROLL=10) reached the runtime
    // as a pointer index and libinput aborted the process
    // on the first ACTION_SCROLL (SIGABRT, on device).
    pub(super) fn AMotionEvent_getAxisValue(
        event: *const c_void,
        axis: c_int,
        pointer_index: usize,
    ) -> f32;
    pub(super) fn AMotionEvent_getEventTime(event: *const c_void) -> i64;
    pub(super) fn AMotionEvent_getMetaState(event: *const c_void) -> c_int;
    pub(super) fn AKeyEvent_getAction(event: *const c_void) -> c_int;
    pub(super) fn AKeyEvent_getKeyCode(event: *const c_void) -> c_int;
    pub(super) fn AKeyEvent_getMetaState(event: *const c_void) -> c_int;

    pub(super) fn ALooper_forThread() -> *mut c_void;
    pub(super) fn ANativeActivity_showSoftInput(activity: *mut ANativeActivity, flags: u32);
    pub(super) fn ANativeActivity_hideSoftInput(activity: *mut ANativeActivity, flags: u32);

    pub(super) fn AConfiguration_new() -> *mut c_void;
    pub(super) fn AConfiguration_delete(config: *mut c_void);
    pub(super) fn AConfiguration_fromAssetManager(
        out_config: *mut c_void,
        asset_manager: *mut c_void,
    );
    pub(super) fn AConfiguration_getDensity(config: *const c_void) -> c_int;
}

#[cfg(target_os = "android")]
#[link(name = "log")]
unsafe extern "C" {
    pub(super) fn __android_log_print(
        prio: c_int,
        tag: *const c_char,
        fmt: *const c_char,
        ...
    ) -> c_int;
}

#[cfg(target_os = "android")]
unsafe extern "C" {
    pub(super) fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
}

/// Opt-in instrumentation via the `debug.kairux.perf=1`
/// debug system property (read once at install; no effect
/// in normal operation). Android only.
pub(super) fn perf_property_enabled() -> bool {
    #[cfg(target_os = "android")]
    {
        let mut value = [0u8; 8];
        // SAFETY: name is a valid C literal and value has
        // PROP_VALUE_MAX to spare for "1".
        let len = unsafe {
            __system_property_get(c"debug.kairux.perf".as_ptr(), value.as_mut_ptr().cast())
        };
        len == 1 && value[0] == b'1'
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// Backend override for the host (Phase 05E.2): the
/// `KAIRUX_BACKEND` environment variable or the
/// `debug.kairux.backend` system property (`gpu`, `cpu`
/// or `auto`), read once at install. The CLI sets the
/// property for `kairux run android --backend gpu`.
#[cfg(target_os = "android")]
pub(super) fn backend_override() -> Option<kairux::BackendPreference> {
    let parse = parse_backend_value;
    if let Ok(value) = std::env::var("KAIRUX_BACKEND")
        && let Some(pref) = parse(value.trim())
    {
        return Some(pref);
    }
    let mut buffer = [0u8; 16];
    // SAFETY: literal C name; buffer holds PROP_VALUE_MAX.
    let len = unsafe {
        __system_property_get(c"debug.kairux.backend".as_ptr(), buffer.as_mut_ptr().cast())
    };
    if len <= 0 {
        return None;
    }
    let text = std::str::from_utf8(&buffer[..len as usize]).ok()?;
    parse(text.trim())
}

#[cfg(not(target_os = "android"))]
pub(super) fn backend_override() -> Option<kairux::BackendPreference> {
    None
}

/// Pure parser for backend override values (shared by
/// the env var and the system property).
pub(super) fn parse_backend_value(value: &str) -> Option<kairux::BackendPreference> {
    match value {
        "gpu" => Some(kairux::BackendPreference::Gpu),
        "cpu" => Some(kairux::BackendPreference::Cpu),
        "auto" => Some(kairux::BackendPreference::Auto),
        _ => None,
    }
}

#[cfg(test)]
mod backend_parse_tests {
    use super::parse_backend_value;
    use kairux::BackendPreference;

    #[test]
    fn parses_backend_override_values() {
        assert_eq!(parse_backend_value("gpu"), Some(BackendPreference::Gpu));
        assert_eq!(parse_backend_value("cpu"), Some(BackendPreference::Cpu));
        assert_eq!(parse_backend_value("auto"), Some(BackendPreference::Auto));
        assert_eq!(parse_backend_value("metal"), None);
        assert_eq!(parse_backend_value(""), None);
    }
}

/// Minimal host-tagged log (Android only; no-op elsewhere).
pub(super) fn log_info(message: &str) {
    #[cfg(target_os = "android")]
    {
        use std::ffi::CString;
        let Ok(tag) = CString::new("kairux") else {
            return;
        };
        let Ok(text) = CString::new(message) else {
            return;
        };
        // SAFETY: tag/text/format are live local CStrings with
        // "%s\0"; the only variadic argument is the text.
        unsafe {
            __android_log_print(
                ANDROID_LOG_INFO,
                tag.as_ptr(),
                c"%s".as_ptr(),
                text.as_ptr(),
            );
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = message;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    // Values pinned by platforms/android/host/tests_abi/probe.c
    // built with the NDK and run on the physical phone.
    #[test]
    fn abi_activity_layout_matches_ndk() {
        assert_eq!(size_of::<ANativeActivity>(), 80);
        assert_eq!(align_of::<ANativeActivity>(), 8);
        assert_eq!(offset_of!(ANativeActivity, callbacks), 0);
        assert_eq!(offset_of!(ANativeActivity, vm), 8);
        assert_eq!(offset_of!(ANativeActivity, env), 16);
        assert_eq!(offset_of!(ANativeActivity, clazz), 24);
        assert_eq!(offset_of!(ANativeActivity, internal_data_path), 32);
        assert_eq!(offset_of!(ANativeActivity, external_data_path), 40);
        assert_eq!(offset_of!(ANativeActivity, sdk_version), 48);
        assert_eq!(offset_of!(ANativeActivity, instance), 56);
        assert_eq!(offset_of!(ANativeActivity, asset_manager), 64);
        assert_eq!(offset_of!(ANativeActivity, obb_path), 72);
    }

    #[test]
    fn abi_callbacks_layout_matches_ndk() {
        assert_eq!(size_of::<ANativeActivityCallbacks>(), 128);
        assert_eq!(align_of::<ANativeActivityCallbacks>(), 8);
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_start), 0);
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_resume), 8);
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_save_instance_state),
            16
        );
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_pause), 24);
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_stop), 32);
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_destroy), 40);
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_window_focus_changed),
            48
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_native_window_created),
            56
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_native_window_resized),
            64
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_native_window_redraw_needed),
            72
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_native_window_destroyed),
            80
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_input_queue_created),
            88
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_input_queue_destroyed),
            96
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_content_rect_changed),
            104
        );
        assert_eq!(
            offset_of!(ANativeActivityCallbacks, on_configuration_changed),
            112
        );
        assert_eq!(offset_of!(ANativeActivityCallbacks, on_low_memory), 120);
    }

    #[test]
    fn abi_rect_layout_matches_ndk() {
        assert_eq!(size_of::<ARect>(), 16);
        assert_eq!(align_of::<ARect>(), 4);
        assert_eq!(offset_of!(ARect, left), 0);
        assert_eq!(offset_of!(ARect, top), 4);
        assert_eq!(offset_of!(ARect, right), 8);
        assert_eq!(offset_of!(ARect, bottom), 12);
    }

    #[test]
    fn abi_buffer_layout_matches_ndk() {
        assert_eq!(size_of::<ANativeWindowBuffer>(), 48);
        assert_eq!(align_of::<ANativeWindowBuffer>(), 8);
        assert_eq!(offset_of!(ANativeWindowBuffer, width), 0);
        assert_eq!(offset_of!(ANativeWindowBuffer, height), 4);
        assert_eq!(offset_of!(ANativeWindowBuffer, stride), 8);
        assert_eq!(offset_of!(ANativeWindowBuffer, format), 12);
        assert_eq!(offset_of!(ANativeWindowBuffer, bits), 16);
        assert_eq!(offset_of!(ANativeWindowBuffer, reserved), 24);
    }

    #[test]
    fn buffer_default_is_zeroed() {
        let buffer = ANativeWindowBuffer::default();
        assert_eq!(buffer.width, 0);
        assert!(buffer.bits.is_null());
        assert_eq!(buffer.reserved, [0; 6]);
    }
}
