//! Runtime de Kairux: configuración, contrato de aplicación y
//! coordinación común de ejecución.
//!
//! `Runtime` es propietario de la instancia de `Application`,
//! del `Frame` persistente (y con él del `FontManager` y su
//! caché) y de la vista raíz actual. Los hosts nativos solo
//! traducen eventos del sistema operativo a los métodos de
//! interacción del runtime y presentan `runtime.frame()`; no
//! recrean la lógica de clicks, scroll ni reconstrucción, que
//! vive aquí y delega en los contratos existentes de `Frame`.
//!
//! Dependencias: Runtime consume Engine (`Frame`), Core
//! (`View`, `Color`, IDs) y Material (`MaterialTheme` en la
//! configuración). Core, Typography y Engine no dependen de
//! Runtime, y Runtime no depende de plataformas concretas.

mod async_task;
mod event;
pub mod focus;
mod history;
mod invalidation;
mod keyboard_scroll;
mod lifecycle;
mod scheduler;
mod services;

pub use async_task::{AsyncValue, CancellationToken, TaskHandle, TaskHub};
pub use event::{
    CursorKind, Event, EventOutcome, KeyChord, KeyCode, KeyModifiers, PointerButton, PointerDevice,
};
pub use focus::{FocusCommand, FocusDestination, FocusError, FocusTransition};
pub use invalidation::Invalidation;
pub(crate) use invalidation::PendingSlot;
pub use lifecycle::LifecycleState;
pub use scheduler::{FrameOutcome, FrameScheduler, TickOutcome};
pub use services::ServiceRegistry;

use std::{
    ffi::{CStr, CString},
    io,
    str::FromStr,
    time::{Duration, Instant},
};

use crate::typography::FontManagerError;
use crate::widgets::{
    BackBinding, BuildContext, BuildOutcome, ButtonBinding, DiagnosticsInfo, KeyBinding,
    PointerBinding, PointerPhase, PointerSample, StateError, StateStore, ValueBinding,
    VirtualWindow, WidgetKey, visible_range,
};
use crate::{ButtonId, FontFamily, Frame, View, material::MaterialTheme};

/// Configuración de arranque de una aplicación.
pub struct AppConfig {
    title: CString,
    width: usize,
    height: usize,
    scale: usize,
    theme: MaterialTheme,
    backend_preference: crate::BackendPreference,
}

impl AppConfig {
    pub fn title(&self) -> &CStr {
        &self.title
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn scale(&self) -> usize {
        self.scale
    }

    pub fn theme(&self) -> &MaterialTheme {
        &self.theme
    }

    /// Replaces the root theme (builder style).
    pub fn with_theme(mut self, theme: MaterialTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Backend preference for the app's `Frame` (builder
    /// style; keeps `Auto` unless changed).
    pub fn with_backend_preference(mut self, preference: crate::BackendPreference) -> Self {
        self.backend_preference = preference;
        self
    }

    /// Replaces the window title (builder style, Phase
    /// M01/API-12). Titles containing an interior NUL are
    /// ignored (the previous title is kept) because the
    /// title is stored as a `CString` for the hosts.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        if let Ok(title) = CString::new(title.into()) {
            self.title = title;
        }
        self
    }

    /// Replaces the logical window size (builder style,
    /// Phase M01/API-12). Zero dimensions, or sizes whose
    /// scaled product exceeds the parser's `i16` bound,
    /// are ignored (previous size kept), matching the
    /// `FromStr` validation rules.
    pub fn with_dimensions(mut self, width: usize, height: usize) -> Self {
        let valid = width > 0
            && height > 0
            && width.checked_mul(self.scale).is_some_and(|v| v <= i16::MAX as usize)
            && height.checked_mul(self.scale).is_some_and(|v| v <= i16::MAX as usize);
        if valid {
            self.width = width;
            self.height = height;
        }
        self
    }

    pub fn backend_preference(&self) -> crate::BackendPreference {
        self.backend_preference
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            title: c"K A I R U X".to_owned(),
            width: 640,
            height: 420,
            scale: 1,
            theme: MaterialTheme::light(),
            backend_preference: crate::BackendPreference::Auto,
        }
    }
}

impl FromStr for AppConfig {
    type Err = io::Error;

    fn from_str(contents: &str) -> io::Result<Self> {
        let mut config = Self::default();
        let mut dark = false;
        let mut font = FontFamily::default();
        let mut seen = std::collections::HashSet::new();

        for (index, line) in contents.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid = |message: &str| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("app.rc, línea {}: {message}", index + 1),
                )
            };
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| invalid("usa clave = valor"))?;
            let key = key.trim();
            let value = value.trim();
            if !seen.insert(key) {
                return Err(invalid("clave repetida"));
            }
            let dimension = || {
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| invalid("se requiere un entero positivo"))
            };
            match key {
                "title" => {
                    if value.is_empty() {
                        return Err(invalid("el título está vacío"));
                    }
                    config.title = CString::new(value)
                        .map_err(|_| invalid("el título contiene un carácter nulo"))?;
                }
                "width" => config.width = dimension()?,
                "height" => config.height = dimension()?,
                "scale" => config.scale = dimension()?,
                "theme" => match value {
                    "light" => dark = false,
                    "dark" => dark = true,
                    _ => return Err(invalid("theme admite light o dark")),
                },
                "font" => match value {
                    "roboto" => font = FontFamily::Roboto,
                    _ => return Err(invalid("font admite roboto")),
                },
                "backend" => match value {
                    "auto" => config.backend_preference = crate::BackendPreference::Auto,
                    "cpu" => config.backend_preference = crate::BackendPreference::Cpu,
                    "gpu" => config.backend_preference = crate::BackendPreference::Gpu,
                    _ => return Err(invalid("backend admite auto, cpu o gpu")),
                },
                _ => return Err(invalid("clave desconocida")),
            }
        }
        if [config.width, config.height].into_iter().any(|side| {
            side.checked_mul(config.scale)
                .is_none_or(|scaled| scaled > i16::MAX as usize)
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "app.rc: las dimensiones de la ventana con la escala aplicada exceden 32767 píxeles",
            ));
        }
        config.theme = if dark {
            MaterialTheme::dark()
        } else {
            MaterialTheme::light()
        }
        .with_font_family(font);
        Ok(config)
    }
}

/// Raíz de una aplicación. La implementación conserva el estado entre clics.
pub trait Application {
    /// Ajustes iniciales. Implementa este método si la app tiene valores propios.
    fn config(&self) -> io::Result<AppConfig> {
        Ok(AppConfig::default())
    }

    fn build(&self, theme: &MaterialTheme) -> View;

    /// Construcción con contexto de estado local (Fase 8.2).
    /// Por defecto delega en `build`, así que los
    /// implementadores actuales no cambian. Las aplicaciones
    /// con componentes `StatefulWidget` (p. ej. `CounterWidget`)
    /// sobrescriben este método y construyen los componentes
    /// con `ctx`; el `Runtime` les garantiza persistencia del
    /// estado entre reconstrucciones y reanuda la GC solo tras
    /// construcciones sin error (ver `widgets::state`).
    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let _ = ctx;
        self.build(theme)
    }

    /// Avanza el trabajo temporal de la aplicación (anima sus
    /// `Transition` con el `elapsed` real desde el tick anterior).
    /// Devuelve si la interfaz cambió y si sigue necesitando
    /// ticks. Por defecto no hace nada.
    fn tick(&mut self, _elapsed: Duration) -> TickOutcome {
        TickOutcome::default()
    }

    /// Opt-in periodic ticking (06F): when true, the host
    /// wakes the runtime at the frame interval even without
    /// animations or pending invalidations, so `tick` can
    /// poll/refresh on its own cadence (e.g. a dashboard).
    /// Default false: static apps never wake the host.
    fn wants_periodic_ticks(&self) -> bool {
        false
    }

    fn on_click(&mut self, _id: ButtonId) {}

    /// Optional vector coverage mode the runtime applies
    /// to the frame before every render (06D), e.g. a
    /// Performance Lab toggle. `None` leaves the frame's
    /// current mode untouched.
    fn vector_raster_mode(&self) -> Option<crate::VectorRasterMode> {
        None
    }

    /// Estado que el host Android de desarrollo conserva entre reinstalaciones.
    /// La aplicación define el formato y decide qué valores guarda.
    fn save_reload_state(&self) -> Option<Vec<u8>> {
        None
    }

    /// Restaura el estado antes de construir la primera vista. Ignora versiones
    /// incompatibles del formato para poder seguir trabajando tras un cambio.
    fn restore_reload_state(&mut self, _bytes: &[u8]) {}

    /// Current value of a binding in a declarative live layout.
    fn live_value(&self, _name: &str) -> Option<String> {
        None
    }

    /// Registers app-scoped shared services (Phase 07E),
    /// called once by the Runtime before the first build.
    /// Builds resolve them with `BuildContext::service`.
    fn services(&self, _registry: &mut ServiceRegistry) {}

    /// Back/Escape handling (Phase 07D), consulted after
    /// the IME check and registered back bindings. Return
    /// `true` when the event was consumed (typically by
    /// closing an overlay or popping navigation); the
    /// Runtime rebuilds after a consumed event.
    fn on_back(&mut self) -> bool {
        let _ = self;
        false
    }

    /// Pending focus command after `on_click` (e.g. a
    /// gallery Next/Previous button). The Runtime executes
    /// it after the click rebuild; default: none.
    fn take_focus_command(&mut self) -> Option<FocusCommand> {
        let _ = self;
        None
    }

    /// La aplicación acaba de suspenderse. Se invoca una sola
    /// vez por transición Active → Suspended, con el estado
    /// del runtime ya actualizado; solo recibe `&mut self`, así
    /// que no puede alterar el ciclo de vida ajeno.
    fn on_pause(&mut self) {}

    /// La aplicación acaba de reanudarse (Suspended → Active).
    fn on_resume(&mut self) {}

    /// La aplicación acaba de terminar. Una única vez por
    /// transición a `Terminated`; terminar no destruye el
    /// runtime, que sigue poseyendo sus recursos hasta `Drop`.
    fn on_terminate(&mut self) {}
}

/// Coordinador de ejecución de una aplicación Kairux.
///
/// Posee la configuración, la instancia de la aplicación, el
/// `Frame` persistente y la vista raíz vigente. La primera
/// vista se construye y renderiza al crearlo; tras un click
/// aceptado la raíz se reconstruye sin renderizar, y el host
/// decide cuándo llamar a `render` (misma secuencia que los
/// hosts nativos antes de esta extracción).
fn backend_requested_name(preference: crate::BackendPreference) -> String {
    match preference {
        crate::BackendPreference::Auto => "auto".to_string(),
        crate::BackendPreference::Cpu => "cpu".to_string(),
        crate::BackendPreference::Gpu => "gpu".to_string(),
    }
}

pub struct Runtime<A: Application> {
    live_text: Vec<(String, String)>,
    live_layouts: std::collections::BTreeMap<String, crate::live_layout::LiveLayout>,
    config: AppConfig,
    application: A,
    frame: Frame,
    root: View,
    /// Shared invalidation slot (Phase 07E): signals and
    /// async completions merge rebuild requests from any
    /// thread; consumed at frame boundaries on the UI thread.
    /// The epoch in `PendingSlot` guards clears against
    /// invalidations raised mid-build/mid-render (RT-01).
    pending: std::sync::Arc<std::sync::Mutex<PendingSlot>>,
    /// Background task hub (Phase 07E).
    hub: std::sync::Arc<crate::runtime::async_task::TaskHub>,
    /// App-scoped services (Phase 07E).
    services: ServiceRegistry,
    /// Subscription guards of the last applied build.
    signal_subscriptions: Vec<Box<dyn std::any::Any + Send>>,
    /// Animation controllers claimed by the last applied
    /// build (Phase 07F), advanced on every tick.
    animation_registry: std::collections::HashMap<WidgetKey, crate::widgets::AnimationController>,
    /// Keyboard bindings of the last applied build (07G).
    key_bindings: Vec<KeyBinding>,
    /// System cursors by button id, last applied build (07G).
    cursors: Vec<(ButtonId, CursorKind)>,
    /// Semantics value-action handlers (07G).
    value_bindings: Vec<ValueBinding>,
    /// Tooltip anchors of the last applied build (07G).
    tooltip_anchors: Vec<ButtonId>,
    /// Current hover target (07G), hover-capable devices only.
    hovered_button: Option<ButtonId>,
    hover_pos: (usize, usize),
    hover_since: Option<Instant>,
    hover_tooltip_announced: Option<ButtonId>,
    /// Last known clock (dispatch/tick instants) for hover age.
    now_hint: Instant,
    /// Host-reported reduced-motion override (07G); `None`
    /// falls back to the theme's motion tokens.
    reduced_motion_override: Option<bool>,
    lifecycle: LifecycleState,
    scheduler: FrameScheduler,
    /// Bounded recent-frame history (06A profiling).
    frame_history: history::FrameHistory,
    /// Duration of the last Application build (rebuild_root).
    last_build_duration: std::time::Duration,
    /// Duration of the last dispatched event handling.
    last_event_duration: std::time::Duration,
    /// Render requests that reached the frame renderer.
    frames_requested: u64,
    /// Render requests that completed successfully.
    frames_executed: u64,
    /// Executed frames that reached presentation (native
    /// present or mirror ready).
    frames_presented: u64,
    /// Reconciliation counters of the last rebuild (06B).
    recon_last: history::ReconStats,
    keyboard_scroll: keyboard_scroll::KeyboardScroll,
    /// Host-reported window insets (Phase 07C, logical px),
    /// installed into every build's diagnostics snapshot.
    window_insets: crate::widgets::WindowInsets,
    /// Window-inset area the host frame already excludes
    /// (Phase 07H.2): `None` assumes the host sized the
    /// frame inside the content rect, i.e. all reported
    /// insets are already consumed and `SafeArea` starts
    /// from zero (plus overlay-keyboard occlusion).
    consumed_insets: Option<crate::widgets::WindowInsets>,
    /// Layout debug inspector configuration in effect
    /// (Phase 07H.2): host-installed or claimed per build.
    layout_debug_config: crate::LayoutDebugConfig,
    /// LayoutBuilder local constraints from the last
    /// measure pass (Phase 07H.2), shared into builds.
    builder_constraints:
        std::sync::Arc<std::collections::HashMap<WidgetKey, crate::BoxConstraints>>,
    /// One-shot warning latch for unconverged/failed
    /// LayoutBuilder measure passes (RT-12/13, Phase M03);
    /// reset when a measure converges or builders go away.
    builder_unconverged_warned: bool,
    /// Virtual keyboard open on a resized host (Phase 07C;
    /// set by `rebuild_for_keyboard`).
    keyboard_visible: bool,
    /// Overlay keyboard occlusion in logical px (Phase 07C;
    /// hosts that do not resize report it here).
    keyboard_height: f32,
    /// Estado local de componentes (`widgets::state`), propiedad
    /// del runtime: sobrevive a reconstrucciones y a la
    /// suspensión; se libera con el `Drop` del runtime.
    store: StateStore,
    /// Asociaciones botón→estado de la última construcción
    /// aplicada. Se sustituyen atómicamente tras cada build
    /// exitoso; un build con error conserva las anteriores.
    bindings: Vec<ButtonBinding>,
    /// Asociaciones de puntero (captura) de la última
    /// construcción aplicada; sustitución atómica como las de click.
    pointer_bindings: Vec<PointerBinding>,
    /// Bindings de edición dirigidos por foco (TextField).
    text_bindings: Vec<crate::widgets::TextBinding>,
    /// Back handlers de la última construcción aplicada
    /// (Phase 07D); se invocan en orden inverso al registro.
    back_bindings: Vec<BackBinding>,
    /// Generación de sesión IME: se incrementa al cambiar el
    /// editor enfocado o al recrear la conexión.
    ime_session: u64,
    ime_target_generation: u64,
    ime_last_editor: Option<WidgetKey>,
    /// Error del último rebuild disparado por un click vía la
    /// API `bool` (`pointer_up`), recuperable con
    /// `take_build_error`. `flush`/`rebuild`/`dispatch` lo
    /// devuelven directamente en su `Result`.
    last_build_error: Option<StateError>,
    /// Ventanas construidas por listas virtuales en la última
    /// construcción aplicada (para no reconstruir al desplazar
    /// dentro de la misma ventana).
    virtual_windows: std::collections::HashMap<crate::ScrollId, VirtualWindow>,
    /// Captura de puntero activa: `(ButtonId, WidgetKey)` del
    /// binding que recibió el Down. Si un rebuild cambia la
    /// clave bajo el mismo botón, la captura se cancela sin
    /// transferir el gesto a otro registro.
    capture_session: Option<(ButtonId, WidgetKey)>,
    /// Gestor de foco lógico (registro de la última
    /// construcción aplicada + destino enfocado).
    focus: focus::FocusManager,
    /// Error del último comando de foco vía `pointer_up`.
    last_focus_error: Option<FocusError>,
}

