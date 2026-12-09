use std::ffi::c_void;

pub type Handle = *mut c_void;
pub type Lifecycle = unsafe extern "C" fn(*mut Activity);
pub type WithHandle = unsafe extern "C" fn(*mut Activity, Handle);
pub type WithInt = unsafe extern "C" fn(*mut Activity, i32);

#[repr(C)]
pub struct Activity {
    pub callbacks: *mut Callbacks,
    vm: Handle,
    pub env: Handle,
    pub activity_object: Handle,
    internal_path: Handle,
    external_path: Handle,
    sdk: i32,
    pub instance: Handle,
    pub assets: Handle,
    obb_path: Handle,
}

#[repr(C)]
pub struct Callbacks {
    pub start: Option<Lifecycle>,
    pub resume: Option<Lifecycle>,
    pub save: Option<unsafe extern "C" fn(*mut Activity, *mut usize) -> Handle>,
    pub pause: Option<Lifecycle>,
    pub stop: Option<Lifecycle>,
    pub destroy: Option<Lifecycle>,
    pub focus: Option<WithInt>,
    pub window_created: Option<WithHandle>,
    pub window_resized: Option<WithHandle>,
    pub redraw: Option<WithHandle>,
    pub window_destroyed: Option<WithHandle>,
    pub queue_created: Option<WithHandle>,
    pub queue_destroyed: Option<WithHandle>,
    pub content_rect: Option<unsafe extern "C" fn(*mut Activity, *const Rect)>,
    pub configuration: Option<Lifecycle>,
    pub low_memory: Option<Lifecycle>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct Buffer {
    pub width: i32,
    pub height: i32,
    pub stride: i32,
    pub format: i32,
    pub bits: Handle,
    reserved: [u32; 6],
}

#[link(name = "android")]
unsafe extern "C" {
    pub fn ANativeActivity_finish(activity: *mut Activity);
    pub fn ANativeWindow_getWidth(window: Handle) -> i32;
    pub fn ANativeWindow_getHeight(window: Handle) -> i32;
    pub fn ANativeWindow_setBuffersGeometry(
        window: Handle,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    pub fn ANativeWindow_lock(window: Handle, buffer: *mut Buffer, dirty: *mut Rect) -> i32;
    pub fn ANativeWindow_unlockAndPost(window: Handle) -> i32;
    pub fn AConfiguration_new() -> Handle;
    pub fn AConfiguration_delete(configuration: Handle);
    pub fn AConfiguration_fromAssetManager(configuration: Handle, assets: Handle);
    pub fn AConfiguration_getDensity(configuration: Handle) -> i32;
    pub fn AConfiguration_getUiModeNight(configuration: Handle) -> i32;
    pub fn ALooper_forThread() -> Handle;
    pub fn AInputQueue_attachLooper(
        queue: Handle,
        looper: Handle,
        ident: i32,
        callback: unsafe extern "C" fn(i32, i32, Handle) -> i32,
        data: Handle,
    );
    pub fn AInputQueue_detachLooper(queue: Handle);
    pub fn AInputQueue_getEvent(queue: Handle, event: *mut Handle) -> i32;
    pub fn AInputQueue_preDispatchEvent(queue: Handle, event: Handle) -> i32;
    pub fn AInputQueue_finishEvent(queue: Handle, event: Handle, handled: i32);
    pub fn AInputEvent_getType(event: Handle) -> i32;
    pub fn AMotionEvent_getAction(event: Handle) -> i32;
    pub fn AMotionEvent_getX(event: Handle, pointer: usize) -> f32;
    pub fn AMotionEvent_getY(event: Handle, pointer: usize) -> f32;
    pub fn AMotionEvent_getEventTime(event: Handle) -> i64;
    pub fn AChoreographer_getInstance() -> Handle;
    pub fn AChoreographer_postFrameCallback64(
        choreographer: Handle,
        callback: unsafe extern "C" fn(i64, Handle),
        data: Handle,
    );
    pub fn malloc(size: usize) -> Handle;
}
