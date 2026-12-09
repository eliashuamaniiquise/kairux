mod ndk;

use std::{cell::RefCell, io, ptr, rc::Rc};

use crate::Surface;
use ndk::*;

type Shared = Rc<RefCell<Host>>;

struct Host {
    app: Surface,
    window: Handle,
    queue: Handle,
    clock: Handle,
    pixels_per_dp: f32,
    dark: bool,
    pending: bool,
    last_frame: Option<i64>,
}

impl Host {
    fn new(activity: &Activity, selected: u64) -> io::Result<Self> {
        let (pixels_per_dp, dark) = configuration(activity);
        Ok(Self {
            app: Surface::new(dark, selected, reduced_motion(activity))?,
            window: ptr::null_mut(),
            queue: ptr::null_mut(),
            clock: unsafe { AChoreographer_getInstance() },
            pixels_per_dp,
            dark,
            pending: false,
            last_frame: None,
        })
    }

    fn configure_window(&mut self) {
        if self.window.is_null() {
            return;
        }
        const RGBA: i32 = 1;
        unsafe { ANativeWindow_setBuffersGeometry(self.window, 0, 0, RGBA) };
        let width = unsafe { ANativeWindow_getWidth(self.window) };
        let height = unsafe { ANativeWindow_getHeight(self.window) };
        if width <= 0 || height <= 0 {
            return;
        }
        let logical_width = ((width as f32 / self.pixels_per_dp).round() as usize).max(1);
        let logical_height = ((height as f32 / self.pixels_per_dp).round() as usize).max(1);
        let density = if self.pixels_per_dp >= 1.75 { 2 } else { 1 };
        if self.app.resize(logical_width, logical_height, density) {
            let (width, height) = self.app.frame.pixel_dimensions();
            unsafe {
                ANativeWindow_setBuffersGeometry(self.window, width as i32, height as i32, RGBA)
            };
        }
    }

    fn present(&self) {
        if self.window.is_null() {
            return;
        }
        let mut buffer = Buffer::default();
        if unsafe { ANativeWindow_lock(self.window, &mut buffer, ptr::null_mut()) } != 0 {
            return;
        }
        let (width, height) = self.app.frame.pixel_dimensions();
        if buffer.format == 1
            && buffer.width as usize == width
            && buffer.height as usize == height
            && buffer.stride > 0
            && !buffer.bits.is_null()
        {
            let stride = buffer.stride as usize * 4;
            let pixels = unsafe {
                std::slice::from_raw_parts_mut(buffer.bits.cast::<u8>(), stride * height)
            };
            self.app.rgba(pixels, stride);
        }
        unsafe { ANativeWindow_unlockAndPost(self.window) };
    }
}

fn configuration(activity: &Activity) -> (f32, bool) {
    unsafe {
        let config = AConfiguration_new();
        if config.is_null() {
            return (1.0, false);
        }
        AConfiguration_fromAssetManager(config, activity.assets);
        let density = AConfiguration_getDensity(config);
        let dark = AConfiguration_getUiModeNight(config) == 2;
        AConfiguration_delete(config);
        ((density as f32 / 160.0).clamp(1.0, 5.0), dark)
    }
}

// Llama a la API de configuración del sistema desde Rust. Los índices son los
// de JNINativeInterface, definidos por la ABI JNI y por jni.h en el NDK.
fn reduced_motion(activity: &Activity) -> bool {
    unsafe {
        let env = activity.env;
        if env.is_null() {
            return false;
        }
        let table = *env.cast::<*const Handle>();
        let find: unsafe extern "system" fn(Handle, *const std::ffi::c_char) -> Handle =
            std::mem::transmute(*table.add(6));
        let method: unsafe extern "system" fn(
            Handle,
            Handle,
            *const std::ffi::c_char,
            *const std::ffi::c_char,
        ) -> Handle = std::mem::transmute(*table.add(113));
        let call: unsafe extern "system" fn(Handle, Handle, Handle, Handle) -> u8 =
            std::mem::transmute(*table.add(119));
        let delete: unsafe extern "system" fn(Handle, Handle) = std::mem::transmute(*table.add(23));
        let clear: unsafe extern "system" fn(Handle) = std::mem::transmute(*table.add(17));
        let class = find(env, c"android/animation/ValueAnimator".as_ptr());
        if class.is_null() {
            clear(env);
            return false;
        }
        let enabled = method(env, class, c"areAnimatorsEnabled".as_ptr(), c"()Z".as_ptr());
        let reduced = if enabled.is_null() {
            clear(env);
            false
        } else {
            call(env, class, enabled, ptr::null_mut()) == 0
        };
        delete(env, class);
        reduced
    }
}