/// Construye la raíz con un almacén dado y aplica la
/// construcción solo si no registró errores (GC incluida).
/// Shared Runtime-owned inputs installed into each build
/// context (Phase 07E): invalidation slot, task hub and
/// app-scoped services.
struct BuildShared {
    pending: std::sync::Arc<std::sync::Mutex<PendingSlot>>,
    hub: std::sync::Arc<TaskHub>,
    services: ServiceRegistry,
    /// Pointer snapshot for this build (Phase 07G).
    hovered: Option<ButtonId>,
    pressed: Option<ButtonId>,
    focused_button: Option<ButtonId>,
    hover_age: Duration,
    /// LayoutBuilder local constraints from the previous
    /// measure pass (Phase 07H.2).
    builder_constraints:
        std::sync::Arc<std::collections::HashMap<WidgetKey, crate::BoxConstraints>>,
}

fn build_with_store<A: Application>(
    application: &A,
    theme: &MaterialTheme,
    store: &mut StateStore,
    diagnostics: DiagnosticsInfo,
    scroll_offsets: std::collections::HashMap<crate::ScrollId, usize>,
    focused: Option<WidgetKey>,
    shared: &BuildShared,
) -> Result<(View, BuildOutcome), StateError> {
    let mut ctx = BuildContext::new(store);
    ctx.set_theme(theme.clone());
    ctx.set_pending_arc(shared.pending.clone());
    ctx.set_task_hub(shared.hub.clone());
    ctx.set_services(shared.services.clone());
    ctx.set_diagnostics(diagnostics);
    ctx.set_scroll_offsets(scroll_offsets);
    ctx.set_focused_snapshot(focused);
    ctx.set_pointer_snapshot(
        shared.hovered,
        shared.pressed,
        shared.focused_button,
        shared.hover_age,
    );
    ctx.set_builder_constraints(shared.builder_constraints.clone());
    let root = application.build_with_context(theme, &mut ctx);
    let outcome = ctx.finish()?;
    Ok((root, outcome))
}

