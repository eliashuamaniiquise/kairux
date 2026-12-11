//! Estado del host y callbacks de `NativeActivity`.
//!
//! Propiedad: `install` crea **un** `HostState<A>` en un `Box`
//! cuyo puntero crudo queda en `ANativeActivity.instance`
//! (campo pensado por el NDK para estado de la aplicación).
//! Entrada, ciclo de vida y callbacks de cuadros se ejecutan en el
//! hilo principal de la actividad. Al destruirla se anula la referencia
//! JNI y el puntero de `instance` antes de liberar el estado.

use std::ffi::{c_int, c_void};
use std::panic::AssertUnwindSafe;
use std::time::Instant;
#[cfg(all(target_os = "android", debug_assertions))]
use std::{ffi::CStr, fs, io, path::PathBuf};

use kairux::app::Application;
use kairux::runtime::{Event, EventOutcome, Runtime};
#[cfg(target_os = "android")]
use kairux::Color;

use super::ffi::*;
use super::input;

use super::window::{self, NativeWindow};

/// Estado único del host para una actividad.
pub(super) struct HostState<A: Application> {
    pub(super) runtime: Runtime<A>,
    pub(super) window: Option<NativeWindow>,
    pub(super) input_queue: *mut c_void,
    pub(super) density: f32,
    /// Rectángulo físico de contenido (left, top, right, bottom)
    /// notificado por onContentRectChanged; sin notificar, la
    /// ventana completa.
    pub(super) content_rect: Option<(i32, i32, i32, i32)>,
    /// Ancho y altura física del contenido antes de que lo recorte el IME.
    keyboard_viewport: Option<(usize, usize)>,
    pub(super) touch: super::input::TouchTranslator,
    pub(super) perf_enabled: bool,
    pub(super) perf: super::window::PerfCounters,
    pub(super) vm: *mut c_void,
    pub(super) activity: *mut c_void,
    pub(super) ime_visible: bool,
    pub(super) ime_last_generation: u64,
    #[cfg(all(target_os = "android", debug_assertions))]
    reload_state: Option<(PathBuf, Option<Vec<u8>>)>,
    #[cfg(all(target_os = "android", debug_assertions))]
    live_text_file: Option<PathBuf>,
}

impl<A: Application> HostState<A> {
    fn new(runtime: Runtime<A>) -> Self {
        Self {
            runtime,
            window: None,
            input_queue: std::ptr::null_mut(),
            density: 1.0,
            content_rect: None,
            keyboard_viewport: None,
            touch: super::input::TouchTranslator::new(),
            perf_enabled: std::env::var_os("KAIRUX_HOST_PERF")
                .map(|v| v == "1")
                .unwrap_or(false)
                || super::ffi::perf_property_enabled(),
            perf: super::window::PerfCounters::default(),
            vm: std::ptr::null_mut(),
            activity: std::ptr::null_mut(),
            ime_visible: false,
            ime_last_generation: 0,
            #[cfg(all(target_os = "android", debug_assertions))]
            reload_state: None,
            #[cfg(all(target_os = "android", debug_assertions))]
            live_text_file: None,
        }
    }

    /// Presenta el framebuffer vigente si hay ventana y el
    /// runtime está activo. Los errores se registran, no se ocultan.
    pub(super) fn present_current(&mut self) {
        #[cfg(target_os = "android")]
        {
            if !self.runtime.is_active() {
                return;
            }
            let Some(window) = &self.window else { return };
            let (window_width, window_height) = (window.width(), window.height());
            if window_width <= 0 || window_height <= 0 {
                return;
            }
            let raw = window.raw();
            let (left, top, _, _) = self.effective_rect(window_width, window_height);
            let background = self
                .runtime
                .frame()
                .pixels()
                .first()
                .copied()
                .unwrap_or(Color(0, 0, 0));
            let perf = if self.perf_enabled {
                Some(&mut self.perf)
            } else {
                None
            };
            if let Err(error) = window::present(
                self.runtime.frame(),
                raw,
                super::window::PresentPlacement {
                    offset_x: left,
                    offset_y: top,
                    window_width,
                    window_height,
                    background,
                },
                perf,
            ) {
                log_info(&format!("present falló: {error}"));
            }
        }
    }