fn window_insets(activity: &Activity, pixels_per_dp: f32) -> Option<[usize; 4]> {
    unsafe {
        let env = activity.env;
        let table = *env.cast::<*const Handle>();
        let class: unsafe extern "system" fn(Handle, Handle) -> Handle =
            std::mem::transmute(*table.add(31));
        let method: unsafe extern "system" fn(
            Handle,
            Handle,
            *const std::ffi::c_char,
            *const std::ffi::c_char,
        ) -> Handle = std::mem::transmute(*table.add(33));
        let object: unsafe extern "system" fn(Handle, Handle, Handle, Handle) -> Handle =
            std::mem::transmute(*table.add(36));
        let integer: unsafe extern "system" fn(Handle, Handle, Handle, Handle) -> i32 =
            std::mem::transmute(*table.add(51));
        let delete: unsafe extern "system" fn(Handle, Handle) = std::mem::transmute(*table.add(23));
        let clear: unsafe extern "system" fn(Handle) = std::mem::transmute(*table.add(17));

        let get = |target, name: &std::ffi::CStr, signature: &std::ffi::CStr| {
            let kind = class(env, target);
            let entry = method(env, kind, name.as_ptr(), signature.as_ptr());
            delete(env, kind);
            if entry.is_null() {
                clear(env);
                return ptr::null_mut();
            }
            object(env, target, entry, ptr::null_mut())
        };
        let window = get(
            activity.activity_object,
            c"getWindow",
            c"()Landroid/view/Window;",
        );
        if window.is_null() {
            return None;
        }
        let decor = get(window, c"getDecorView", c"()Landroid/view/View;");
        delete(env, window);
        if decor.is_null() {
            return None;
        }
        let insets = get(
            decor,
            c"getRootWindowInsets",
            c"()Landroid/view/WindowInsets;",
        );
        delete(env, decor);
        if insets.is_null() {
            return None;
        }
        let kind = class(env, insets);
        let values = [
            c"getSystemWindowInsetLeft",
            c"getSystemWindowInsetTop",
            c"getSystemWindowInsetRight",
            c"getSystemWindowInsetBottom",
        ]
        .map(|name| {
            let entry = method(env, kind, name.as_ptr(), c"()I".as_ptr());
            if entry.is_null() {
                clear(env);
                return 0;
            }
            (integer(env, insets, entry, ptr::null_mut()).max(0) as f32 / pixels_per_dp).ceil()
                as usize
        });
        delete(env, kind);
        delete(env, insets);
        Some(values)
    }
}

fn apply_insets(host: &mut Host, activity: &Activity) -> bool {
    window_insets(activity, host.pixels_per_dp).is_some_and(|insets| host.app.set_insets(insets))
}

unsafe extern "C" fn content_changed(activity: *mut Activity, _: *const Rect) {
    if let Some(shared) = unsafe { host(activity) } {
        let mut host = shared.borrow_mut();
        if apply_insets(&mut host, unsafe { &*activity }) {
            host.present();
        }
    }
}

fn schedule(shared: &Shared) {
    let mut host = shared.borrow_mut();
    if host.pending || host.clock.is_null() || host.window.is_null() {
        return;
    }
    host.pending = true;
    let data = Rc::into_raw(shared.clone()).cast_mut().cast();
    unsafe { AChoreographer_postFrameCallback64(host.clock, frame_tick, data) };
}

unsafe extern "C" fn frame_tick(time_ns: i64, data: Handle) {
    let shared = unsafe { Rc::from_raw(data.cast::<RefCell<Host>>()) };
    let mut host = shared.borrow_mut();
    host.pending = false;
    if host.window.is_null() {
        return;
    }
    let elapsed = host.last_frame.map_or(16, |previous| {
        ((time_ns - previous) / 1_000_000).clamp(1, 100) as u32
    });
    if host.app.tick(elapsed) {
        host.last_frame = Some(time_ns);
        host.present();
        drop(host);
        schedule(&shared);
    } else {
        host.last_frame = None;
    }
}

unsafe fn host(activity: *mut Activity) -> Option<&'static Shared> {
    unsafe { (*activity).instance.cast::<Shared>().as_ref() }
}

unsafe extern "C" fn window_created(activity: *mut Activity, window: Handle) {
    if let Some(shared) = unsafe { host(activity) } {
        let mut host = shared.borrow_mut();
        host.window = window;
        host.configure_window();
        apply_insets(&mut host, unsafe { &*activity });
        host.present();
    }
}

unsafe extern "C" fn redraw(activity: *mut Activity, _: Handle) {
    if let Some(shared) = unsafe { host(activity) } {
        let mut host = shared.borrow_mut();
        apply_insets(&mut host, unsafe { &*activity });
        host.present();
    }
}

unsafe extern "C" fn window_destroyed(activity: *mut Activity, _: Handle) {
    if let Some(shared) = unsafe { host(activity) } {
        let mut host = shared.borrow_mut();
        host.window = ptr::null_mut();
        host.app.pointer(3, 0, 0, 0);
    }
}