fn state_io(error: StateError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

/// Chord equality for shortcut/focused-key matching
/// (Phase 07G): exact modifiers, except Shift is ignored
/// when a command modifier is present and character
/// codes compare ASCII-case-insensitively then.
fn chord_matches(registered: KeyChord, pressed: KeyChord) -> bool {
    let codes_match = match (registered.code, pressed.code) {
        (KeyCode::Char(a), KeyCode::Char(b)) => {
            a == b || (pressed.modifiers.has_command_modifier() && a.eq_ignore_ascii_case(&b))
        }
        (a, b) => a == b,
    };
    codes_match
        && registered.modifiers.control == pressed.modifiers.control
        && registered.modifiers.alt == pressed.modifiers.alt
        && registered.modifiers.meta == pressed.modifiers.meta
        && registered.modifiers.alt_gr == pressed.modifiers.alt_gr
        && (registered.modifiers.shift == pressed.modifiers.shift
            || pressed.modifiers.has_command_modifier())
}

impl<A: Application> Runtime<A> {
    /// Crea el runtime con la configuración dada: construye la
    /// raíz con el tema configurado y la renderiza una vez.
    pub fn new(config: AppConfig, application: A) -> io::Result<Self> {
        let (width, height) = config.dimensions();
        let mut frame = Frame::with_backend_preference(
            width,
            height,
            config.theme().colors.surface,
            config.backend_preference(),
        )?;
        let mut store = StateStore::default();
        let diagnostics = {
            let (logical_width, logical_height) = frame.dimensions();
            let (physical_width, physical_height) = frame.pixel_dimensions();
            let stats = frame.typography().cache_stats();
            let frame_stats = frame.frame_stats();
            let gpu = frame.gpu_info();
            DiagnosticsInfo {
                logical_width,
                logical_height,
                physical_width,
                physical_height,
                density: frame.density(),
                inset_top: 0.0,
                inset_left: 0.0,
                inset_bottom: 0.0,
                inset_right: 0.0,
                keyboard_visible: false,
                keyboard_height: 0.0,
                framebuffer_bytes: physical_width
                    .saturating_mul(physical_height)
                    .saturating_mul(3),
                glyph_entries: stats.entries,
                glyph_used_bytes: stats.used_bytes,
                glyph_hits: stats.hits,
                glyph_misses: stats.misses,
                pending_invalidation: "None".to_string(),
                lifecycle: "Active".to_string(),
                focused_widget: None,
                last_focus_from: None,
                last_focus_to: None,
                window_focused: true,
                reduced_motion: config.theme().tokens.motion.reduced_motion,
                layout_debug: crate::LayoutDebugConfig::default(),
                overflow_reports: 0,
                retained_states: 0,
                draw_commands: frame_stats.draw_commands,
                display_list_bytes: frame_stats.display_list_bytes,
                layout_ms: frame_stats.layout_duration.as_secs_f64() * 1e3,
                composition_ms: frame_stats.composition_duration.as_secs_f64() * 1e3,
                raster_ms: frame_stats.raster_duration.as_secs_f64() * 1e3,
                layers_active_max: frame_stats.layers_active_max,
                layers_completed: frame_stats.layers_completed,
                surfaces_allocated: frame_stats.surfaces_allocated,
                surfaces_reused: frame_stats.surfaces_reused,
                intermediate_bytes: frame_stats.intermediate_bytes,
                peak_intermediate_bytes: frame_stats.peak_intermediate_bytes,
                layer_composite_ms: frame_stats.layer_composite_duration.as_secs_f64() * 1e3,
                filter_ms: frame_stats.filter_duration.as_secs_f64() * 1e3,
                pixels_processed: frame_stats.pixels_processed,
                gpu_available: gpu.available,
                gpu_device_name: gpu.device_name.clone(),
                gpu_device_type: gpu.device_type.clone(),
                gpu_api_version: gpu.api_version.clone(),
                gpu_draw_calls: gpu.draw_calls,
                gpu_memory_bytes: gpu.memory_bytes,
                gpu_unsupported_ops: gpu.unsupported_ops.clone(),
                gpu_submit_ms: gpu.submit_duration.as_secs_f64() * 1e3,
                gpu_time_ms: gpu.gpu_time_ns as f64 / 1e6,
                gpu_readbacks: gpu.readbacks,
                gpu_present_mode: gpu.present_mode.clone(),
                gpu_swapchain_images: gpu.swapchain_images,
                gpu_frames_in_flight: gpu.frames_in_flight,
                gpu_batches: gpu.batches,
                gpu_textures: gpu.textures,
                gpu_texture_hits: gpu.texture_hits,
                gpu_texture_misses: gpu.texture_misses,
                gpu_atlas_pages: gpu.atlas_pages,
                gpu_atlas_glyphs: gpu.atlas_glyphs,
                gpu_atlas_hits: gpu.atlas_hits,
                gpu_atlas_misses: gpu.atlas_misses,
                gpu_atlas_uploads: gpu.atlas_uploads,
                gpu_atlas_upload_bytes: gpu.atlas_upload_bytes,
                gpu_atlas_evictions: gpu.atlas_evictions,
                gpu_text_draw_calls: gpu.text_draw_calls,
                gpu_path_masks: gpu.path_masks,
                gpu_mask_hits: gpu.mask_hits,
                gpu_mask_misses: gpu.mask_misses,
                gpu_vector_triangles: gpu.vector_triangles,
                gpu_tessellation_duration: gpu.tessellation_duration,
                gpu_text_segment_copies: gpu.text_segment_copies,
                gpu_text_segment_copies_frame: gpu.text_segment_copies_frame,
                gpu_text_segment_bytes: gpu.text_segment_bytes,
                gpu_layers_completed: gpu.layers_completed,
                gpu_layer_depth_max: gpu.layer_depth_max,
                gpu_effect_passes: gpu.effect_passes,
                gpu_blur_duration: gpu.blur_duration,
                gpu_shadow_duration: gpu.shadow_duration,
                gpu_mask_duration: gpu.mask_duration,
                gpu_backdrop_duration: gpu.backdrop_duration,
                gpu_composite_duration: gpu.composite_duration,
                gpu_pixels_processed: gpu.pixels_processed,
                gpu_targets_active: gpu.targets_active,
                gpu_targets_allocated: gpu.targets_allocated,
                gpu_targets_reused: gpu.targets_reused,
                gpu_target_bytes_in_use: gpu.target_bytes_in_use,
                gpu_target_bytes_retained: gpu.target_bytes_retained,
                gpu_target_bytes_pending: gpu.target_bytes_pending,
                gpu_target_bytes_peak: gpu.target_bytes_peak,
                gpu_descriptor_sets_live: gpu.descriptor_sets_live,
                backend_requested: backend_requested_name(config.backend_preference()),
                gpu_swapchain_recreations: gpu.swapchain_recreations,
                gpu_surface_format: gpu.surface_format.clone(),
                gpu_surface_transform: gpu.surface_transform.clone(),
                frame_id: frame_stats.frame_id,
                frame_total_ms: frame_stats.total_duration.as_secs_f64() * 1e3,
                build_ms: 0.0,
                event_ms: 0.0,
                gpu_execution_ms: frame_stats
                    .gpu_execution_duration
                    .map(|d| d.as_secs_f64() * 1e3),
                gpu_acquire_ms: frame_stats
                    .gpu_acquire_duration
                    .map(|d| d.as_secs_f64() * 1e3),
                gpu_present_ms: frame_stats.gpu_present_duration.as_secs_f64() * 1e3,
                gpu_frames_skipped: frame_stats.gpu_frames_skipped,
                history_count: 0,
                history_median_ms: 0.0,
                history_p95_ms: 0.0,
                history_p99_ms: 0.0,
                history_min_ms: 0.0,
                history_max_ms: 0.0,
                history_jitter_ms: 0.0,
                history_slow_frames: 0,
                history_totals_ms: Vec::new(),
                frames_requested: 0,
                frames_executed: 0,
                frames_presented: 0,
                gpu_mem_framebuffer_bytes: gpu.memory_framebuffer_bytes,
                gpu_mem_vertex_bytes: gpu.memory_vertex_bytes,
                gpu_mem_atlas_bytes: gpu.memory_atlas_bytes,
                gpu_mem_texture_bytes: gpu.memory_texture_bytes,
                gpu_mem_mask_bytes: gpu.memory_mask_bytes,
                gpu_mem_pool_bytes: gpu.memory_pool_bytes,
                gpu_memory_peak_bytes: gpu.memory_peak_bytes,
                gpu_targets_destroyed: gpu.targets_destroyed,
                gpu_pool_reuse_misses: gpu.pool_reuse_misses,
                gpu_budget_aggregate_bytes: gpu.budget_aggregate_bytes,
                gpu_budget_exceeded: gpu.budget_exceeded,
                recon_visited: 0,
                recon_unchanged: 0,
                recon_updated: 0,
                recon_inserted: 0,
                recon_removed: 0,
                recon_replaced: 0,
                recon_reordered: 0,
                recon_duplicates: 0,
                layout_cache_hits: frame_stats.layout_cache_hits,
                layout_cache_misses: frame_stats.layout_cache_misses,
                damage_regions: frame_stats.damage_regions,
                damage_area_percent: frame_stats.damage_area_percent,
                damage_full: frame_stats.damage_full,
                partial_raster: frame_stats.partial_raster,
                reused_frame: frame_stats.reused_frame,
                commands_reused: frame_stats.commands_reused,
                commands_executed: frame_stats.commands_executed,
                retained_commands: frame_stats.retained_commands,
                retained_bytes: frame_stats.retained_bytes,
                layer_cache_hits: frame_stats.layer_cache_hits,
                layer_cache_misses: frame_stats.layer_cache_misses,
                retained_layers: gpu.retained_layers,
                backend_reason: frame_stats.backend_reason.to_string(),
                vector_mode: gpu.vector_mode.to_string(),
                vector_compute_supported: gpu.compute_supported,
                vector_jobs_gpu: gpu.vector_jobs_gpu,
                vector_jobs_hybrid: gpu.vector_jobs_hybrid,
                vector_fallbacks: gpu.vector_fallbacks,
                vector_dispatches: gpu.vector_dispatches,
                vector_edges: gpu.vector_edges,
                vector_geometry_bytes: gpu.vector_geometry_bytes,
                vector_geometry_duration: gpu.vector_geometry_duration,
                vector_coverage_duration: gpu.vector_coverage_duration,
                backend: frame.backend_name().to_string(),
            }
        };
        let scroll_offsets = frame.scroll_offsets_snapshot();
        let pending = std::sync::Arc::new(std::sync::Mutex::new(PendingSlot::default()));
        let hub = std::sync::Arc::new(TaskHub::new());
        let mut services = ServiceRegistry::new();
        services.provide(hub.clone());
        application.services(&mut services);
        // LayoutBuilder two-pass (Phase 07H.2): if the
        // first build claimed builders, measure the tree
        // and rebuild once with their local constraints
        // before the first render.
        let mut builder_constraints: std::sync::Arc<
            std::collections::HashMap<WidgetKey, crate::BoxConstraints>,
        > = std::sync::Arc::new(std::collections::HashMap::new());
        let shared = |builder_constraints: &std::sync::Arc<
            std::collections::HashMap<WidgetKey, crate::BoxConstraints>,
        >| BuildShared {
            pending: pending.clone(),
            hub: hub.clone(),
            services: services.clone(),
            hovered: None,
            pressed: None,
            focused_button: None,
            hover_age: Duration::ZERO,
            builder_constraints: builder_constraints.clone(),
        };
        let mut built = build_with_store(
            &application,
            config.theme(),
            &mut store,
            diagnostics.clone(),
            scroll_offsets.clone(),
            None,
            &shared(&builder_constraints),
        )
        .map_err(state_io)?;
        // Convergence loop (RT-12, Phase M03): rebuild with
        // fresh allotments while they keep changing, at most
        // 2 corrections; measure errors keep the previous
        // constraints instead of silently storing empty.
        let mut builder_corrections = 0u8;
        while !built.1.layout_builders.is_empty() && builder_corrections < 2 {
            match frame.measure_layout_builders(&built.0) {
                Ok(measured) if measured != *builder_constraints => {
                    builder_constraints = std::sync::Arc::new(measured);
                    builder_corrections += 1;
                    built = build_with_store(
                        &application,
                        config.theme(),
                        &mut store,
                        diagnostics.clone(),
                        scroll_offsets.clone(),
                        None,
                        &shared(&builder_constraints),
                    )
                    .map_err(state_io)?;
                }
                Ok(_) => break,
                Err(error) => {
                    eprintln!(
                        "[kairux layout] LayoutBuilder measure failed ({error}); keeping previous constraints"
                    );
                    break;
                }
            }
        }
        let (root, outcome) = built;
        let layout_debug_config = outcome.layout_debug.unwrap_or_default();
        if outcome.layout_debug.is_some() {
            frame.set_layout_debug(layout_debug_config);
        }
        frame.render(&root).map_err(io::Error::other)?;
        let mut focus = focus::FocusManager::new();
        focus.apply_registry(outcome.destinations);
        let mut scheduler = FrameScheduler::default();
        scheduler.note_frame(Instant::now());
        Ok(Self {
            config,
            application,
            frame,
            root,
            pending,
            hub,
            services,
            signal_subscriptions: outcome.signal_subscriptions,
            animation_registry: outcome.animation_handles.into_iter().collect(),
            key_bindings: outcome.key_bindings,
            cursors: outcome.cursors,
            value_bindings: outcome.value_bindings,
            tooltip_anchors: outcome.tooltip_anchors,
            hovered_button: None,
            hover_pos: (0, 0),
            hover_since: None,
            hover_tooltip_announced: None,
            now_hint: Instant::now(),
            reduced_motion_override: None,
            lifecycle: LifecycleState::Active,
            scheduler,
            frame_history: history::FrameHistory::default(),
            last_build_duration: std::time::Duration::ZERO,
            last_event_duration: std::time::Duration::ZERO,
            frames_requested: 0,
            frames_executed: 0,
            frames_presented: 0,
            recon_last: history::ReconStats::default(),
            live_text: Vec::new(),
            live_layouts: Default::default(),
            keyboard_scroll: keyboard_scroll::KeyboardScroll::default(),
            window_insets: crate::widgets::WindowInsets::ZERO,
            consumed_insets: None,
            layout_debug_config,
            builder_constraints,
            builder_unconverged_warned: false,
            keyboard_visible: false,
            keyboard_height: 0.0,
            store,
            bindings: outcome.bindings,
            pointer_bindings: outcome.pointer_bindings,
            back_bindings: outcome.back_bindings,
            text_bindings: outcome.text_bindings,
            virtual_windows: outcome.windows,
            capture_session: None,
            focus,
            last_focus_error: None,
            last_build_error: None,
            ime_session: 1,
            ime_target_generation: 0,
            ime_last_editor: None,
        })
    }

    /// Crea el runtime usando `Application::config`.
    pub fn from_application(application: A) -> io::Result<Self> {
        let config = application.config()?;
        Self::new(config, application)
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn application(&self) -> &A {
        &self.application
    }

    pub fn application_mut(&mut self) -> &mut A {
        &mut self.application
    }

    /// Frame persistente; su `FontManager` y su caché sobreviven
    /// entre renders mientras viva el runtime.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Mutable frame access (e.g. attaching a native GPU
    /// surface from the platform host after window creation).
    pub fn frame_mut(&mut self) -> &mut Frame {
        &mut self.frame
    }

    /// Libera la caché de glifos (p. ej. ante `onLowMemory` de
    /// Android); las fuentes registradas no se tocan.
    pub fn clear_glyph_cache(&mut self) {
        self.frame.typography_mut().clear_cache();
        self.frame.release_gpu_caches();
    }

    /// Vista raíz vigente (reconstruida tras cada click aceptado).
    pub fn root(&self) -> &View {
        &self.root
    }

    pub fn dimensions(&self) -> (usize, usize) {
        self.frame.dimensions()
    }

    /// Dimensiones físicas del búfer presentado.
    pub fn pixel_dimensions(&self) -> (usize, usize) {
        self.frame.pixel_dimensions()
    }

    pub fn pixels(&self) -> &[crate::Color] {
        self.frame.pixels()
    }

    /// Tamaño intrínseco de la raíz vigente, con las mismas
    /// métricas que el pintado.
    pub fn intrinsic_size(&self) -> Result<(usize, usize), FontManagerError> {
        self.frame.intrinsic_size(&self.root)
    }

    /// Renderiza la raíz vigente en el frame persistente.
    ///
    /// Si había una invalidación `Paint` pendiente, queda
    /// satisfecha; una `Rebuild` permanece (esta llamada no
    /// reconstruye). Si el render falla, la invalidación se
    /// conserva tal cual.
    fn ensure_active(&self, action: &str) -> io::Result<()> {
        match self.lifecycle {
            LifecycleState::Active => Ok(()),
            LifecycleState::Suspended => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("runtime suspendido: no se puede {action}"),
            )),
            LifecycleState::Terminated => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("runtime terminado: no se puede {action}"),
            )),
        }
    }

    fn ensure_not_terminated(&self, action: &str) -> io::Result<()> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("runtime terminado: no se puede {action}"),
            ));
        }
        Ok(())
    }

    pub fn render(&mut self) -> io::Result<()> {
        self.render_at(None)
    }

    /// Render con instante de frame explícito (o el actual si
    /// es `None`): registra el frame en el scheduler solo si
    /// el render tuvo éxito.
    fn render_at(&mut self, at: Option<Instant>) -> io::Result<()> {
        self.render_revealing(at, None)
    }

    fn render_revealing(
        &mut self,
        at: Option<Instant>,
        target: Option<ButtonId>,
    ) -> io::Result<()> {
        self.ensure_active("renderizar")?;
        let epoch = self.pending_epoch();
        self.sync_frame_layout_inputs();
        if let Some(mode) = self.application.vector_raster_mode() {
            self.frame.set_vector_raster_mode(mode);
        }
        self.frames_requested += 1;
        self.frame
            .render_revealing(&self.root, target)
            .map_err(io::Error::other)?;
        self.frames_executed += 1;
        // A completed render reached presentation: native
        // present in finish_frame, or the CPU mirror ready.
        self.frames_presented += 1;
        self.frame_history.push(self.frame.frame_stats().into());
        if self.pending_now() == Invalidation::Paint {
            self.clear_pending(epoch);
        }
        self.scheduler.note_frame(at.unwrap_or_else(Instant::now));
        Ok(())
    }

    /// Reconstruye la raíz desde la aplicación y la renderiza.
    /// Satisface cualquier invalidación pendiente si tiene éxito.
    pub fn rebuild(&mut self) -> io::Result<()> {
        self.rebuild_after_viewport_change(false)
    }

    /// Tras reducir el área visible, permite revelar el editor activo en
    /// los contenedores de scroll que lo envuelven, antes de presentar.
    pub fn rebuild_after_viewport_change(&mut self, reveal_editor: bool) -> io::Result<()> {
        self.ensure_active("reconstruir")?;
        let epoch = self.pending_epoch();
        self.rebuild_root().map_err(state_io)?;
        let target = reveal_editor.then(|| self.active_editor_button()).flatten();
        self.render_revealing(None, target)?;
        self.clear_pending(epoch);
        Ok(())
    }

    fn active_editor_button(&self) -> Option<ButtonId> {
        if !self.has_active_text_editor() {
            return None;
        }
        let key = self.focus.focused()?;
        self.focus
            .destinations()
            .iter()
            .find(|destination| &destination.key == key)?
            .button_id
    }

    /// Reconstruye con el nuevo viewport y anima el scroll del editor.
    /// El host notifica el cierre para recuperar los offsets anteriores.
    pub fn rebuild_for_keyboard(&mut self, open: bool, now: Instant) -> io::Result<()> {
        self.ensure_active("actualizar el área del teclado")?;
        // Phase 07C: builds during this rebuild already see
        // the keyboard state in their viewport snapshot. On
        // resized hosts the frame has already shrunk, so the
        // occlusion height stays 0 (see ViewportInfo docs).
        self.keyboard_visible = open;
        if !open {
            self.keyboard_height = 0.0;
        }
        let epoch = self.pending_epoch();
        self.rebuild_root().map_err(state_io)?;
        if open {
            self.keyboard_scroll.begin_reveal();
            if let Some(target) = self.active_editor_button() {
                let offsets = self
                    .frame
                    .scroll_offsets_to_reveal(&self.root, target)
                    .map_err(io::Error::other)?;
                for (id, offset) in offsets {
                    self.keyboard_scroll
                        .reveal(id, self.frame.scroll_offset(id), offset, now);
                }
            }
        } else {
            self.keyboard_scroll
                .restore(|id| self.frame.scroll_offset(id), now);
        }
        self.render_at(Some(now))?;
        self.clear_pending(epoch);
        Ok(())
    }

    /// Estado de ciclo de vida vigente.
    pub fn lifecycle_state(&self) -> LifecycleState {
        self.lifecycle
    }

    /// `true` solo en estado `Active`.
    pub fn is_active(&self) -> bool {
        self.lifecycle == LifecycleState::Active
    }

    /// Suspende la aplicación: cancela la pulsación activa y
    /// conserva aplicación, raíz, frame, `FontManager`, caché
    /// tipográfica e invalidaciones pendientes. GPU caches
    /// are released for memory relief and recreated lazily
    /// on resume (06F). Idempotente en suspensión; error si
    /// el runtime ya terminó.
    pub fn pause(&mut self) -> io::Result<()> {
        match self.lifecycle {
            LifecycleState::Active => {
                self.lifecycle = LifecycleState::Suspended;
                self.scheduler.suspend();
                self.frame.pointer_cancel();
                self.capture_session = None;
                self.application.on_pause();
                // Adaptive resource relief (06F): release
                // GPU caches while backgrounded; they are
                // recreated lazily on resume. Application
                // state, root view, typography and pending
                // invalidations are preserved.
                self.frame.release_gpu_caches();
                Ok(())
            }
            LifecycleState::Suspended => Ok(()),
            LifecycleState::Terminated => {
                self.ensure_not_terminated("pausar")?;
                unreachable!("ensure_not_terminated rejects Terminated")
            }
        }
    }

    /// Reanuda tras una suspensión, conservando los mismos
    /// recursos e invalidaciones pendientes (no las aplica:
    /// eso es trabajo de `flush`). Idempotente en activo;
    /// error si el runtime ya terminó.
    pub fn resume(&mut self) -> io::Result<()> {
        match self.lifecycle {
            LifecycleState::Suspended => {
                self.lifecycle = LifecycleState::Active;
                self.application.on_resume();
                Ok(())
            }
            LifecycleState::Active => Ok(()),
            LifecycleState::Terminated => {
                self.ensure_not_terminated("reanudar")?;
                unreachable!("ensure_not_terminated rejects Terminated")
            }
        }
    }

    /// Termina la aplicación: estado final, sin renders ni
    /// interacción posteriores. Los recursos siguen en
    /// propiedad del runtime hasta su `Drop`. Idempotente.
    pub fn terminate(&mut self) -> io::Result<()> {
        match self.lifecycle {
            LifecycleState::Active | LifecycleState::Suspended => {
                self.lifecycle = LifecycleState::Terminated;
                // RT-07: termination cancels every live task
                // token and stops the hub accepting new work.
                self.hub.shutdown();
                self.frame.pointer_cancel();
                self.capture_session = None;
                self.focus.clear_focus();
                self.application.on_terminate();
                Ok(())
            }
            LifecycleState::Terminated => Ok(()),
        }
    }

    /// Invalidación pendiente de aplicar con `flush`.
    pub fn pending_invalidation(&self) -> Invalidation {
        self.pending_now()
    }

    fn pending_now(&self) -> Invalidation {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .rank()
    }

    fn pending_epoch(&self) -> u64 {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .epoch()
    }

    fn merge_pending(&self, invalidation: Invalidation) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .merge(invalidation);
    }

    /// Clears only if no merge happened since `epoch` was
    /// captured (RT-01): invalidations raised during the
    /// build/render this clear follows survive to the next
    /// flush instead of being erased.
    fn clear_pending(&self, epoch: u64) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear_if_epoch(epoch);
    }

    /// Task hub for background work (Phase 07E).
    pub fn tasks(&self) -> std::sync::Arc<crate::runtime::async_task::TaskHub> {
        self.hub.clone()
    }

    /// Installs the host wake callback (invoked from worker
    /// threads when a task completes; see `TaskHub`).
    pub fn set_wake_callback(&self, callback: impl Fn() + Send + Sync + 'static) {
        self.hub.set_wake_callback(callback);
    }

    /// Registers (or replaces) an app-scoped service.
    pub fn provide_service<T: Send + Sync + 'static>(&self, service: std::sync::Arc<T>) {
        self.services.provide(service);
    }

    /// Resolves an app-scoped service by type.
    pub fn service<T: Send + Sync + 'static>(&self) -> Option<std::sync::Arc<T>> {
        self.services.get()
    }

    /// Drains completed background tasks into signals and
    /// handles (Phase 07E). Called at tick/flush/dispatch
    /// boundaries on the UI thread; returns delivered count.
    pub fn drain_async(&mut self) -> usize {
        // RT-18: after termination nothing is delivered (the
        // hub is shut down; completions stay queued/dropped).
        if self.lifecycle != LifecycleState::Active {
            return 0;
        }
        let delivered = self.hub.deliver_all();
        if delivered > 0 {
            // Delivery itself is a state change (signals
            // bound to results may have no notifier of
            // their own, e.g. standalone handles).
            self.merge_pending(Invalidation::Rebuild);
        }
        delivered
    }

    /// Solicita reconstruir la raíz y renderizarla en el
    /// próximo `flush`. Varias solicitudes se agrupan en una
    /// sola reconstrucción y un solo render.
    pub fn invalidate(&mut self) {
        self.merge_pending(Invalidation::Rebuild);
    }

    /// Replaces the root theme and schedules a rebuild, so
    /// every themed property (and the layout values derived
    /// from tokens) is re-resolved on the next frame.
    pub fn set_theme(&mut self, theme: MaterialTheme) {
        self.config.theme = theme;
        self.invalidate();
    }

    /// Installs host-reported window insets (Phase 07C,
    /// logical px). Stored for the next builds' viewport
    /// snapshots; hosts resizing the frame call this before
    /// rebuilding (the Android host does). Does not schedule
    /// a rebuild by itself.
    pub fn set_window_insets(&mut self, insets: crate::widgets::WindowInsets) {
        let clean = |value: f32| {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                0.0
            }
        };
        self.window_insets = crate::widgets::WindowInsets {
            top: clean(insets.top),
            left: clean(insets.left),
            bottom: clean(insets.bottom),
            right: clean(insets.right),
        };
    }

    /// Installs the window-inset area the host frame
    /// already excludes from the drawable area (Phase
    /// 07H.2), so `SafeArea` only pads for the unconsumed
    /// remainder. `None` semantics (never calling this)
    /// assume the host consumed all reported insets —
    /// correct for content-rect hosts like Android. A
    /// full-bleed host (frame under the system bars)
    /// passes `WindowInsets::ZERO` to let `SafeArea`
    /// apply the insets itself. Does not schedule a
    /// rebuild by itself.
    pub fn set_consumed_insets(&mut self, insets: crate::widgets::WindowInsets) {
        let clean = |value: f32| {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                0.0
            }
        };
        self.consumed_insets = Some(crate::widgets::WindowInsets {
            top: clean(insets.top),
            left: clean(insets.left),
            bottom: clean(insets.bottom),
            right: clean(insets.right),
        });
    }

    /// Consumed insets in effect: the installed value, or
    /// all window insets when none was installed.
    pub fn consumed_insets(&self) -> crate::widgets::WindowInsets {
        self.consumed_insets.unwrap_or(self.window_insets)
    }

    /// Installs the layout debug inspector configuration
    /// (Phase 07H.2) for subsequent renders. In release
    /// builds it is stored but never acted on. Builds
    /// may instead claim one per build through
    /// `BuildContext::set_layout_debug_config`.
    pub fn set_layout_debug_config(&mut self, config: crate::LayoutDebugConfig) {
        self.layout_debug_config = config;
        self.frame.set_layout_debug(config);
    }

    /// Layout debug inspector configuration in effect.
    pub fn layout_debug_config(&self) -> crate::LayoutDebugConfig {
        self.layout_debug_config
    }

    /// Overflow reports from the last render (Phase
    /// 07H.2; debug builds with the overflow inspector
    /// on, empty otherwise).
    pub fn overflow_reports(&self) -> &[crate::OverflowReport] {
        self.frame.overflow_reports()
    }

    /// Unconsumed insets handed to `SafeArea` measurement:
    /// window insets minus consumed area, plus overlay
    /// keyboard occlusion at the bottom. Resized hosts
    /// report zero occlusion, so the keyboard shrink is
    /// never applied twice.
    fn effective_safe_insets(&self) -> crate::widgets::WindowInsets {
        let consumed = self.consumed_insets.unwrap_or(self.window_insets);
        let mut safe = self.window_insets.saturating_sub(consumed);
        if self.keyboard_height.is_finite() && self.keyboard_height > 0.0 {
            safe.bottom += self.keyboard_height;
        }
        safe
    }

    /// Pushes the current safe insets + debug config
    /// into the frame (before renders and measure passes).
    fn sync_frame_layout_inputs(&mut self) {
        self.frame.set_safe_insets(self.effective_safe_insets());
        self.frame.set_layout_debug(self.layout_debug_config);
    }

    /// Reports overlay-keyboard occlusion in logical px
    /// (Phase 07C) for hosts that do not resize the window
    /// for the keyboard. A positive height also marks the
    /// keyboard visible; zero clears the occlusion.
    pub fn set_keyboard_occlusion(&mut self, height: f32) {
        self.keyboard_height = if height.is_finite() && height > 0.0 {
            height
        } else {
            0.0
        };
        self.keyboard_visible = self.keyboard_height != 0.0;
    }

    /// Current viewport snapshot (Phase 07C) from the live
    /// frame size plus installed insets/keyboard metrics.
    /// Builds normally read it through `BuildContext::viewport()`.
    pub fn viewport(&self) -> crate::widgets::ViewportInfo {
        let (logical_width, logical_height) = self.frame.dimensions();
        let mut viewport = crate::widgets::ViewportInfo::from_frame(
            logical_width as f32,
            logical_height as f32,
            self.frame.density(),
            self.window_insets,
            self.keyboard_visible || self.keyboard_height > 0.0,
            self.keyboard_height,
        );
        viewport.reduced_motion = self.reduced_motion();
        viewport
    }

    /// Reduced motion currently in effect (Phase 07G):
    /// host override when set, else the theme tokens.
    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion_override
            .unwrap_or(self.config.theme().tokens.motion.reduced_motion)
    }

    /// Installs the host-reported reduced-motion preference
    /// (Phase 07G; read-only device queries on hosts, never
    /// a settings write) and schedules a rebuild so motion
    /// tokens re-resolve.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if self.reduced_motion_override != Some(reduced) {
            self.reduced_motion_override = Some(reduced);
            self.invalidate();
        }
    }

    /// Current hover target button (Phase 07G), if any.
    pub fn hovered_button(&self) -> Option<ButtonId> {
        self.hovered_button
    }

    /// System cursor for the current pointer state
    /// (Phase 07G): the pressed control wins (Grab grows
    /// into Grabbing), then the hovered control's
    /// registered cursor, then Pointer over any enabled
    /// button, else Default. Hosts apply it natively.
    pub fn current_cursor(&self) -> CursorKind {
        let registered = |id: ButtonId| {
            self.cursors
                .iter()
                .rev()
                .find(|(existing, _)| *existing == id)
                .map(|(_, kind)| *kind)
        };
        if let Some(pressed) = self.frame.pressed_button()
            && let Some(kind) = registered(pressed)
        {
            return if kind == CursorKind::Grab {
                CursorKind::Grabbing
            } else {
                kind
            };
        }
        if let Some(hovered) = self.hovered_button {
            if let Some(kind) = registered(hovered) {
                return kind;
            }
            return CursorKind::Pointer;
        }
        CursorKind::Default
    }

    /// Solicita repintar la raíz vigente sin reconstruirla.
    pub fn request_redraw(&mut self) {
        self.merge_pending(Invalidation::Paint);
    }

    /// Actualiza texto en el árbol existente y conserva el cambio en futuras
    /// composiciones por eventos, sin volver a ejecutar `Application::build`.
    pub fn patch_live_text(&mut self, before: &str, after: &str) -> bool {
        if self.root.count_live_text(before) != 1 || self.root.count_live_text(after) != 0 {
            return false;
        }
        self.root.replace_live_text(before, after);
        if let Some((_, value)) = self.live_text.iter_mut().find(|(_, value)| value == before) {
            *value = after.to_owned();
        } else {
            self.live_text.push((before.to_owned(), after.to_owned()));
        }
        self.request_redraw();
        true
    }

    /// Replaces one declared region while retaining the application and runtime.
    pub fn patch_live_layout(&mut self, name: &str, source: &str) -> Result<(), String> {
        let layout = crate::live_layout::LiveLayout::parse(source)?;
        let region = self
            .root
            .find_live_region(name)
            .ok_or_else(|| format!("la región {name} no está en la vista activa"))?;
        *region = layout
            .build(self.config.theme(), |key| self.application.live_value(key))
            .live_region(name);
        self.frame.pointer_cancel();
        self.capture_session = None;
        self.live_layouts.insert(name.to_owned(), layout);
        self.request_redraw();
        Ok(())
    }

    /// Aplica la invalidación pendiente, como mucho una vez:
    /// `None` no hace nada, `Paint` renderiza, `Rebuild`
    /// reconstruye y renderiza. Si el render falla, la
    /// invalidación se conserva para un `flush` posterior
    /// (en el caso `Rebuild` la raíz ya reconstruida se
    /// reconstruirá de nuevo al reintentar).
    pub fn flush(&mut self) -> io::Result<()> {
        if self.lifecycle == LifecycleState::Suspended {
            // Suspendido: nunca renderiza ni pierde lo pendiente.
            return Ok(());
        }
        self.ensure_active("aplicar invalidaciones")?;
        let _ = self.flush_inner(None)?;
        Ok(())
    }

    /// Como `flush`, registrando el frame en `at` si renderiza.
    /// Returns `(rendered, rebuilt)` sampled inside the flush
    /// after the async drain (RT-18): a completion drained here
    /// that merges `Rebuild` counts as rebuilt even when the
    /// pending rank was only `Paint` before the drain.
    fn flush_inner(&mut self, at: Option<Instant>) -> io::Result<(bool, bool)> {
        self.drain_async();
        // Snapshot after draining: merges from completions
        // are part of this flush's work; merges during the
        // rebuild/render below bump the epoch and survive
        // (RT-01) instead of being erased by the clear.
        let epoch = self.pending_epoch();
        match self.pending_now() {
            Invalidation::None => Ok((false, false)),
            Invalidation::Paint => {
                self.render_at(at)?;
                self.clear_pending(epoch);
                Ok((true, false))
            }
            Invalidation::Rebuild => {
                self.rebuild_root().map_err(state_io)?;
                self.render_at(at)?;
                self.clear_pending(epoch);
                Ok((true, true))
            }
        }
    }

    /// Scheduler temporal vigente.
    pub fn scheduler(&self) -> &FrameScheduler {
        &self.scheduler
    }

    /// Ritmo objetivo de frames (p. ej. 30, 60, 90, 120 Hz;
    /// cualquier valor en 1..=1000). No afirma sincronización
    /// con el refresco físico: es un intervalo de temporizador.
    pub fn set_target_frame_rate(&mut self, hz: u32) -> io::Result<()> {
        self.ensure_not_terminated("configurar el ritmo de frames")?;
        if hz == 0 || hz > 1000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("frecuencia de frame inválida: {hz} Hz"),
            ));
        }
        self.scheduler.set_interval(Duration::from_secs(1) / hz);
        Ok(())
    }

    /// Sets the target frame interval (06F pacing): hosts
    /// that can query the display refresh rate (e.g. 90/120
    /// Hz panels) should call this once at startup. The
    /// scheduler grid advances by this interval; it does
    /// not replace the host's own vsync/choreographer path.
    pub fn set_frame_interval(&mut self, interval: Duration) {
        self.scheduler.set_interval(interval);
    }

    /// Current target frame interval.
    pub fn frame_interval(&self) -> Duration {
        self.scheduler.interval()
    }

    /// Tiempo que el host puede esperar antes del próximo
    /// frame temporal, o `None` para bloquear indefinidamente
    /// (sin animación ni trabajo pendiente, en suspensión o
    /// tras terminar). Determinista respecto a `now`.
    pub fn frame_wait(&self, now: Instant) -> Option<Duration> {
        if !self.is_active() {
            return None;
        }
        // Async completions wake the host immediately
        // (Phase 07E): the next tick drains them.
        if self.hub.has_pending() {
            return Some(Duration::ZERO);
        }
        let tooltip_wait = self.tooltip_wait(now);
        if !self.scheduler.animation_active()
            && !self.keyboard_scroll.is_active()
            && self.pending_now() == Invalidation::None
            && !self.application.wants_periodic_ticks()
            && !self.animation_registry.values().any(|c| c.is_active())
            && tooltip_wait.is_none()
        {
            return None;
        }
        let mut wait = self.scheduler.time_until_due(now);
        if let Some(remaining) = tooltip_wait {
            wait = wait.min(remaining);
        }
        Some(wait)
    }

    /// Avanza el trabajo temporal en `now` (reloj monotónico
    /// del host): deja avanzar a la aplicación, invalida si
    /// cambió, y ejecuta como máximo un `flush` si el
    /// intervalo objetivo ya venció. Nunca renderiza en
    /// suspensión (resetea la referencia temporal para no
    /// acumular deuda) y devuelve error si terminó.
    pub fn tick(&mut self, now: Instant) -> io::Result<FrameOutcome> {
        self.ensure_not_terminated("ejecutar un tick")?;
        if now > self.now_hint {
            self.now_hint = now;
        }
        if self.lifecycle == LifecycleState::Suspended {
            self.scheduler.reset_reference(now);
            return Ok(FrameOutcome::new(
                false,
                false,
                self.scheduler.animation_active(),
            ));
        }

        // Async completions land before the app tick so
        // results are visible to it in the same frame.
        let delivered = self.drain_async();
        let elapsed = self.scheduler.begin_tick(now);
        let step = self.application.tick(elapsed);
        if step.changed {
            self.invalidate();
        }
        // Claimed animation controllers advance by real
        // elapsed time (Phase 07F); suspended ticks never
        // reach here, and the scheduler reference resets
        // while suspended, so resume does not jump.
        let mut animations_changed = false;
        let mut animations_active = false;
        if self.reduced_motion() {
            // Phase 07G: decorative animations land on
            // their final state immediately (no cycling).
            for controller in self.animation_registry.values() {
                if controller.is_active() {
                    controller.finish();
                    animations_changed = true;
                }
            }
        } else {
            for controller in self.animation_registry.values() {
                animations_changed |= controller.advance(elapsed);
                animations_active |= controller.is_active();
            }
        }
        if animations_changed {
            self.merge_pending(Invalidation::Rebuild);
        }
        self.scheduler
            .set_animation_active(step.needs_next_frame || animations_active);

        // Tooltip reveal (Phase 07G): announce exactly once
        // when continuous hover crosses the delay.
        let mut tooltip_announced_now = false;
        if let Some(id) = self.hovered_button
            && self.tooltip_anchors.contains(&id)
            && self.hover_tooltip_announced != Some(id)
            && let Some(since) = self.hover_since
            && now.saturating_duration_since(since) >= crate::widgets::TOOLTIP_DELAY
        {
            self.hover_tooltip_announced = Some(id);
            self.merge_pending(Invalidation::Rebuild);
            tooltip_announced_now = true;
        }

        if !self.scheduler.is_due(now)
            && delivered == 0
            && !animations_changed
            && !tooltip_announced_now
        {
            return Ok(FrameOutcome::new(
                false,
                false,
                step.needs_next_frame
                    || animations_active
                    || self.keyboard_scroll.is_active()
                    || self.pending_now() != Invalidation::None,
            ));
        }

        let mut scroll_invalidation = Invalidation::None;
        self.keyboard_scroll.advance(now, |id, offset| {
            if self.frame.scroll_offset(id) != offset {
                self.frame.set_scroll_offset(id, offset);
                let invalidation = if self.root.contains_virtual_scroll(id) {
                    Invalidation::Rebuild
                } else {
                    Invalidation::Paint
                };
                scroll_invalidation = scroll_invalidation.merge(invalidation);
            }
        });
        self.merge_pending(scroll_invalidation);
        // RT-18: rebuilt is sampled inside the flush (after
        // its async drain), not before it.
        let (rendered, rebuilt) = self.flush_inner(Some(now))?;
        Ok(FrameOutcome::new(
            rendered,
            rebuilt,
            step.needs_next_frame
                || animations_active
                || self.keyboard_scroll.is_active()
                || self.pending_now() != Invalidation::None,
        ))
    }

    /// Ejecuta `update` sobre la aplicación y, solo si devuelve
    /// `true` (hubo cambio, p. ej. `State::set`), solicita una
    /// reconstrucción agrupada. Es la vía para integrar
    /// `State` sin suscripciones: quien muta decide si hubo
    /// cambio. Mutar vía `application_mut()` no invalida por
    /// sí solo; hace falta `invalidate()` o esta vía. En
    /// suspensión sí ejecuta y conserva la invalidación; tras
    /// terminar devuelve error sin ejecutar el closure.
    pub fn update(&mut self, update: impl FnOnce(&mut A) -> bool) -> io::Result<bool> {
        self.ensure_not_terminated("actualizar la aplicación")?;
        let changed = update(&mut self.application);
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    /// Reconstruye la raíz aplicando el contexto de estado. Si
    /// la construcción registra un error, la raíz y las
    /// asociaciones anteriores se conservan y ningún estado se
    /// libera (GC solo tras construcción aplicada).
    /// Instantánea para el contexto de la próxima construcción.
    fn diagnostics_snapshot(&self) -> DiagnosticsInfo {
        let history_summary = self.frame_history.summarize();
        let (logical_width, logical_height) = self.frame.dimensions();
        let (physical_width, physical_height) = self.frame.pixel_dimensions();
        let stats = self.frame.typography().cache_stats();
        let frame_stats = self.frame.frame_stats();
        let gpu = self.frame.gpu_info();
        DiagnosticsInfo {
            logical_width,
            logical_height,
            physical_width,
            physical_height,
            density: self.frame.density(),
            inset_top: self.window_insets.top,
            inset_left: self.window_insets.left,
            inset_bottom: self.window_insets.bottom,
            inset_right: self.window_insets.right,
            keyboard_visible: self.keyboard_visible || self.keyboard_height > 0.0,
            keyboard_height: self.keyboard_height,
            reduced_motion: self.reduced_motion(),
            layout_debug: self.layout_debug_config,
            overflow_reports: self.frame.overflow_reports().len(),
            framebuffer_bytes: physical_width
                .saturating_mul(physical_height)
                .saturating_mul(3),
            glyph_entries: stats.entries,
            glyph_used_bytes: stats.used_bytes,
            glyph_hits: stats.hits,
            glyph_misses: stats.misses,
            pending_invalidation: format!("{:?}", self.pending_now()),
            lifecycle: format!("{:?}", self.lifecycle),
            focused_widget: self
                .focus
                .focused()
                .map(|key| format!("{}:{}", key.scope(), key.name())),
            last_focus_from: self.focus.last_transition().and_then(|tr| {
                tr.from
                    .as_ref()
                    .map(|key| format!("{}:{}", key.scope(), key.name()))
            }),
            last_focus_to: self.focus.last_transition().and_then(|tr| {
                tr.to
                    .as_ref()
                    .map(|key| format!("{}:{}", key.scope(), key.name()))
            }),
            window_focused: self.focus.window_focused(),
            retained_states: self.store.len(),
            draw_commands: frame_stats.draw_commands,
            display_list_bytes: frame_stats.display_list_bytes,
            layout_ms: frame_stats.layout_duration.as_secs_f64() * 1e3,
            composition_ms: frame_stats.composition_duration.as_secs_f64() * 1e3,
            raster_ms: frame_stats.raster_duration.as_secs_f64() * 1e3,
            layers_active_max: frame_stats.layers_active_max,
            layers_completed: frame_stats.layers_completed,
            surfaces_allocated: frame_stats.surfaces_allocated,
            surfaces_reused: frame_stats.surfaces_reused,
            intermediate_bytes: frame_stats.intermediate_bytes,
            peak_intermediate_bytes: frame_stats.peak_intermediate_bytes,
            layer_composite_ms: frame_stats.layer_composite_duration.as_secs_f64() * 1e3,
            filter_ms: frame_stats.filter_duration.as_secs_f64() * 1e3,
            pixels_processed: frame_stats.pixels_processed,
            gpu_available: gpu.available,
            gpu_device_name: gpu.device_name.clone(),
            gpu_device_type: gpu.device_type.clone(),
            gpu_api_version: gpu.api_version.clone(),
            gpu_draw_calls: gpu.draw_calls,
            gpu_memory_bytes: gpu.memory_bytes,
            gpu_unsupported_ops: gpu.unsupported_ops.clone(),
            gpu_submit_ms: gpu.submit_duration.as_secs_f64() * 1e3,
            gpu_time_ms: gpu.gpu_time_ns as f64 / 1e6,
            gpu_readbacks: gpu.readbacks,
            gpu_present_mode: gpu.present_mode.clone(),
            gpu_swapchain_images: gpu.swapchain_images,
            gpu_frames_in_flight: gpu.frames_in_flight,
            gpu_batches: gpu.batches,
            gpu_textures: gpu.textures,
            gpu_texture_hits: gpu.texture_hits,
            gpu_texture_misses: gpu.texture_misses,
            gpu_atlas_pages: gpu.atlas_pages,
            gpu_atlas_glyphs: gpu.atlas_glyphs,
            gpu_atlas_hits: gpu.atlas_hits,
            gpu_atlas_misses: gpu.atlas_misses,
            gpu_atlas_uploads: gpu.atlas_uploads,
            gpu_atlas_upload_bytes: gpu.atlas_upload_bytes,
            gpu_atlas_evictions: gpu.atlas_evictions,
            gpu_text_draw_calls: gpu.text_draw_calls,
            gpu_path_masks: gpu.path_masks,
            gpu_mask_hits: gpu.mask_hits,
            gpu_mask_misses: gpu.mask_misses,
            gpu_vector_triangles: gpu.vector_triangles,
            gpu_tessellation_duration: gpu.tessellation_duration,
            gpu_text_segment_copies: gpu.text_segment_copies,
            gpu_text_segment_copies_frame: gpu.text_segment_copies_frame,
            gpu_text_segment_bytes: gpu.text_segment_bytes,
            gpu_layers_completed: gpu.layers_completed,
            gpu_layer_depth_max: gpu.layer_depth_max,
            gpu_effect_passes: gpu.effect_passes,
            gpu_blur_duration: gpu.blur_duration,
            gpu_shadow_duration: gpu.shadow_duration,
            gpu_mask_duration: gpu.mask_duration,
            gpu_backdrop_duration: gpu.backdrop_duration,
            gpu_composite_duration: gpu.composite_duration,
            gpu_pixels_processed: gpu.pixels_processed,
            gpu_targets_active: gpu.targets_active,
            gpu_targets_allocated: gpu.targets_allocated,
            gpu_targets_reused: gpu.targets_reused,
            gpu_target_bytes_in_use: gpu.target_bytes_in_use,
            gpu_target_bytes_retained: gpu.target_bytes_retained,
            gpu_target_bytes_pending: gpu.target_bytes_pending,
            gpu_target_bytes_peak: gpu.target_bytes_peak,
            gpu_descriptor_sets_live: gpu.descriptor_sets_live,
            backend_requested: backend_requested_name(self.config.backend_preference()),
            gpu_swapchain_recreations: gpu.swapchain_recreations,
            gpu_surface_format: gpu.surface_format.clone(),
            gpu_surface_transform: gpu.surface_transform.clone(),
            frame_id: frame_stats.frame_id,
            frame_total_ms: frame_stats.total_duration.as_secs_f64() * 1e3,
            build_ms: self.last_build_duration.as_secs_f64() * 1e3,
            event_ms: self.last_event_duration.as_secs_f64() * 1e3,
            gpu_execution_ms: frame_stats
                .gpu_execution_duration
                .map(|d| d.as_secs_f64() * 1e3),
            gpu_acquire_ms: frame_stats
                .gpu_acquire_duration
                .map(|d| d.as_secs_f64() * 1e3),
            gpu_present_ms: frame_stats.gpu_present_duration.as_secs_f64() * 1e3,
            gpu_frames_skipped: frame_stats.gpu_frames_skipped,
            history_count: history_summary.count,
            history_median_ms: history_summary.median_ns as f64 / 1e6,
            history_p95_ms: history_summary.p95_ns as f64 / 1e6,
            history_p99_ms: history_summary.p99_ns as f64 / 1e6,
            history_min_ms: history_summary.min_ns as f64 / 1e6,
            history_max_ms: history_summary.max_ns as f64 / 1e6,
            history_jitter_ms: history_summary.jitter_ns as f64 / 1e6,
            history_slow_frames: history_summary.slow_frames,
            history_totals_ms: self.frame_history.totals_ms(),
            frames_requested: self.frames_requested,
            frames_executed: self.frames_executed,
            frames_presented: self.frames_presented,
            gpu_mem_framebuffer_bytes: gpu.memory_framebuffer_bytes,
            gpu_mem_vertex_bytes: gpu.memory_vertex_bytes,
            gpu_mem_atlas_bytes: gpu.memory_atlas_bytes,
            gpu_mem_texture_bytes: gpu.memory_texture_bytes,
            gpu_mem_mask_bytes: gpu.memory_mask_bytes,
            gpu_mem_pool_bytes: gpu.memory_pool_bytes,
            gpu_memory_peak_bytes: gpu.memory_peak_bytes,
            gpu_targets_destroyed: gpu.targets_destroyed,
            gpu_pool_reuse_misses: gpu.pool_reuse_misses,
            gpu_budget_aggregate_bytes: gpu.budget_aggregate_bytes,
            gpu_budget_exceeded: gpu.budget_exceeded,
            recon_visited: self.recon_last.visited,
            recon_unchanged: self.recon_last.unchanged,
            recon_updated: self.recon_last.updated,
            recon_inserted: self.recon_last.inserted,
            recon_removed: self.recon_last.removed,
            recon_replaced: self.recon_last.replaced,
            recon_reordered: self.recon_last.reordered,
            recon_duplicates: self.recon_last.duplicates,
            layout_cache_hits: frame_stats.layout_cache_hits,
            layout_cache_misses: frame_stats.layout_cache_misses,
            damage_regions: frame_stats.damage_regions,
            damage_area_percent: frame_stats.damage_area_percent,
            damage_full: frame_stats.damage_full,
            partial_raster: frame_stats.partial_raster,
            reused_frame: frame_stats.reused_frame,
            commands_reused: frame_stats.commands_reused,
            commands_executed: frame_stats.commands_executed,
            retained_commands: frame_stats.retained_commands,
            retained_bytes: frame_stats.retained_bytes,
            layer_cache_hits: frame_stats.layer_cache_hits,
            layer_cache_misses: frame_stats.layer_cache_misses,
            retained_layers: gpu.retained_layers,
            backend_reason: frame_stats.backend_reason.to_string(),
            vector_mode: gpu.vector_mode.to_string(),
            vector_compute_supported: gpu.compute_supported,
            vector_jobs_gpu: gpu.vector_jobs_gpu,
            vector_jobs_hybrid: gpu.vector_jobs_hybrid,
            vector_fallbacks: gpu.vector_fallbacks,
            vector_dispatches: gpu.vector_dispatches,
            vector_edges: gpu.vector_edges,
            vector_geometry_bytes: gpu.vector_geometry_bytes,
            vector_geometry_duration: gpu.vector_geometry_duration,
            vector_coverage_duration: gpu.vector_coverage_duration,
            backend: self.frame.backend_name().to_string(),
        }
    }

    /// Pointer snapshot installed into the next build
    /// context (Phase 07G): hover/press targets, the
    /// focused destination's button, and hover age
    /// against the last known clock.
    fn pointer_snapshot_with(
        &self,
        focus: &focus::FocusManager,
    ) -> (
        Option<ButtonId>,
        Option<ButtonId>,
        Option<ButtonId>,
        Duration,
    ) {
        let focused_button = focus.focused().and_then(|key| {
            focus
                .destinations()
                .iter()
                .find(|d| &d.key == key)
                .and_then(|d| d.button_id)
        });
        let hover_age = self
            .hover_since
            .map(|since| self.now_hint.saturating_duration_since(since))
            .unwrap_or(Duration::ZERO);
        (
            self.hovered_button,
            self.frame.pressed_button(),
            focused_button,
            hover_age,
        )
    }

    fn rebuild_root(&mut self) -> Result<(), StateError> {
        // A hovered control removed by the last applied
        // build is no longer hovered (Phase 07G): drop the
        // stale target before snapshotting. Hit areas
        // refresh on the next render, so this settles.
        if let Some(hovered) = self.hovered_button
            && !self.frame.has_button(hovered)
        {
            self.hovered_button = None;
            self.hover_since = None;
            self.hover_tooltip_announced = None;
        }
        // RT-17: multi-pass rebuilds are staged. Passes build
        // into local state (root, registries, focus shadow,
        // builder constraints); nothing is committed to `self`
        // until a pass completes without triggering another,
        // so a failing later pass leaves the previously
        // applied root and registries untouched. The store is
        // the exception: it is taken once and restored on both
        // success and failure (claims made by a failed build
        // stay claimed, as before — only the applied root and
        // registries are transactional).
        //
        // The diagnostics snapshot is taken before the store
        // is taken out, so `retained_states` reports the real
        // retained count instead of the emptied store (RT-17).
        let diagnostics = self.diagnostics_snapshot();
        let scroll_offsets = self.frame.scroll_offsets_snapshot();
        let mut store = std::mem::take(&mut self.store);
        let mut staged_focus = self.focus.clone();
        let mut staged_constraints = self.builder_constraints.clone();
        let mut staged_unconverged_warned = self.builder_unconverged_warned;
        let mut staged_root: Option<View> = None;
        let mut staged_outcome: Option<BuildOutcome> = None;
        let mut builder_corrections = 0u8;
        // Como máximo tres pasadas: si la validación del foco
        // libera el destino (ya no existe o está deshabilitado),
        // se reconstruye una vez más para que la raíz aplicada
        // ya refleje el foco liberado en este mismo frame; y una
        // pasada extra cuando los LayoutBuilder (07H.2) cambian
        // sus constraints locales tras la medición.
        for _pass in 0..3 {
            let focused = staged_focus.focused().cloned();
            let build_started = Instant::now();
            let (hovered, pressed, focused_button, hover_age) =
                self.pointer_snapshot_with(&staged_focus);
            let built = build_with_store(
                &self.application,
                self.config.theme(),
                &mut store,
                diagnostics.clone(),
                scroll_offsets.clone(),
                focused,
                &BuildShared {
                    pending: self.pending.clone(),
                    hub: self.hub.clone(),
                    services: self.services.clone(),
                    hovered,
                    pressed,
                    focused_button,
                    hover_age,
                    builder_constraints: staged_constraints.clone(),
                },
            );
            self.last_build_duration = build_started.elapsed();
            let (mut root, outcome) = match built {
                Ok(pair) => pair,
                Err(error) => {
                    // Discard every staged pass result; restore
                    // the (mutated) store and keep the applied
                    // root/registries/focus as they were.
                    self.store = store;
                    return Err(error);
                }
            };
            {
                let mut stats = history::ReconStats::default();
                let previous = staged_root.as_ref().unwrap_or(&self.root);
                history::reconcile(previous, &root, &mut stats);
                self.recon_last = stats;
            }
            for (name, layout) in &self.live_layouts {
                if let Some(region) = root.find_live_region(name) {
                    *region = layout
                        .build(self.config.theme(), |key| self.application.live_value(key))
                        .live_region(name);
                }
            }
            for (before, after) in &self.live_text {
                root.replace_live_text(before, after);
            }
            let focus_released = staged_focus.apply_registry(outcome.destinations.clone());
            // LayoutBuilder pass (Phase 07H.2/M03, RT-12/13):
            // measure the staged tree; while allotments keep
            // changing, rebuild with them (at most 2
            // corrections, then warn once and render with the
            // last measured set). Measure errors keep the
            // previous constraints (warned once) instead of
            // silently storing an empty map. Builders that
            // disappeared prune their stale constraints.
            let mut builder_continue = false;
            if outcome.layout_builders.is_empty() {
                if !staged_constraints.is_empty() {
                    staged_constraints =
                        std::sync::Arc::new(std::collections::HashMap::new());
                }
                staged_unconverged_warned = false;
            } else {
                self.sync_frame_layout_inputs();
                match self.frame.measure_layout_builders(&root) {
                    Ok(measured) => {
                        if measured != *staged_constraints {
                            if builder_corrections < 2 {
                                builder_corrections += 1;
                                staged_constraints =
                                    std::sync::Arc::new(measured);
                                builder_continue = true;
                            } else if !staged_unconverged_warned {
                                staged_unconverged_warned = true;
                                #[cfg(debug_assertions)]
                                eprintln!(
                                    "[kairux layout] LayoutBuilder constraints did not converge after 2 corrections; rendering with the last measured allotments"
                                );
                            }
                        } else {
                            staged_unconverged_warned = false;
                        }
                    }
                    Err(error) => {
                        if !staged_unconverged_warned {
                            staged_unconverged_warned = true;
                            eprintln!(
                                "[kairux layout] LayoutBuilder measure failed ({error}); keeping previous constraints"
                            );
                        }
                    }
                }
            }
            staged_root = Some(root);
            staged_outcome = Some(outcome);
            if builder_continue {
                continue;
            }
            if !focus_released {
                break;
            }
        }
        // Commit the last staged pass atomically.
        let (root, outcome) = (
            staged_root.expect("rebuild loop runs at least one pass"),
            staged_outcome.expect("rebuild loop runs at least one pass"),
        );
        self.root = root;
        self.bindings = outcome.bindings;
        self.pointer_bindings = outcome.pointer_bindings;
        self.back_bindings = outcome.back_bindings;
        self.signal_subscriptions = outcome.signal_subscriptions;
        self.animation_registry = outcome.animation_handles.into_iter().collect();
        self.key_bindings = outcome.key_bindings;
        self.cursors = outcome.cursors;
        self.value_bindings = outcome.value_bindings;
        self.tooltip_anchors = outcome.tooltip_anchors;
        self.text_bindings = outcome.text_bindings;
        self.virtual_windows = outcome.windows;
        if let Some(config) = outcome.layout_debug {
            self.layout_debug_config = config;
            self.frame.set_layout_debug(config);
        }
        self.focus = staged_focus;
        self.builder_constraints = staged_constraints;
        self.builder_unconverged_warned = staged_unconverged_warned;
        self.store = store;
        Ok(())
    }

    // --- Focus Manager (ver runtime::focus) ---

    /// Destino enfocado actualmente, si lo hay.
    pub fn focused_widget(&self) -> Option<&WidgetKey> {
        self.focus.focused()
    }

    pub fn is_focused(&self, key: &WidgetKey) -> bool {
        self.focus.is_focused(key)
    }

    /// Destinos registrados en la última construcción aplicada.
    pub fn focus_destination_count(&self) -> usize {
        self.focus.destination_count()
    }

    pub fn last_focus_transition(&self) -> Option<&FocusTransition> {
        self.focus.last_transition()
    }

    /// Foco de ventana informado por el host (no altera el lógico).
    pub fn window_focused(&self) -> bool {
        self.focus.window_focused()
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        self.focus.set_window_focused(focused);
    }

    /// Recupera (y limpia) el error del último comando de foco
    /// ejecutado tras un click vía `pointer_up`.
    pub fn take_focus_error(&mut self) -> Option<FocusError> {
        self.last_focus_error.take()
    }

    /// Solicita el foco para un destino registrado. Suspendido:
    /// no-op que devuelve `false` (la identidad se conserva y
    /// podrá solicitarse al reanudar). Sin cambio efectivo no
    /// invalida.
    pub fn request_focus(&mut self, key: &WidgetKey) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.request(key)?;
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    pub fn clear_focus(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.clear();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    /// Siguiente destino habilitado (sin circular).
    pub fn focus_next(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.focus_next();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    /// Anterior destino habilitado (sin circular).
    pub fn focus_previous(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.focus_previous();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    fn execute_focus_command(&mut self, command: FocusCommand) -> Result<bool, FocusError> {
        match command {
            FocusCommand::Request(key) => self.request_focus(&key),
            FocusCommand::Next => self.focus_next(),
            FocusCommand::Previous => self.focus_previous(),
            FocusCommand::Clear => self.clear_focus(),
        }
    }

    /// Fires a pointer Enter/Leave phase (Phase 07G) to the
    /// pointer binding registered for `id`, if any. Returns
    /// whether the handler changed state.
    fn invoke_hover_phase(&mut self, id: ButtonId, phase: PointerPhase) -> bool {
        let Some(position) = self.pointer_bindings.iter().position(|b| b.id() == id) else {
            return false;
        };
        let Some(rect) = self.frame.area_for_button(id) else {
            return false;
        };
        let sample = PointerSample {
            phase,
            x: self.hover_pos.0,
            y: self.hover_pos.1,
            rect,
            text_offset: None,
        };
        self.pointer_bindings[position].invoke(&mut self.store, &sample)
    }

    /// Moves the hover target (Phase 07G), firing Leave on
    /// the old and Enter on the new control. A rebuild runs
    /// only on an actual target change — steady movement
    /// inside one control never invalidates.
    fn set_hover_target(&mut self, target: Option<ButtonId>) -> io::Result<EventOutcome> {
        if target == self.hovered_button {
            return Ok(EventOutcome::default());
        }
        let old = self.hovered_button.take();
        self.hovered_button = target;
        self.hover_since = target.map(|_| self.now_hint);
        self.hover_tooltip_announced = None;
        if let Some(old_id) = old {
            self.invoke_hover_phase(old_id, PointerPhase::Leave);
        }
        if let Some(new_id) = target {
            self.invoke_hover_phase(new_id, PointerPhase::Enter);
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Hover movement (Phase 07G): only hover-capable
    /// devices (mouse/pen) move the target; hit-testing is
    /// the shared `Frame` path (overlap order, clipping,
    /// scroll offsets and overlay stack all apply).
    fn dispatch_hover(
        &mut self,
        x: usize,
        y: usize,
        device: PointerDevice,
    ) -> io::Result<EventOutcome> {
        if matches!(device, PointerDevice::Touch | PointerDevice::Unknown) {
            return Ok(EventOutcome::default());
        }
        self.hover_pos = (x, y);
        let target = self.frame.button_at(x, y);
        self.set_hover_target(target)
    }

    /// Queued tooltip reveal waiting on hover age (07G).
    fn tooltip_pending(&self) -> bool {
        matches!(
            (self.hovered_button, self.hover_since),
            (Some(id), Some(_))
                if self.hover_tooltip_announced != Some(id)
                    && self.tooltip_anchors.contains(&id)
        )
    }

    fn tooltip_wait(&self, now: Instant) -> Option<Duration> {
        if !self.tooltip_pending() {
            return None;
        }
        self.hover_since
            .map(|since| (since + crate::widgets::TOOLTIP_DELAY).saturating_duration_since(now))
    }

    /// Activates a button through the exact click path
    /// (Phase 07G keyboard/semantics entry): widget binding
    /// when present, else `Application::on_click`, plus the
    /// app focus-command follow-up — identical restrictions
    /// and rebuild semantics to a pointer click.
    fn activate_button(&mut self, id: ButtonId) -> io::Result<EventOutcome> {
        let position = self.bindings.iter().position(|binding| binding.id() == id);
        let changed = match position {
            Some(index) => self.bindings[index].invoke(&mut self.store),
            None => {
                self.application.on_click(id);
                true
            }
        };
        if position.is_none()
            && let Some(command) = self.application.take_focus_command()
        {
            match self.execute_focus_command(command) {
                Ok(true) => {
                    let rebuilt = self.rebuild_after_click();
                    if let Some(error) = self.last_build_error.take() {
                        return Err(state_io(error));
                    }
                    return Ok(EventOutcome::new(true, rebuilt));
                }
                Ok(false) => {}
                Err(error) => self.last_focus_error = Some(error),
            }
        }
        if !changed {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Typed key resolution (Phase 07G), in order:
    /// focused-control keys, scoped shortcuts (plain chars
    /// never preempt a focused text field), Tab/Escape
    /// structure, text editing for the focused editor, and
    /// finally Enter/Space activation of the focused
    /// destination's button.
    fn dispatch_key(&mut self, chord: KeyChord) -> io::Result<EventOutcome> {
        use crate::editing::EditCommand;
        let focused_key = self.focus.focused().cloned();
        let text_focused = focused_key
            .as_ref()
            .is_some_and(|key| self.text_bindings.iter().any(|b| b.key() == key));

        if let Some(focused) = &focused_key {
            let position = self.key_bindings.iter().position(|binding| {
                binding.requires_focus
                    && &binding.key == focused
                    && chord_matches(binding.chord, chord)
            });
            if let Some(position) = position
                && self.key_bindings[position].invoke(&mut self.store)
            {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }

        if !(text_focused && chord.is_plain_char()) {
            let max_depth = self.focus.max_overlay_depth();
            let position = self.key_bindings.iter().position(|binding| {
                !binding.requires_focus
                    && binding.overlay_depth == max_depth
                    && chord_matches(binding.chord, chord)
            });
            if let Some(position) = position
                && self.key_bindings[position].invoke(&mut self.store)
            {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }

        match chord.code {
            KeyCode::Tab => {
                return self.dispatch_focus(if chord.modifiers.shift {
                    FocusCommand::Previous
                } else {
                    FocusCommand::Next
                });
            }
            KeyCode::Escape => return self.dispatch_back(),
            _ => {}
        }

        if text_focused {
            let shift = chord.modifiers.shift;
            let command = match chord.code {
                KeyCode::Backspace => Some(EditCommand::Backspace),
                KeyCode::Delete => Some(EditCommand::Delete),
                KeyCode::Enter => Some(EditCommand::InsertNewline),
                KeyCode::ArrowLeft => Some(if shift {
                    EditCommand::ExtendSelectionLeft
                } else {
                    EditCommand::MoveLeft
                }),
                KeyCode::ArrowRight => Some(if shift {
                    EditCommand::ExtendSelectionRight
                } else {
                    EditCommand::MoveRight
                }),
                KeyCode::ArrowUp => Some(if shift {
                    EditCommand::ExtendSelectionUp
                } else {
                    EditCommand::MoveUp
                }),
                KeyCode::ArrowDown => Some(if shift {
                    EditCommand::ExtendSelectionDown
                } else {
                    EditCommand::MoveDown
                }),
                KeyCode::Home => Some(if shift {
                    EditCommand::ExtendSelectionStart
                } else {
                    EditCommand::MoveStart
                }),
                KeyCode::End => Some(if shift {
                    EditCommand::ExtendSelectionEnd
                } else {
                    EditCommand::MoveEnd
                }),
                KeyCode::Char('a' | 'A')
                    if chord.modifiers.control
                        && !chord.modifiers.alt
                        && !chord.modifiers.meta
                        && !chord.modifiers.alt_gr =>
                {
                    Some(EditCommand::SelectAll)
                }
                _ => None,
            };
            if let Some(command) = command {
                return self.dispatch_edit(crate::editing::EditEvent::Command(command));
            }
            return match chord.code {
                // AltGr chords are composing-layout text,
                // not commands, even when the host state
                // also carries Ctrl/Alt bits (X11 Mod5).
                KeyCode::Char(ch)
                    if chord.modifiers.alt_gr || !chord.modifiers.has_command_modifier() =>
                {
                    self.dispatch_edit(crate::editing::EditEvent::Text(ch.to_string()))
                }
                KeyCode::Space if !chord.modifiers.has_command_modifier() => {
                    self.dispatch_edit(crate::editing::EditEvent::Text(" ".to_string()))
                }
                _ => Ok(EventOutcome::default()),
            };
        }

        if (matches!(chord.code, KeyCode::Enter | KeyCode::Space)
            || chord.code == KeyCode::Char(' '))
            && !chord.modifiers.has_command_modifier()
        {
            let button_id = focused_key.as_ref().and_then(|key| {
                self.focus
                    .destinations()
                    .iter()
                    .find(|d| &d.key == key && d.enabled)
                    .and_then(|d| d.button_id)
            });
            if let Some(id) = button_id {
                return self.activate_button(id);
            }
        }
        Ok(EventOutcome::default())
    }

    /// Ejecuta un comando de foco desde `dispatch`: si cambió,
    /// reconstruye en el acto (mismo criterio que un click).
    /// Back/Escape resolution (Phase 07D): active editor
    /// under a visible keyboard first (closes the IME via
    /// focus clearing), then registered back bindings in
    /// reverse order, then `Application::on_back`, then the
    /// legacy focus clear. A consumed event rebuilds.
    /// Semantics tree collected by the last render
    /// (Phase 07G), in visual-tree traversal order.
    pub fn semantics_tree(&self) -> &[crate::widgets::SemanticsNode] {
        self.frame.semantics_nodes()
    }

    /// Performs an accessibility action (Phase 07G)
    /// through the same interaction paths as pointer and
    /// keyboard input: Activate/Toggle press the node's
    /// button at its bounds center (hit-testing, modal
    /// barriers, clipping and enabled state all apply as
    /// for a real click), Focus goes through the modal-
    /// aware focus manager, and value actions invoke the
    /// widget's registered setter. Disabled nodes, stale
    /// ids (removed since the last render) and actions a
    /// node does not declare are refused (`false`).
    /// `ScrollTo` is reported unsupported for now.
    pub fn perform_semantics_action(
        &mut self,
        id: crate::widgets::SemanticsId,
        action: crate::widgets::SemanticsAction,
    ) -> bool {
        if !self.is_active() {
            return false;
        }
        let Some(node) = self
            .frame
            .semantics_nodes()
            .iter()
            .find(|node| node.id == id)
            .cloned()
        else {
            return false;
        };
        if !node.enabled || !node.actions.contains(action.flag()) {
            return false;
        }
        use crate::widgets::SemanticsAction;
        match action {
            SemanticsAction::Activate | SemanticsAction::Toggle => {
                let Some(button_id) = node.button_id else {
                    return false;
                };
                let (x, y, w, h) = node.bounds;
                let cx = (x + w / 2.0).max(0.0) as usize;
                let cy = (y + h / 2.0).max(0.0) as usize;
                self.pointer_down_inner(cx, cy);
                if self.frame.pressed_button() != Some(button_id) {
                    self.pointer_cancel();
                    return false;
                }
                self.pointer_up_inner(cx, cy).0
            }
            SemanticsAction::Focus => {
                let key = match (&node.widget_key, node.button_id) {
                    (Some(key), _) => Some(key.clone()),
                    (None, Some(button_id)) => self
                        .focus
                        .destination_for_button(button_id)
                        .map(|d| d.key.clone()),
                    (None, None) => None,
                };
                let Some(key) = key else {
                    return false;
                };
                match self.execute_focus_command(FocusCommand::Request(key)) {
                    Ok(true) => {
                        self.rebuild_after_click();
                        true
                    }
                    _ => false,
                }
            }
            SemanticsAction::SetValue(value) => self
                .perform_value_action(&node, crate::widgets::SemanticsActionCall::SetValue(value)),
            SemanticsAction::Increment => {
                self.perform_value_action(&node, crate::widgets::SemanticsActionCall::Increment)
            }
            SemanticsAction::Decrement => {
                self.perform_value_action(&node, crate::widgets::SemanticsActionCall::Decrement)
            }
            SemanticsAction::ScrollTo => false,
        }
    }

    fn perform_value_action(
        &mut self,
        node: &crate::widgets::SemanticsNode,
        call: crate::widgets::SemanticsActionCall,
    ) -> bool {
        let Some(key) = &node.widget_key else {
            return false;
        };
        let max_depth = self.focus.max_overlay_depth();
        if max_depth > 0 {
            match self.focus.destinations().iter().find(|d| &d.key == key) {
                Some(destination) if destination.overlay_depth == max_depth => {}
                _ => return false,
            }
        }
        let Some(position) = self
            .value_bindings
            .iter()
            .position(|binding| &binding.key == key)
        else {
            return false;
        };
        if !self.value_bindings[position].invoke(&mut self.store, call) {
            return false;
        }
        self.rebuild_after_click();
        true
    }

    fn dispatch_back(&mut self) -> io::Result<EventOutcome> {
        if self.keyboard_visible && self.has_active_text_editor() {
            return self.dispatch_focus(FocusCommand::Clear);
        }
        for binding in self.back_bindings.iter_mut().rev() {
            if binding.invoke(&mut self.store) {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }
        if self.application.on_back() {
            let rebuilt = self.rebuild_after_click();
            if let Some(error) = self.last_build_error.take() {
                return Err(state_io(error));
            }
            return Ok(EventOutcome::new(true, rebuilt));
        }
        if self.focus.focused().is_some() {
            return self.dispatch_focus(FocusCommand::Clear);
        }
        Ok(EventOutcome::default())
    }

    fn dispatch_focus(&mut self, command: FocusCommand) -> io::Result<EventOutcome> {
        let changed = self
            .execute_focus_command(command)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
        if !changed {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Dirige un evento de edición al destino enfocado que
    /// acepta texto, solo con foco lógico, foco de ventana y
    /// runtime activo. Sin destino o sin binding: rechazado
    /// sin efecto (outcome por defecto).
    fn dispatch_edit(&mut self, event: crate::editing::EditEvent) -> io::Result<EventOutcome> {
        if !self.focus.window_focused() {
            return Ok(EventOutcome::default());
        }
        let Some(key) = self.focus.focused().cloned() else {
            return Ok(EventOutcome::default());
        };
        let Some(position) = self
            .text_bindings
            .iter()
            .position(|binding| binding.key() == &key)
        else {
            return Ok(EventOutcome::default());
        };
        if !self.text_bindings[position].invoke(&mut self.store, &event) {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    fn ime_target_valid(&self, session: u64, target_generation: u64) -> bool {
        session == self.ime_session && target_generation == self.ime_target_generation
    }

    fn sync_ime_target(&mut self) {
        let focused = self.focus.focused().cloned();
        let has_binding = focused
            .as_ref()
            .and_then(|k| self.text_bindings.iter().find(|b| b.key() == k))
            .is_some();
        let next = if has_binding { focused } else { None };
        if next != self.ime_last_editor {
            self.ime_last_editor = next;
            self.ime_target_generation = self.ime_target_generation.wrapping_add(1);
        }
    }

    /// Snapshot inmutable del editor activo para consultas IME
    /// (hilo del glue / JNI). (session, generation, text, sel_start_u16, sel_end_u16, composing_start_u16, composing_end_u16)
    pub fn ime_snapshot(&mut self) -> (u64, u64, String, usize, usize, Option<(usize, usize)>) {
        self.sync_ime_target();
        let key = self.ime_last_editor.clone();
        let mut text = String::new();
        let mut ss = 0usize;
        let mut se = 0usize;
        let mut comp = None;
        if let Some(key) = key {
            let snap = self
                .text_bindings
                .iter_mut()
                .find(|b| b.key() == &key)
                .and_then(|binding| {
                    let state = self.store.get_any(&key)?;
                    binding.snapshot(state)
                });
            if let Some(snap) = snap {
                text = snap.text;
                ss = snap.selection_utf16.0;
                se = snap.selection_utf16.1;
                comp = snap.composing_utf16;
            } else if let Some(state) = self.store.get_ref::<crate::widgets::TextFieldState>(&key) {
                let c = state.controller();
                text = c.text().to_string();
                let (a, f) = c.selection_utf16();
                let (s0, e0) = if a <= f { (a, f) } else { (f, a) };
                ss = s0;
                se = e0;
                comp = c.composing_range().and_then(|r| {
                    let s = crate::editing::utf8_offset_to_utf16(c.text(), r.start).ok()?;
                    let e = crate::editing::utf8_offset_to_utf16(c.text(), r.end).ok()?;
                    Some((s, e))
                });
            }
        }
        (
            self.ime_session,
            self.ime_target_generation,
            text,
            ss,
            se,
            comp,
        )
    }

    pub fn ime_session(&self) -> u64 {
        self.ime_session
    }
    pub fn ime_target_generation(&self) -> u64 {
        self.ime_target_generation
    }

    pub fn has_active_text_editor(&self) -> bool {
        if !self.focus.window_focused() {
            return false;
        }
        let Some(key) = self.focus.focused() else {
            return false;
        };
        if !self.text_bindings.iter().any(|b| b.key() == key) {
            return false;
        }
        if let Some(state) = self.store.get_ref::<crate::widgets::TextFieldState>(key) {
            return state.is_enabled() && !state.is_readonly();
        }
        true
    }

    fn dispatch_ime_event(
        &mut self,
        session: u64,
        target_generation: u64,
        event: crate::editing::EditEvent,
    ) -> io::Result<EventOutcome> {
        if !self.focus.window_focused() {
            return Ok(EventOutcome::default());
        }
        self.sync_ime_target();
        if !self.ime_target_valid(session, target_generation) {
            return Ok(EventOutcome::default());
        }
        let Some(key) = self.ime_last_editor.clone() else {
            return Ok(EventOutcome::default());
        };
        let Some(position) = self
            .text_bindings
            .iter()
            .position(|binding| binding.key() == &key)
        else {
            return Ok(EventOutcome::default());
        };
        if !self.text_bindings[position].invoke(&mut self.store, &event) {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Downgrades a pending `Rebuild` to `Paint` in place.
    /// This is the one deliberate exception to merge
    /// semantics: an immediate rebuild has just satisfied
    /// the pending rebuild, so only the render remains.
    /// (Merging `Paint` would keep `Rebuild` — merge takes
    /// the higher rank — which is how the 07E shared-slot
    /// refactor silently turned this into a no-op.)
    fn downgrade_rebuild_to_paint(&self, epoch: u64) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .downgrade_if_epoch(epoch);
    }

    /// Rebuild after an accepted click (app or widget): on
    /// a state error it keeps the previous root, records it
    /// in `last_build_error` and returns `false`.
    fn rebuild_after_click(&mut self) -> bool {
        let epoch = self.pending_epoch();
        match self.rebuild_root() {
            Ok(()) => {
                self.downgrade_rebuild_to_paint(epoch);
                true
            }
            Err(error) => {
                self.last_build_error = Some(error);
                false
            }
        }
    }

    /// Estado local de un componente, si existe con ese tipo.
    pub fn widget_state<S: 'static>(&self, key: &WidgetKey) -> Option<&S> {
        self.store.get_ref(key)
    }

    /// Número de estados locales retenidos actualmente.
    pub fn local_state_len(&self) -> usize {
        self.store.len()
    }

    /// Recupera (y limpia) el error del último rebuild tras
    /// click detectado vía `pointer_up` (API `bool`).
    pub fn take_build_error(&mut self) -> Option<StateError> {
        self.last_build_error.take()
    }

    /// Hay captura de puntero activa: el botón presionado tiene
    /// un binding de puntero (control deslizante). Los hosts la
    /// consultan para traducir movimientos a `PointerMove` en
    /// vez de a gestos de scroll/cancelación.
    pub fn pointer_capture_active(&self) -> bool {
        match self.frame.pressed_button() {
            Some(id) => self
                .pointer_bindings
                .iter()
                .any(|binding| binding.id() == id),
            None => false,
        }
    }

    fn invoke_pointer_with_rect(
        &mut self,
        index: usize,
        phase: PointerPhase,
        x: usize,
        y: usize,
        rect: (usize, usize, usize, usize),
    ) -> bool {
        let text_offset = self
            .frame
            .text_hit_offset(self.pointer_bindings[index].id(), x, y);
        let sample = PointerSample {
            phase,
            x,
            y,
            rect,
            text_offset,
        };
        self.pointer_bindings[index].invoke(&mut self.store, &sample)
    }

    fn invoke_pointer(&mut self, index: usize, phase: PointerPhase, x: usize, y: usize) -> bool {
        match self.frame.pressed_area() {
            Some((_, rect)) => self.invoke_pointer_with_rect(index, phase, x, y, rect),
            None => false,
        }
    }

    /// Registra la pulsación; devuelve si cambió el botón
    /// presionado o si un control con captura cambió de valor.
    pub fn pointer_down(&mut self, x: usize, y: usize) -> bool {
        self.pointer_down_inner(x, y).0
    }

    fn pointer_down_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        let changed = self.frame.pointer_down(x, y);
        // Hover snapshot follows the press silently
        // (Phase 07G): no Enter/Leave events fire for a
        // press, but ctx state and the cursor see the
        // pressed control as hovered.
        let pressed_target = self.frame.pressed_button();
        if pressed_target != self.hovered_button {
            self.hovered_button = pressed_target;
            self.hover_since = pressed_target.map(|_| self.now_hint);
            self.hover_tooltip_announced = None;
        }
        self.hover_pos = (x, y);
        let mut render_needed = changed;
        let mut rebuilt = false;
        if let Some(id) = self.frame.pressed_button() {
            // RT-10: coalesce into at most one rebuild per
            // PointerDown. The pointer binding and the
            // pointer→focus association both run first (the
            // association reads the registry of the last
            // applied build, which is where the pressed button
            // came from); a single rebuild afterwards observes
            // both changes.
            let mut needs_rebuild = false;
            if let Some(position) = self
                .pointer_bindings
                .iter()
                .position(|binding| binding.id() == id)
            {
                // Sesión de captura ligada a (botón, clave): si un
                // rebuild posterior cambia la clave bajo este
                // botón, el gesto se cancelará, no se transferirá.
                self.capture_session = Some((id, self.pointer_bindings[position].key().clone()));
                if self.invoke_pointer(position, PointerPhase::Down, x, y) {
                    needs_rebuild = true;
                }
            } else {
                self.capture_session = None;
            }
            // Asociación puntero→foco: pulsar un botón asociado a
            // un destino enfoca ese destino (sin consumir su
            // binding de click, que sigue su camino en el Up).
            // Se procesa también tras un binding de puntero: un
            // campo de texto enfoca y posiciona el cursor a la vez.
            if let Some(destination) = self.focus.destination_for_button(id).cloned()
                && !self.focus.is_focused(&destination.key)
                && let Ok(true) = self.request_focus(&destination.key)
            {
                needs_rebuild = true;
            }
            if needs_rebuild {
                rebuilt = self.rebuild_after_click();
                render_needed = true;
            }
        }
        (render_needed, rebuilt)
    }

    /// Movimiento con captura activa (control deslizante):
    /// devuelve si el valor cambió y hubo que reconstruir.
    pub fn pointer_move(&mut self, x: usize, y: usize) -> bool {
        self.pointer_move_inner(x, y).0
    }

    fn pointer_move_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        let Some(id) = self.frame.pressed_button() else {
            return (false, false);
        };
        let Some(position) = self
            .pointer_bindings
            .iter()
            .position(|binding| binding.id() == id)
        else {
            self.capture_session = None;
            return (false, false);
        };
        if let Some((session_id, session_key)) = &self.capture_session
            && *session_id == id
            && self.pointer_bindings[position].key() != session_key
        {
            // La fila cambió de identidad bajo el mismo botón
            // (reordenado/eliminado durante la captura): se
            // cancela la captura sin invocar al nuevo binding.
            self.frame.pointer_cancel();
            self.capture_session = None;
            return (true, false);
        }
        if self.invoke_pointer(position, PointerPhase::Move, x, y) {
            let rebuilt = self.rebuild_after_click();
            (true, rebuilt)
        } else {
            (false, false)
        }
    }

    /// Completa la pulsación en `(x, y)`. Si el botón coincide
    /// con una asociación de estado local, muta ese estado (sin
    /// pasar por `Application::on_click`); en caso contrario
    /// aplica `Application::on_click`. Si hubo cambio efectivo,
    /// reconstruye la raíz sin renderizarla. Devuelve si había
    /// una pulsación activa, es decir, si el host debe repintar.
    /// Un error de construcción se conserva para
    /// `take_build_error` (esta API devuelve solo `bool`).
    pub fn pointer_up(&mut self, x: usize, y: usize) -> bool {
        self.pointer_up_inner(x, y).0
    }

    /// Como `pointer_up`, informando además si la raíz se reconstruyó.
    /// Con captura de puntero activa, la liberación se entrega
    /// al control (fase `Up`, incluso fuera de su rect) y nunca
    /// se convierte en click ni en `on_click`.
    fn pointer_up_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        let was_pressed = self.frame.pressed_button().is_some();
        let pressed_before = self.frame.pressed_button();
        let rect_before = self.frame.pressed_area().map(|(_, rect)| rect);
        let clicked = self.frame.pointer_up(x, y);
        if let Some(pid) = pressed_before
            && let Some(position) = self
                .pointer_bindings
                .iter()
                .position(|binding| binding.id() == pid)
        {
            let session_matches = match &self.capture_session {
                Some((session_id, session_key)) => {
                    *session_id == pid && self.pointer_bindings[position].key() == session_key
                }
                None => true,
            };
            self.capture_session = None;
            if !session_matches {
                return (was_pressed, false);
            }
            let changed = match rect_before {
                Some(rect) => self.invoke_pointer_with_rect(position, PointerPhase::Up, x, y, rect),
                None => false,
            };
            let rebuilt = if changed {
                self.rebuild_after_click()
            } else {
                false
            };
            return (was_pressed, rebuilt);
        }
        let mut rebuilt = false;
        if let Some(id) = clicked {
            let position = self.bindings.iter().position(|binding| binding.id() == id);
            let widget_changed = match position {
                Some(index) => self.bindings[index].invoke(&mut self.store),
                None => {
                    self.application.on_click(id);
                    true
                }
            };
            if position.is_none()
                && let Some(command) = self.application.take_focus_command()
            {
                match self.execute_focus_command(command) {
                    Ok(changed) if changed => {
                        rebuilt = self.rebuild_after_click();
                        return (was_pressed, rebuilt);
                    }
                    Ok(_) => {}
                    Err(error) => self.last_focus_error = Some(error),
                }
            }
            if widget_changed {
                // La reconstrucción inmediata ya satisface una
                // Rebuild pendiente: queda solo el render (Paint)
                // para que flush no reconstruya dos veces.
                rebuilt = self.rebuild_after_click();
            }
        }
        (was_pressed, rebuilt)
    }

    /// Punto central de procesamiento de eventos tipados.
    ///
    /// Nunca renderiza: procesa el evento con los métodos
    /// existentes y devuelve si el host debe repintar y si la
    /// raíz se reconstruyó. Así hay como máximo un render por
    /// evento, siempre posterior y a cargo del host. Los
    /// errores de resize se propagan sin resultado. Un click
    /// aceptado reconstruye de inmediato (compatibilidad con
    /// `pointer_up`); si además había una invalidación
    /// `Rebuild` pendiente, queda degradada a `Paint` para que
    /// `flush` no reconstruya dos veces, sin prometer
    /// coalescencia retroactiva de reconstrucciones ya hechas.
    /// Dispatches an event, timing the handling itself
    /// (state update + any triggered rebuilds measured by
    /// `last_build_duration` separately).
    pub fn dispatch(&mut self, event: Event) -> io::Result<EventOutcome> {
        let started = Instant::now();
        if started > self.now_hint {
            self.now_hint = started;
        }
        let result = self.dispatch_inner(event);
        self.last_event_duration = started.elapsed();
        result
    }

    fn dispatch_inner(&mut self, event: Event) -> io::Result<EventOutcome> {
        self.ensure_not_terminated("procesar eventos")?;
        let suspended = self.lifecycle == LifecycleState::Suspended;
        if !suspended {
            self.drain_async();
        }
        let outcome = match event {
            Event::Suspended => {
                self.pause()?;
                EventOutcome::default()
            }
            Event::Resumed => {
                self.resume()?;
                // RT-18: completions queued while suspended are
                // drained right after resuming so the outcome
                // accounts for them (entry drain is skipped
                // while suspended).
                let delivered = self.drain_async();
                EventOutcome::new(
                    delivered > 0 || self.pending_now() != Invalidation::None,
                    false,
                )
            }
            Event::CloseRequested => {
                self.terminate()?;
                EventOutcome::default()
            }
            Event::Resize {
                width,
                height,
                density,
            } => self.resize_event(width, height, density)?,
            Event::RedrawRequested if suspended => {
                self.request_redraw();
                EventOutcome::default()
            }
            Event::RedrawRequested => EventOutcome::new(true, false),
            Event::PointerDown {
                button: PointerButton::Primary,
                x,
                y,
            } if !suspended => {
                let (render_needed, rebuilt) = self.pointer_down_inner(x, y);
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                EventOutcome::new(render_needed, rebuilt)
            }
            Event::PointerMove {
                button: PointerButton::Primary,
                x,
                y,
            } if !suspended => {
                let (render_needed, rebuilt) = self.pointer_move_inner(x, y);
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                EventOutcome::new(render_needed, rebuilt)
            }
            Event::PointerUp {
                button: PointerButton::Primary,
                x,
                y,
            } if !suspended => {
                let (render_needed, rebuilt) = self.pointer_up_inner(x, y);
                if let Some(error) = self.last_build_error.take() {
                    // La raíz anterior se conserva; el error se
                    // devuelve como Err de dispatch (y no queda
                    // también en take_build_error).
                    return Err(state_io(error));
                }
                EventOutcome::new(render_needed, rebuilt)
            }
            Event::FocusRequested { key } if !suspended => {
                self.dispatch_focus(FocusCommand::Request(key))?
            }
            Event::FocusNext if !suspended => self.dispatch_focus(FocusCommand::Next)?,
            Event::FocusPrevious if !suspended => self.dispatch_focus(FocusCommand::Previous)?,
            Event::FocusCleared if !suspended => self.dispatch_focus(FocusCommand::Clear)?,
            Event::BackRequested if !suspended => self.dispatch_back()?,
            Event::TextInput(text) if !suspended => {
                self.dispatch_edit(crate::editing::EditEvent::Text(text))?
            }
            Event::EditCommand(command) if !suspended => {
                self.dispatch_edit(crate::editing::EditEvent::Command(command))?
            }
            Event::ImeCommitText {
                text,
                new_cursor_position,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeCommit {
                    text,
                    new_cursor_position,
                },
            )?,
            Event::ImeSetComposing {
                text,
                new_cursor_position,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeSetComposing {
                    text,
                    new_cursor_position,
                },
            )?,
            Event::ImeSetComposingRegion {
                start_utf16,
                end_utf16,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeSetComposingRegion {
                    start_utf16,
                    end_utf16,
                },
            )?,
            Event::ImeFinishComposing {
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeFinishComposing,
            )?,
            Event::ImeCancelComposing {
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeCancelComposing,
            )?,
            Event::ImeSetSelection {
                start_utf16,
                end_utf16,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeSetSelection {
                    start_utf16,
                    end_utf16,
                },
            )?,
            Event::ImeDeleteSurrounding {
                before_utf16,
                after_utf16,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeDeleteSurrounding {
                    before_utf16,
                    after_utf16,
                },
            )?,
            Event::ImeDeleteSurroundingCodePoints {
                before,
                after,
                session,
                target_generation,
            } if !suspended => self.dispatch_ime_event(
                session,
                target_generation,
                crate::editing::EditEvent::ImeDeleteSurroundingCodePoints { before, after },
            )?,
            Event::ImeEditorAction { .. } if !suspended => EventOutcome::default(),
            Event::PointerCancel if !suspended => EventOutcome::new(self.pointer_cancel(), false),
            Event::Hover { x, y, device } if !suspended => self.dispatch_hover(x, y, device)?,
            Event::PointerLeave { device: _ } if !suspended => self.set_hover_target(None)?,
            Event::Key { chord } if !suspended => self.dispatch_key(chord)?,
            Event::Scroll { x, y, delta } if !suspended => {
                let scrolled_id = self.frame.scroll_vertical_id(x, y, delta);
                if let Some(id) = scrolled_id {
                    self.keyboard_scroll.cancel_motion(id);
                }
                let changed = scrolled_id.is_some();
                let mut rebuilt = false;
                if let Some(scroll_id) = scrolled_id
                    && self.root.contains_virtual_scroll(scroll_id)
                {
                    // Lista virtual: repoblar la ventana solo si
                    // el nuevo offset exige filas no construidas.
                    // Dentro de la ventana ya construida basta
                    // repintar (el compositor traduce el contenido).
                    let new_offset = self
                        .frame
                        .scroll_offsets_snapshot()
                        .get(&scroll_id)
                        .copied()
                        .unwrap_or(0);
                    let window_unchanged =
                        self.virtual_windows.get(&scroll_id).is_some_and(|window| {
                            visible_range(
                                new_offset,
                                window.row_height,
                                window.viewport_height,
                                window.overscan,
                                window.item_count,
                            ) == (window.first, window.end)
                        });
                    if !window_unchanged {
                        rebuilt = self.rebuild_after_click();
                        if let Some(error) = self.last_build_error.take() {
                            return Err(state_io(error));
                        }
                    }
                }
                EventOutcome::new(changed, rebuilt)
            }
            // Entrada en suspensión y RedrawRequested ya tratado:
            // sin efecto y sin render, sin perder invalidaciones.
            _ => EventOutcome::default(),
        };
        Ok(outcome)
    }

    fn resize_event(
        &mut self,
        width: usize,
        height: usize,
        density: f32,
    ) -> io::Result<EventOutcome> {
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.resize_with_density_f32(width, height, density)?;
        let after = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        let changed = before != after && self.is_active();
        if changed && !self.virtual_windows.is_empty() {
            // Las ventanas virtuales se calcularon para el
            // viewport anterior: reconstruir ya, no esperar a
            // la siguiente interacción.
            self.rebuild_root().map_err(state_io)?;
            return Ok(EventOutcome::new(true, true));
        }
        Ok(EventOutcome::new(changed, false))
    }

    /// Cancela la pulsación en curso. Devuelve si había una.
    pub fn pointer_cancel(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        self.capture_session = None;
        let had_hover = self.hovered_button.take().is_some();
        self.hover_since = None;
        self.hover_tooltip_announced = None;
        self.frame.pointer_cancel() || had_hover
    }

    pub fn pressed_button(&self) -> Option<ButtonId> {
        self.frame.pressed_button()
    }

    /// Desplaza el contenedor bajo el puntero. Un delta positivo baja.
    pub fn scroll_vertical(&mut self, x: usize, y: usize, delta: isize) -> bool {
        if !self.is_active() {
            return false;
        }
        let Some(id) = self.frame.scroll_vertical_id(x, y, delta) else {
            return false;
        };
        self.keyboard_scroll.cancel_motion(id);
        true
    }

    pub fn resize(&mut self, width: usize, height: usize) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize(width, height)?;
        self.after_resize(before);
        Ok(())
    }

    /// Densidad entera heredada (1× o 2×).
    pub fn resize_with_density(
        &mut self,
        width: usize,
        height: usize,
        density: usize,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize_with_density(width, height, density)?;
        self.after_resize(before);
        Ok(())
    }

    /// Densidad fraccionaria (`0 < density ≤ 8`, finita).
    pub fn resize_with_density_f32(
        &mut self,
        width: usize,
        height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize_with_density_f32(width, height, density)?;
        self.after_resize(before);
        Ok(())
    }

    /// Dimensiones físicas exactas + densidad fraccionaria
    /// (p. ej. 1080×2400 a 2.75× sin obligar lógicas enteras).
    pub fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame
            .resize_physical_with_density(physical_width, physical_height, density)?;
        self.after_resize(before);
        Ok(())
    }

    fn after_resize(&mut self, before: ((usize, usize), (usize, usize), f32)) {
        let after = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        if before != after && self.lifecycle == LifecycleState::Suspended {
            self.merge_pending(Invalidation::Paint);
        }
    }
}