    /// Rectángulo físico de contenido efectivo, recortado a la
    /// ventana: `(left, top, right, bottom)`.
    pub(super) fn effective_rect(
        &self,
        window_width: i32,
        window_height: i32,
    ) -> (i32, i32, i32, i32) {
        let (mut left, mut top, mut right, mut bottom) =
            self.content_rect.unwrap_or((0, 0, window_width, window_height));
        let max_x = window_width.max(0);
        let max_y = window_height.max(0);
        left = left.clamp(0, max_x);
        top = top.clamp(0, max_y);
        right = right.clamp(left, max_x);
        bottom = bottom.clamp(top, max_y);
        (left, top, right, bottom)
    }

    /// `Runtime::rebuild` con medición opcional (mismo contador
    /// que `render_timed`: reconstrucción + composición).
    fn rebuild_timed(&mut self, keyboard: Option<bool>) -> std::io::Result<()> {
        let started = if self.perf_enabled { Some(Instant::now()) } else { None };
        let result = match keyboard {
            Some(open) => self.runtime.rebuild_for_keyboard(open, Instant::now()),
            None => self.runtime.rebuild(),
        };
        if let Some(start) = started {
            self.perf.record_render(start.elapsed());
        }
        result
    }

    /// `Runtime::render` con medición opcional de composición.
    pub(super) fn render_timed(&mut self) -> std::io::Result<()> {
        let started = if self.perf_enabled { Some(Instant::now()) } else { None };
        let result = self.runtime.render();
        if let Some(start) = started {
            self.perf.record_render(start.elapsed());
        }
        result
    }

    /// Tras un outcome de dispatch: un único render si lo pide
    /// y hay actividad, su presentación, y rearmado del timer.
    pub(super) fn after_outcome(&mut self, outcome: EventOutcome) {
        #[cfg(all(target_os = "android", debug_assertions))]
        if outcome.rebuilt {
            self.checkpoint_reload_state();
        }
        if outcome.render_needed && self.runtime.is_active() {
            match self.render_timed() {
                Ok(()) => self.present_current(),
                Err(error) => log_info(&format!("render tras evento falló: {error}")),
            }
        }
        // Descubrir trabajo temporal iniciado por el evento
        // (p. ej. una animación lanzada en on_click): sin este
        // tick nadie llamaría a Application::tick la primera vez
        // y frame_wait seguiría sin saber que hay animación.
        // El render de arriba ya ancló la referencia temporal,
        // así que este tick apenas avanza tiempo.
        if self.runtime.is_active() {
            match self.runtime.tick(Instant::now()) {
                Ok(tick) if tick.rendered => self.present_current(),
                Ok(_) => {}
                Err(error) => log_info(&format!("tick tras evento falló: {error}")),
            }
        }
        self.request_frame();
        self.sync_ime_visibility();
    }

    #[cfg(all(target_os = "android", debug_assertions))]
    fn checkpoint_reload_state(&mut self) {
        let Some((path, previous)) = &mut self.reload_state else { return };
        let Some(snapshot) = self.runtime.application().save_reload_state() else { return };
        if previous.as_ref() == Some(&snapshot) {
            return;
        }
        // La reinstalación puede terminar el proceso sin un callback final.
        // Un renombrado evita que el próximo proceso lea un archivo a medias.
        let temp = path.with_extension("tmp");
        match fs::write(&temp, &snapshot).and_then(|()| fs::rename(&temp, path)) {
            Ok(()) => *previous = Some(snapshot),
            Err(error) => log_info(&format!("no se pudo guardar el estado de recarga: {error}")),
        }
    }