unsafe extern "C" fn queue_created(activity: *mut Activity, queue: Handle) {
    if let Some(shared) = unsafe { host(activity) } {
        shared.borrow_mut().queue = queue;
        let looper = unsafe { ALooper_forThread() };
        if !looper.is_null() {
            unsafe { AInputQueue_attachLooper(queue, looper, -1, on_input, activity.cast()) };
        }
    }
}

unsafe extern "C" fn queue_destroyed(activity: *mut Activity, queue: Handle) {
    unsafe { AInputQueue_detachLooper(queue) };
    if let Some(shared) = unsafe { host(activity) } {
        shared.borrow_mut().queue = ptr::null_mut();
    }
}

unsafe extern "C" fn on_input(_: i32, _: i32, data: Handle) -> i32 {
    let Some(shared) = (unsafe { host(data.cast()) }) else {
        return 0;
    };
    let mut host = shared.borrow_mut();
    let queue = host.queue;
    if queue.is_null() {
        return 0;
    }
    let mut event = ptr::null_mut();
    let mut repaint = false;
    let mut released = false;
    unsafe {
        while AInputQueue_getEvent(queue, &mut event) >= 0 {
            if AInputQueue_preDispatchEvent(queue, event) != 0 {
                continue;
            }
            let mut handled = false;
            if AInputEvent_getType(event) == 2 && !host.window.is_null() {
                let action = AMotionEvent_getAction(event) & 255;
                let phase = match action {
                    0..=3 => Some(action),
                    5 => Some(3),
                    _ => None,
                };
                if let Some(phase) = phase {
                    let x = (AMotionEvent_getX(event, 0) / host.pixels_per_dp).floor() as i32;
                    let y = (AMotionEvent_getY(event, 0) / host.pixels_per_dp).floor() as i32;
                    let time = AMotionEvent_getEventTime(event) as u64 / 1_000_000;
                    repaint |= host.app.pointer(phase, x, y, time);
                    released |= phase == 1;
                    handled = true;
                }
            }
            AInputQueue_finishEvent(queue, event, i32::from(handled));
        }
    }
    if repaint {
        host.present();
    }
    if released {
        host.last_frame = None;
        drop(host);
        schedule(shared);
    }
    1
}

unsafe extern "C" fn configuration_changed(activity: *mut Activity) {
    if let Some(shared) = unsafe { host(activity) } {
        let mut host = shared.borrow_mut();
        let (density, dark) = configuration(unsafe { &*activity });
        if dark != host.dark {
            let selected = host.app.school.selection().map_or(0, |id| id.0);
            if let Ok(app) = Surface::new(dark, selected, reduced_motion(unsafe { &*activity })) {
                host.app = app;
                host.dark = dark;
            }
        }
        host.pixels_per_dp = density;
        host.configure_window();
        apply_insets(&mut host, unsafe { &*activity });
        host.present();
    }
}

unsafe extern "C" fn save(activity: *mut Activity, size: *mut usize) -> Handle {
    let Some(shared) = (unsafe { host(activity) }) else {
        return ptr::null_mut();
    };
    let selected = shared.borrow().app.school.selection().map_or(0, |id| id.0);
    let result = unsafe { malloc(size_of::<u64>()) };
    if !result.is_null() {
        unsafe {
            result.cast::<u64>().write(selected);
            *size = size_of::<u64>();
        }
    }
    result
}

unsafe extern "C" fn destroy(activity: *mut Activity) {
    let raw = unsafe { std::mem::replace(&mut (*activity).instance, ptr::null_mut()) };
    if !raw.is_null() {
        let shared = unsafe { Box::from_raw(raw.cast::<Shared>()) };
        let mut host = shared.borrow_mut();
        host.window = ptr::null_mut();
        if !host.queue.is_null() {
            unsafe { AInputQueue_detachLooper(host.queue) };
            host.queue = ptr::null_mut();
        }
    }
}

/// # Safety
/// Android entrega una actividad válida y sus datos guardados durante la llamada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut Activity,
    saved: Handle,
    size: usize,
) {
    let selected = if !saved.is_null() && size == size_of::<u64>() {
        unsafe { saved.cast::<u64>().read_unaligned() }
    } else {
        0
    };
    let Ok(host) = Host::new(unsafe { &*activity }, selected) else {
        unsafe { ANativeActivity_finish(activity) };
        return;
    };
    unsafe {
        (*activity).instance = Box::into_raw(Box::new(Rc::new(RefCell::new(host)))).cast();
        let callbacks = &mut *(*activity).callbacks;
        callbacks.save = Some(save);
        callbacks.destroy = Some(destroy);
        callbacks.window_created = Some(window_created);
        callbacks.window_resized = Some(window_created);
        callbacks.redraw = Some(redraw);
        callbacks.window_destroyed = Some(window_destroyed);
        callbacks.queue_created = Some(queue_created);
        callbacks.queue_destroyed = Some(queue_destroyed);
        callbacks.configuration = Some(configuration_changed);
        callbacks.content_rect = Some(content_changed);
    }
}