    #[cfg(all(target_os = "android", debug_assertions))]
    pub(super) fn poll_live_text(&mut self) {
        if !self.runtime.is_active() {
            return;
        }
        let Some(path) = &self.live_text_file else { return };
        let consumed = path.with_extension("reading");
        if fs::rename(path, &consumed).is_err() {
            return;
        }
        let patch = fs::read_to_string(&consumed);
        let _ = fs::remove_file(consumed);
        let ack = path.with_extension("ack");
        let applied = patch.map_err(|error| error.to_string()).and_then(|patch| {
            if let Some((region, source)) = patch.strip_prefix("layout\t").and_then(|body| body.split_once('\n')) {
                self.runtime.patch_live_layout(region, source)
            } else if patch.split_once('\t')
                .is_some_and(|(before, after)| self.runtime.patch_live_text(before, after)) {
                Ok(())
            } else {
                Err("el texto anterior no es único o no está en la vista abierta".into())
            }
        });
        if applied.is_ok() {
            match self.runtime.flush() {
                Ok(()) => self.present_current(),
                Err(error) => log_info(&format!("no se pudo presentar el texto en vivo: {error}")),
            }
        }
        let ack_text = applied.err().unwrap_or_else(|| "ok".into());
        if let Err(error) = fs::write(ack, ack_text) {
            log_info(&format!("no se pudo confirmar el cambio de texto: {error}"));
        }
    }

    pub(super) fn sync_ime_visibility(&mut self) {
        let active = self.runtime.has_active_text_editor();
        let (_s, generation, _t, _ss, _se, _c) = self.runtime.ime_snapshot();
        if self.activity.is_null() {
            self.ime_visible = active;
            self.ime_last_generation = generation;
            return;
        }
        #[cfg(target_os = "android")]
        {
            let activity = self.activity as *mut super::ffi::ANativeActivity;
            if active && !self.ime_visible {
                self.ime_visible = true;
                self.ime_last_generation = generation;
                super::jni_bridge::call_activity_void(b"showIme\0");
                unsafe { super::ffi::ANativeActivity_showSoftInput(activity, 0) };
                log_info("ime: showSoftInput requested");
            } else if !active && self.ime_visible {
                self.ime_visible = false;
                self.ime_last_generation = generation;
                super::jni_bridge::call_activity_void(b"hideIme\0");
                unsafe { super::ffi::ANativeActivity_hideSoftInput(activity, 0) };
                log_info("ime: hideSoftInput requested");
            } else if active && generation != self.ime_last_generation {
                self.ime_last_generation = generation;
                super::jni_bridge::call_activity_void(b"restartIme\0");
                unsafe { super::ffi::ANativeActivity_showSoftInput(activity, 0) };
                log_info("ime: editor changed, restartInput requested");
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            self.ime_visible = active;
            self.ime_last_generation = generation;
        }
    }

    fn request_frame(&self) {
        #[cfg(target_os = "android")]
        if self.window.is_some() && self.runtime.frame_wait(Instant::now()).is_some() {
            // SAFETY: este estado pertenece a la actividad viva en el hilo principal.
            unsafe { super::jni_bridge::request_frame(self.activity.cast()) };
        }
    }

    pub(super) fn on_frame(&mut self) {
        if self.window.is_none() || !self.runtime.is_active() {
            return;
        }
        let started = if self.perf_enabled { Some(Instant::now()) } else { None };
        match self.runtime.tick(Instant::now()) {
            Ok(outcome) => {
                if outcome.rendered {
                    self.present_current();
                }
                self.request_frame();
            }
            Err(error) => log_info(&format!("tick falló: {error}")),
        }
        if let Some(start) = started {
            self.perf.record_tick(start.elapsed());
        }
    }

    fn update_density(&mut self, activity: *const ANativeActivity) {
        if let Some(density) = window::density_from_activity(activity) {
            self.density = density;
        }
    }

    /// Lleva el `Frame` a las dimensiones físicas del rectángulo
    /// de contenido vigente y presenta si está activo.
    fn resize_to_window(&mut self) {
        #[cfg(target_os = "android")]
        {
            let Some(window) = &self.window else { return };
            let (window_width, window_height) = (window.width(), window.height());
            if window_width <= 0 || window_height <= 0 {
                return;
            }
            let (left, top, right, bottom) =
                self.effective_rect(window_width, window_height);
            let (content_w, content_h) = (right - left, bottom - top);
            if content_w <= 0 || content_h <= 0 {
                return;
            }
            let (previous_width, previous_height) = self.runtime.pixel_dimensions();
            let (width, height) = (content_w as usize, content_h as usize);
            if let Err(error) = self.runtime.resize_physical_with_density(
                width,
                height,
                self.density,
            ) {
                log_info(&format!("resize físico falló: {error}"));
                return;
            }
            // El resize limpia el búfer al fondo y la raíz se
            // construyó con el tamaño/densidad de creación: hay
            // que reconstruir (no solo repintar) para que el
            // layout y el diagnóstico sean los de la ventana
            // real antes de presentar.
            if self.runtime.is_active() {
                let keyboard = if let Some((full_width, full_height)) = self.keyboard_viewport {
                    if width != full_width || height >= full_height {
                        self.keyboard_viewport = None;
                        Some(false)
                    } else if height != previous_height {
                        Some(true)
                    } else {
                        None
                    }
                } else if width == previous_width && height < previous_height
                    && self.runtime.has_active_text_editor()
                {
                    self.keyboard_viewport = Some((width, previous_height));
                    Some(true)
                } else {
                    None
                };
                if let Err(error) = self.rebuild_timed(keyboard) {
                    log_info(&format!("rebuild tras resize falló: {error}"));
                    return;
                }
                self.present_current();
                self.request_frame();
            }
        }
    }

}

/// Recupera el estado desde `activity.instance`.
/// SAFETY: el puntero solo se instala en `install` antes de
/// registrar callbacks, se pone a null en `onDestroy` antes de
/// liberar la caja, y todos los callbacks corren en el hilo
/// del glue (secuenciales entre sí).
unsafe fn state_mut<'a, A: Application>(
    activity: *mut ANativeActivity,
) -> Option<&'a mut HostState<A>> {
    if activity.is_null() {
        return None;
    }
    let raw = unsafe { (*activity).instance };
    if raw.is_null() {
        return None;
    }
    Some(unsafe { &mut *(raw as *mut HostState<A>) })
}

fn with_state<A: Application>(activity: *mut ANativeActivity, f: impl FnOnce(&mut HostState<A>)) {
    if let Some(state) = unsafe { state_mut(activity) } {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| f(state)));
    }
}

macro_rules! lifecycle_callback {
    ($name:ident, $body:expr) => {
        unsafe extern "C" fn $name<A: Application>(activity: *mut ANativeActivity) {
            with_state::<A>(activity, $body);
        }
    };
}

lifecycle_callback!(cb_on_resume, |state: &mut HostState<A>| {
    if let Err(error) = state.runtime.resume() {
        log_info(&format!("resume falló: {error}"));
    }
    state.present_current();
    state.request_frame();
});

lifecycle_callback!(cb_on_pause, |state: &mut HostState<A>| {
    // El traductor táctil no debe arrastrar un gesto a través
    // de la suspensión: el runtime ya canceló su pulsación.
    state.touch.reset();
    if let Err(error) = state.runtime.pause() {
        log_info(&format!("pause falló: {error}"));
    }
});

lifecycle_callback!(cb_on_low_memory, |state: &mut HostState<A>| {
    state.runtime.clear_glyph_cache();
    log_info("memoria baja: caché tipográfica liberada");
});

unsafe extern "C" fn cb_on_window_focus_changed<A: Application>(
    activity: *mut ANativeActivity,
    has_focus: c_int,
) {
    // El foco de ventana es una señal del host para el Runtime
    // (diagnóstico y futuras entradas de teclado); el foco
    // lógico del componente se conserva.
    with_state::<A>(activity, |state| {
        state.runtime.set_window_focused(has_focus != 0);
        if has_focus == 0 {
            // Perder el foco cancela la pulsación; no suspende
            // la aplicación ni libera el foco lógico.
            state.touch.reset();
            if let Ok(outcome) = state.runtime.dispatch(Event::PointerCancel) {
                state.after_outcome(outcome);
            }
        }
    });
}

macro_rules! window_callback {
    ($name:ident, $body:expr) => {
        unsafe extern "C" fn $name<A: Application>(
            activity: *mut ANativeActivity,
            window: *mut c_void,
        ) {
            let _ = window;
            with_state::<A>(activity, $body);
        }
    };
}

unsafe extern "C" fn cb_window_created<A: Application>(
    activity: *mut ANativeActivity,
    window: *mut c_void,
) {
    with_state::<A>(activity, |state| {
        state.window = NativeWindow::acquire(window);
        state.update_density(activity);
        state.resize_to_window();
    });
}

window_callback!(cb_window_resized, |state: &mut HostState<A>| {
    state.resize_to_window();
});

window_callback!(cb_window_redraw_needed, |state: &mut HostState<A>| {
    state.present_current();
});

window_callback!(cb_window_destroyed, |state: &mut HostState<A>| {
    // Soltar la guarda libera nuestra referencia; tras este
    // callback el puntero no debe tocarse nunca más.
    state.touch.reset();
    state.window = None;
});

unsafe extern "C" fn cb_on_destroy<A: Application>(activity: *mut ANativeActivity) {
    if activity.is_null() {
        return;
    }
    let raw = unsafe { (*activity).instance };
    if raw.is_null() {
        return;
    }
    // Primero anula la asociación: ningún callback posterior
    // puede recuperar el estado.
    super::jni_bridge::clear_host_state();
    unsafe { (*activity).instance = std::ptr::null_mut() };
    let mut state = unsafe { Box::from_raw(raw as *mut HostState<A>) };
    if let Err(error) = state.runtime.terminate() {
        log_info(&format!("terminate falló: {error}"));
    }
    if state.perf_enabled {
        log_info(&state.perf.summary());
    }
    log_info("actividad destruida: runtime liberado");
    // state se libera aquí, una sola vez.
}

unsafe extern "C" fn cb_input_queue_created<A: Application>(
    activity: *mut ANativeActivity,
    queue: *mut c_void,
) {
    with_state::<A>(activity, |state| {
        state.input_queue = queue;
        input::attach_input_queue(state);
        state.request_frame();
    });
}

unsafe extern "C" fn cb_input_queue_destroyed<A: Application>(
    activity: *mut ANativeActivity,
    _queue: *mut c_void,
) {
    with_state::<A>(activity, |state| {
        input::detach_input_queue(state);
    });
}

unsafe extern "C" fn cb_on_content_rect_changed<A: Application>(
    activity: *mut ANativeActivity,
    rect: *const ARect,
) {
    with_state::<A>(activity, |state| {
        if rect.is_null() {
            return;
        }
        // SAFETY: el framework presta el ARect durante el callback.
        let rect = unsafe { &*rect };
        state.content_rect = Some((rect.left, rect.top, rect.right, rect.bottom));
        log_info(&format!(
            "content rect {} {} {} {}",
            rect.left, rect.top, rect.right, rect.bottom
        ));
        state.resize_to_window();
    });
}

unsafe extern "C" fn cb_on_configuration_changed<A: Application>(
    activity: *mut ANativeActivity,
) {
    with_state::<A>(activity, |state| {
        state.update_density(activity);
        state.resize_to_window();
    });
}

/// Instala el estado del host para `app` en la actividad.
///
/// Crea el `Runtime` (configuración de la aplicación, primer
/// render en memoria) y registra los callbacks con consumidor
/// real. Si la creación falla, se registra y no se instala
/// estado alguno (la actividad terminará sin contenido, sin
/// memoria filtrada ni callbacks colgantes).
pub(super) fn install<A: Application>(activity: *mut ANativeActivity, app: A) {
    if activity.is_null() {
        log_info("install sin actividad");
        return;
    }
    #[cfg(all(target_os = "android", debug_assertions))]
    let (app, reload_state) = {
        let mut app = app;
        // SAFETY: NativeActivity mantiene viva la ruta hasta onDestroy.
        let data_path = unsafe { (*activity).internal_data_path };
        let state = if data_path.is_null() || app.save_reload_state().is_none() {
            None
        } else {
            let directory = unsafe { CStr::from_ptr(data_path) }.to_string_lossy();
            let path = PathBuf::from(directory.as_ref()).join("kairux-reload-state");
            let bytes = match fs::read(&path) {
                Ok(bytes) => {
                    app.restore_reload_state(&bytes);
                    Some(bytes)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    log_info(&format!("no se pudo leer el estado de recarga: {error}"));
                    None
                }
            };
            Some((path, bytes))
        };
        (app, state)
    };
    let runtime = match Runtime::from_application(app) {
        Ok(runtime) => runtime,
        Err(error) => {
            log_info(&format!("no se pudo crear el runtime: {error}"));
            return;
        }
    };

    let mut state = HostState::new(runtime);
    #[cfg(all(target_os = "android", debug_assertions))]
    {
        state.reload_state = reload_state;
        let data_path = unsafe { (*activity).internal_data_path };
        if !data_path.is_null() {
            let directory = unsafe { CStr::from_ptr(data_path) }.to_string_lossy();
            state.live_text_file = Some(PathBuf::from(directory.as_ref()).join("kairux-live-text"));
        }
    }
    state.activity = activity.cast();
    state.vm = unsafe { (*activity).vm };
    let raw = Box::into_raw(Box::new(state)) as *mut c_void;
    super::jni_bridge::register_host_state_raw(raw);
    // SAFETY: activity/callbacks los posee el framework y viven
    // hasta onDestroy; instance queda instalado antes de poder
    // recibir ningún callback posterior.
    unsafe {
        (*activity).instance = raw;
        let callbacks = (*activity).callbacks;
        if callbacks.is_null() {
            log_info("la actividad no tiene tabla de callbacks");
            drop(Box::from_raw(raw as *mut HostState<A>));
            (*activity).instance = std::ptr::null_mut();
            return;
        }
        (*callbacks).on_resume = Some(cb_on_resume::<A>);
        (*callbacks).on_pause = Some(cb_on_pause::<A>);
        (*callbacks).on_destroy = Some(cb_on_destroy::<A>);
        (*callbacks).on_window_focus_changed = Some(cb_on_window_focus_changed::<A>);
        (*callbacks).on_native_window_created = Some(cb_window_created::<A>);
        (*callbacks).on_native_window_resized = Some(cb_window_resized::<A>);
        (*callbacks).on_native_window_redraw_needed = Some(cb_window_redraw_needed::<A>);
        (*callbacks).on_native_window_destroyed = Some(cb_window_destroyed::<A>);
        (*callbacks).on_input_queue_created = Some(cb_input_queue_created::<A>);
        (*callbacks).on_input_queue_destroyed = Some(cb_input_queue_destroyed::<A>);
        (*callbacks).on_content_rect_changed = Some(cb_on_content_rect_changed::<A>);
        (*callbacks).on_configuration_changed = Some(cb_on_configuration_changed::<A>);
        (*callbacks).on_low_memory = Some(cb_on_low_memory::<A>);
    }
    log_info("host instalado");
}


