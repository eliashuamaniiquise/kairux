//! Estado local persistente propiedad del `Runtime`.
//!
//! Diseño (Fase 8.2):
//!
//! - [`StateStore`] es el registro persistente: un mapa
//!   `WidgetKey → Box<dyn Any>` que vive en el `Runtime` entre
//!   reconstrucciones. No conserva builders ni vistas: solo
//!   datos de estado (`'static`), para siempre acotados por la
//!   GC de fin de construcción (ver abajo).
//! - [`BuildContext`] es efímero: existe solo durante una
//!   construcción de la raíz. Mantiene (a) el conjunto de
//!   claves *presentes* en esta pasada, (b) las asociaciones
//!   botón→estado que los componentes registran, (c) el primer
//!   error detectado, (d) un almacén de reserva para degradar
//!   sin pánico ante claves duplicadas o tipos incompatibles y
//!   (e) un *staging* de inserciones: el estado de claves
//!   nuevas nace ahí y solo se fusiona al almacén si la
//!   construcción se aplica. Al terminar con éxito, el
//!   `Runtime` sustituye las asociaciones y libera el estado
//!   de las claves no visitadas. Si la construcción registra
//!   un error, el staging se descarta (ni retiene ni libera
//!   lo ya persistente) y la raíz anterior se conserva.
//! - La verificación de tipos es por `TypeId` + downcast real:
//!   una clave reutilizada con otro tipo de estado es un error
//!   tipado (`StateError::TypeMismatch`), nunca corrupción.
//!   Sin `unsafe`: todo acceso es `Any::downcast_mut/downcast_ref`.
//! - El estado sobrevive a suspensión/reanudación del
//!   `Runtime` (solo vive en su almacén) y se libera al
//!   destruir el `Runtime` (`Drop` del mapa). No se promete
//!   persistencia tras finalizar el proceso.
//! - Limitación explícita (sin transacciones sobre `Any`):
//!   las mutaciones que un handler de click aplica a estados
//!   *preexistentes* antes de una reconstrucción fallida se
//!   conservan (no hay rollback sin `Clone` de los estados).
//!   Lo que sí es transaccional es la *retención*: una
//!   construcción fallida nunca retiene claves nuevas ni
//!   libera claves persistentes.

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::fmt;

use std::sync::Arc;

use crate::ButtonId;
use crate::material::MaterialTheme;
use crate::runtime::{CursorKind, Invalidation, KeyChord, ServiceRegistry, TaskHub};

use super::animation::{AnimationController, AnimationSpec};
use super::key::WidgetKey;
use super::reactive::{Computed, Signal, SignalSource};

mod component;

/// Error de construcción de estado local. El primer error de
/// una construcción aborta su aplicación (raíz y asociaciones
/// anteriores se conservan; ningún estado se libera).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// La misma clave se reclamó dos veces en una construcción.
    DuplicateKey(WidgetKey),
    /// La clave ya tenía estado de otro tipo.
    TypeMismatch {
        key: WidgetKey,
        expected: TypeId,
        actual: TypeId,
    },
    /// Dos componentes registraron el mismo botón.
    DuplicateBinding(ButtonId),
    /// The callback budget or incarnation space was exhausted.
    EventCapacity,
    /// Se registró un botón para una clave sin estado reclamado
    /// en esta construcción (o con tipo incompatible).
    BindingWithoutState { id: ButtonId, key: WidgetKey },
    /// Dos registros de foco con la misma clave en una construcción.
    DuplicateFocusDestination(WidgetKey),
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventCapacity => f.write_str("callback identity capacity exhausted"),
            Self::DuplicateKey(key) => {
                write!(
                    f,
                    "clave de widget duplicada: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::TypeMismatch {
                key,
                expected,
                actual,
            } => write!(
                f,
                "tipo de estado incompatible para {}:{} (esperado {:?}, existente {:?})",
                key.scope(),
                key.name(),
                expected,
                actual
            ),
            Self::DuplicateBinding(id) => {
                write!(f, "botón {} registrado por dos componentes", id.0)
            }
            Self::DuplicateFocusDestination(key) => {
                write!(
                    f,
                    "destino de foco duplicado: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::BindingWithoutState { id, key } => write!(
                f,
                "botón {} registrado para {}:{} sin estado reclamado en esta construcción",
                id.0,
                key.scope(),
                key.name()
            ),
        }
    }
}

impl std::error::Error for StateError {}

/// Registro heterogéneo y persistente de estados locales,
/// propiedad del `Runtime`. Seguro: acceso solo vía `Any`.
/// Registro propiedad del `Runtime`. Es público para poder
/// crear contextos efímeros (tests/preview); sus operaciones
/// de acceso son del crate: el uso normal es vía `Runtime`.
#[derive(Default)]
pub struct StateStore {
    entries: HashMap<WidgetKey, Box<dyn Any>>,
    events: component::EventAllocator,
}

impl StateStore {
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn contains(&self, key: &WidgetKey) -> bool {
        self.entries.contains_key(key)
    }

    fn type_of(&self, key: &WidgetKey) -> Option<TypeId> {
        self.entries.get(key).map(|state| (**state).type_id())
    }

    pub(crate) fn get_any(&self, key: &WidgetKey) -> Option<&(dyn Any + 'static)> {
        self.entries.get(key).map(|b| &**b)
    }

    pub(crate) fn get_ref<S: 'static>(&self, key: &WidgetKey) -> Option<&S> {
        self.entries
            .get(key)
            .and_then(|state| state.downcast_ref::<S>())
    }

    /// Libera todo estado cuya clave no esté en `presentes`.
    pub(crate) fn retain_present(&mut self, present: &HashSet<WidgetKey>) {
        self.entries.retain(|key, _| present.contains(key));
    }

    pub(crate) fn rollback_insertions(&mut self, keys: Vec<WidgetKey>) {
        for key in keys {
            self.entries.remove(&key);
        }
    }

    /// Aplica un handler de botón: localiza el estado por clave
    /// y lo pasa por el adaptador tipado del componente.
    /// Ausencia o tipo incompatible ⇒ `false` (sin mutación).
    fn apply(&mut self, key: &WidgetKey, handler: &mut StateHandler) -> bool {
        match self.entries.get_mut(key) {
            Some(state) => handler(&mut **state),
            None => false,
        }
    }
}

/// Resultado de aplicar una construcción: bindings de click,
/// bindings de puntero y ventanas virtuales construidas.
/// Resultado de aplicar una construcción (bindings y registros).
pub(crate) struct BuildOutcome {
    pub(crate) events: component::EventAllocator,
    pub(crate) retained: HashSet<WidgetKey>,
    pub(crate) inserted: Vec<WidgetKey>,
    pub(crate) bindings: Vec<ButtonBinding>,
    pub(crate) pointer_bindings: Vec<PointerBinding>,
    pub(crate) windows: std::collections::HashMap<crate::ScrollId, super::VirtualWindow>,
    pub(crate) destinations: Vec<crate::runtime::FocusDestination>,
    pub(crate) text_bindings: Vec<TextBinding>,
    pub(crate) back_bindings: Vec<BackBinding>,
    /// Signal/computed identities observed by this build
    /// (RT-22 stage 1 dirty-key capture source).
    pub(crate) observed: Vec<usize>,
    /// Subscription guards from this build's observations
    /// (Phase 07E); replaced atomically on each applied
    /// build, releasing the previous build's subscriptions.
    pub(crate) signal_subscriptions: Vec<Box<dyn Any + Send>>,
    /// Animation controllers claimed in this build (Phase
    /// 07F); the Runtime registry retains exactly these.
    pub(crate) animation_handles: Vec<(WidgetKey, AnimationController)>,
    /// Keyboard bindings claimed in this build (Phase
    /// 07G): shortcuts and focused-control key handlers.
    pub(crate) key_bindings: Vec<KeyBinding>,
    /// System cursors by button id claimed in this build
    /// (Phase 07G); last registration per id wins.
    pub(crate) cursors: Vec<(crate::ButtonId, CursorKind)>,
    /// Semantics value-action handlers by widget key
    /// (Phase 07G), used by Runtime::perform_semantics_action.
    pub(crate) value_bindings: Vec<ValueBinding>,
    /// Tooltip anchors claimed in this build (Phase 07G):
    /// only these hover targets arm the delay reveal.
    pub(crate) tooltip_anchors: Vec<crate::ButtonId>,
    /// LayoutBuilder keys claimed in this build (Phase
    /// 07H.2): the Runtime measures the applied tree and
    /// rebuilds once with their local constraints.
    pub(crate) layout_builders: Vec<WidgetKey>,
    /// Layout debug configuration claimed in this build
    /// (Phase 07H.2), if any.
    pub(crate) layout_debug: Option<crate::LayoutDebugConfig>,
}

/// Asociación editor→estado para eventos de edición dirigidos
/// por foco (`TextInput`/`EditCommand` del Runtime).
pub(crate) type TextHandler =
    Box<dyn FnMut(&mut dyn Any, &crate::editing::EditEvent) -> bool + Send>;

/// Snapshot of an editor's text/selection/composing range
/// (UTF-16 offsets) for IME queries from the platform glue.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSnapshot {
    pub text: String,
    pub selection_utf16: (usize, usize),
    pub composing_utf16: Option<(usize, usize)>,
}

pub(crate) type TextSnapshotHandler = Box<dyn FnMut(&dyn Any) -> Option<TextSnapshot> + Send>;

pub(crate) struct TextBinding {
    pub(crate) key: WidgetKey,
    handler: Option<TextHandler>,
    snapshot: Option<TextSnapshotHandler>,
}

impl TextBinding {
    pub(crate) fn key(&self) -> &WidgetKey {
        &self.key
    }

    pub(crate) fn snapshot(&mut self, state: &(dyn Any + 'static)) -> Option<TextSnapshot> {
        let mut handler = self.snapshot.take()?;
        let result = handler(state);
        self.snapshot = Some(handler);
        result
    }

    pub(crate) fn invoke(
        &mut self,
        store: &mut StateStore,
        event: &crate::editing::EditEvent,
    ) -> bool {
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let changed = match store.entries.get_mut(&self.key) {
            Some(state) => handler(&mut **state, event),
            None => false,
        };
        self.handler = Some(handler);
        changed
    }
}

/// Handler tipado de un botón, ya adaptado a `dyn Any` por
/// `BuildContext::bind_button`.
pub(crate) type StateHandler = Box<dyn FnMut(&mut dyn Any) -> bool + Send>;

/// Fase de un gesto de puntero sobre un control con captura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    /// Pulsación inicial sobre el control (tap-to-position).
    Down,
    /// Movimiento con la captura activa (puede salir del rect).
    Move,
    /// Liberación tras la captura (fuera también vale).
    Up,
    /// Pointer entered the control's hit area (Phase 07G,
    /// hover-capable devices only).
    Enter,
    /// Pointer left the control's hit area (or the window).
    Leave,
}

/// Muestra de puntero para handlers de controles deslizantes:
/// posición lógica y rectángulo lógico asignado al control
/// (su área de click vigente en el `Frame`).
#[derive(Debug, Clone, Copy)]
pub struct PointerSample {
    pub phase: PointerPhase,
    pub x: usize,
    pub y: usize,
    /// `(x, y, width, height)` lógicos del área capturada.
    pub rect: (usize, usize, usize, usize),
    /// Offset UTF-8 bajo el puntero si el área es un campo de
    /// texto registrado por el último render (hit-testing
    /// tipográfico); `None` en el resto de controles.
    pub text_offset: Option<usize>,
}

/// Handler de puntero ya adaptado a `dyn Any`.
pub(crate) type PointerHandler = Box<dyn FnMut(&mut dyn Any, &PointerSample) -> bool + Send>;

/// Asociación botón→estado registrada durante la construcción.
/// Vive en el `Runtime`, nunca dentro de un `View`.
pub(crate) struct ButtonBinding {
    pub(crate) id: ButtonId,
    handler: ClickHandler,
}

enum ClickHandler {
    State(WidgetKey, StateHandler),
    Callback(Box<dyn FnMut() + Send>),
}

impl ButtonBinding {
    pub(crate) fn id(&self) -> ButtonId {
        self.id
    }

    pub(crate) fn invoke(&mut self, store: &mut StateStore) -> bool {
        match &mut self.handler {
            ClickHandler::State(key, handler) => store.apply(key, handler),
            ClickHandler::Callback(callback) => {
                callback();
                true
            }
        }
    }
}

/// Back/Escape handler registered for a state key
/// (`BuildContext::bind_back`, Phase 07D). The Runtime
/// invokes these in reverse registration order until one
/// consumes the event (returns `true`), before falling
/// back to `Application::on_back`.
pub(crate) struct BackBinding {
    pub(crate) key: WidgetKey,
    handler: Option<StateHandler>,
}

impl BackBinding {
    pub(crate) fn invoke(&mut self, store: &mut StateStore) -> bool {
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let changed = store.apply(&self.key, &mut handler);
        self.handler = Some(handler);
        changed
    }
}

/// Instantánea real del Runtime en el momento de construir
/// (las rellena `Runtime::rebuild_root`/`new`; con un contexto
/// efímero manual son ceros). Permite diagnósticos veraces en
/// pantalla sin que la aplicación conozca el Frame: solo
/// lectura, solo durante la construcción.
#[derive(Debug, Clone, Default)]
pub struct DiagnosticsInfo {
    pub logical_width: usize,
    pub logical_height: usize,
    pub physical_width: usize,
    pub physical_height: usize,
    /// Densidad efectiva del frame (f32, finita y > 0 si hay frame).
    pub density: f32,
    /// Window insets in logical px (Phase 07C): system-bar
    /// areas outside the frame's drawable area, as reported
    /// by the host via `Runtime::set_window_insets`.
    pub inset_top: f32,
    pub inset_left: f32,
    pub inset_bottom: f32,
    pub inset_right: f32,
    /// A virtual keyboard is open (Phase 07C).
    pub keyboard_visible: bool,
    /// Logical height occluded by an overlay keyboard
    /// inside the drawable area (0 on resized hosts).
    pub keyboard_height: f32,
    /// Bytes RGB24 del framebuffer físico (`physical_w * physical_h * 3`).
    pub framebuffer_bytes: usize,
    pub glyph_entries: usize,
    pub glyph_used_bytes: usize,
    pub glyph_hits: u64,
    pub glyph_misses: u64,
    /// `Debug` de la invalidación pendiente y del ciclo de vida.
    pub pending_invalidation: String,
    pub lifecycle: String,
    /// Destino enfocado al construir (`scope:name`), si lo hay.
    pub focused_widget: Option<String>,
    /// Última transición de foco aplicada (`scope:name`).
    pub last_focus_from: Option<String>,
    pub last_focus_to: Option<String>,
    /// Foco de ventana del sistema operativo informado por el host.
    pub window_focused: bool,
    /// Reduced motion is in effect (Phase 07G): from the
    /// theme tokens or the host-reported preference.
    pub reduced_motion: bool,
    /// Layout debug inspector configuration in effect
    /// (Phase 07H.2): host/Runtime-installed, or claimed
    /// by the previous build. Displayed, never applied
    /// from here (use `set_layout_debug_config`).
    pub layout_debug: crate::LayoutDebugConfig,
    /// Overflow reports collected by the last render
    /// (Phase 07H.2; debug inspector only, else 0).
    pub overflow_reports: usize,
    /// Commands in the last rendered frame's DisplayList.
    pub draw_commands: usize,
    /// Bytes retained by the last frame's command Vec.
    pub display_list_bytes: usize,
    /// Layout milliseconds of the last frame.
    pub layout_ms: f64,
    /// Composition milliseconds (DisplayList emission).
    pub composition_ms: f64,
    /// Rasterization milliseconds in the active backend.
    pub raster_ms: f64,
    /// Deepest simultaneous layer nesting in the last frame.
    pub layers_active_max: usize,
    /// Layers completed in the last frame.
    pub layers_completed: usize,
    /// Intermediate surfaces allocated (backend lifetime).
    pub surfaces_allocated: u64,
    /// Intermediate surfaces reused from the pool (lifetime).
    pub surfaces_reused: u64,
    /// Bytes in live layer surfaces plus the retained pool.
    pub intermediate_bytes: usize,
    /// Peak intermediate bytes during the last frame.
    pub peak_intermediate_bytes: usize,
    /// Layer compositing milliseconds of the last frame.
    pub layer_composite_ms: f64,
    /// Filter (blur/shadow/backdrop) milliseconds.
    pub filter_ms: f64,
    /// Pixels touched by layer compositing/filtering.
    pub pixels_processed: u64,
    /// Vulkan backend active? (false on CPU).
    pub gpu_available: bool,
    /// GPU device name from Vulkan properties (empty on CPU).
    pub gpu_device_name: String,
    /// GPU device class ("Integrated GPU", "Software (CPU)"…).
    pub gpu_device_type: String,
    /// Device Vulkan API version, decoded ("1.4.363").
    pub gpu_api_version: String,
    /// GPU draw calls submitted in the last frame.
    pub gpu_draw_calls: usize,
    /// GPU resource bytes held by the backend.
    pub gpu_memory_bytes: usize,
    /// Summary of operations skipped as unsupported.
    pub gpu_unsupported_ops: String,
    /// CPU milliseconds inside vkQueueSubmit (last submit).
    pub gpu_submit_ms: f64,
    /// GPU execution milliseconds (timestamp queries; 0 = n/a).
    pub gpu_time_ms: f64,
    /// Explicit GPU readbacks performed (lifetime).
    pub gpu_readbacks: u64,
    /// Presentation mode ("native" swapchain / "cpu-mirror").
    pub gpu_present_mode: String,
    /// Swapchain images alive (0 in mirror mode).
    pub gpu_swapchain_images: usize,
    /// Frames in flight (2 native, 1 mirror).
    pub gpu_frames_in_flight: usize,
    /// Rect batches submitted in the last frame.
    pub gpu_batches: usize,
    /// Textures held in the GPU cache.
    pub gpu_textures: usize,
    /// Texture cache hits (lifetime).
    pub gpu_texture_hits: u64,
    /// Texture cache misses/uploads (lifetime).
    pub gpu_texture_misses: u64,
    /// Glyph atlas pages alive.
    pub gpu_atlas_pages: usize,
    /// Glyphs in the atlas.
    pub gpu_atlas_glyphs: usize,
    /// Atlas cache hits (lifetime).
    pub gpu_atlas_hits: u64,
    /// Atlas cache misses (lifetime).
    pub gpu_atlas_misses: u64,
    /// Atlas upload batches (lifetime).
    pub gpu_atlas_uploads: u64,
    /// Atlas upload bytes (lifetime).
    pub gpu_atlas_upload_bytes: u64,
    /// Glyphs evicted by atlas flushes (lifetime).
    pub gpu_atlas_evictions: u64,
    /// Text draw calls in the last frame.
    pub gpu_text_draw_calls: usize,
    /// Coverage masks currently in the path-mask cache.
    pub gpu_path_masks: usize,
    /// Path-mask cache hits (lifetime).
    pub gpu_mask_hits: u64,
    /// Path-mask cache misses (lifetime).
    pub gpu_mask_misses: u64,
    /// Vector triangles drawn in the last frame.
    pub gpu_vector_triangles: usize,
    /// CPU mask rasterization time in the last frame.
    pub gpu_tessellation_duration: std::time::Duration,
    /// Text/blend segment snapshot copies (lifetime / last frame).
    pub gpu_text_segment_copies: u64,
    pub gpu_text_segment_copies_frame: u64,
    /// Bytes copied by segment snapshots (lifetime).
    pub gpu_text_segment_bytes: u64,
    /// Layers composited / deepest nesting (last frame).
    pub gpu_layers_completed: usize,
    pub gpu_layer_depth_max: usize,
    /// Effect passes recorded (last frame).
    pub gpu_effect_passes: usize,
    /// GPU timestamps: blur / shadow / mask / backdrop / composite.
    pub gpu_blur_duration: std::time::Duration,
    pub gpu_shadow_duration: std::time::Duration,
    pub gpu_mask_duration: std::time::Duration,
    pub gpu_backdrop_duration: std::time::Duration,
    pub gpu_composite_duration: std::time::Duration,
    /// Pixels touched by layer/effect processing (last frame).
    pub gpu_pixels_processed: u64,
    /// Render targets active / allocated / reused (pooled).
    pub gpu_targets_active: usize,
    pub gpu_targets_allocated: u64,
    pub gpu_targets_reused: u64,
    /// Pooled target bytes: in use / retained / pending / peak.
    pub gpu_target_bytes_in_use: usize,
    pub gpu_target_bytes_retained: usize,
    pub gpu_target_bytes_pending: usize,
    pub gpu_target_bytes_peak: usize,
    /// Live descriptor sets across caches.
    pub gpu_descriptor_sets_live: usize,
    /// Backend requested via AppConfig ("auto"/"cpu"/"gpu").
    pub backend_requested: String,
    /// Swapchain recreations (lifetime; 0 in mirror mode).
    pub gpu_swapchain_recreations: u64,
    /// Swapchain format name (empty in mirror mode).
    pub gpu_surface_format: String,
    /// Surface pre-transform name (empty in mirror mode).
    pub gpu_surface_transform: String,
    /// Active backend name (e.g. `"cpu"`).
    pub backend: String,
    /// Last rendered frame id (0 before any frame).
    pub frame_id: u64,
    /// Whole Frame::render_revealing wall time, last frame.
    pub frame_total_ms: f64,
    /// Last Application build duration (rebuild_root).
    pub build_ms: f64,
    /// Last dispatched-event handling duration.
    pub event_ms: f64,
    /// GPU execution (timestamps); `None` = unavailable.
    pub gpu_execution_ms: Option<f64>,
    /// Swapchain acquire CPU time; `None` in mirror mode.
    pub gpu_acquire_ms: Option<f64>,
    /// Present CPU time (native mode; 0 in mirror mode).
    pub gpu_present_ms: f64,
    /// Frames skipped at acquire (lifetime).
    pub gpu_frames_skipped: u64,
    /// Bounded history aggregates over retained totals.
    pub history_count: usize,
    pub history_median_ms: f64,
    pub history_p95_ms: f64,
    pub history_p99_ms: f64,
    pub history_min_ms: f64,
    pub history_max_ms: f64,
    pub history_jitter_ms: f64,
    pub history_slow_frames: u64,
    /// Retained frame totals (oldest -> newest, ms) for
    /// sparkline rendering in diagnostics screens.
    pub history_totals_ms: Vec<f64>,
    /// Runtime frame counters (lifetime).
    pub frames_requested: u64,
    pub frames_executed: u64,
    pub frames_presented: u64,
    /// Memory breakdown (real allocated bytes by category).
    pub gpu_mem_framebuffer_bytes: usize,
    pub gpu_mem_vertex_bytes: usize,
    pub gpu_mem_atlas_bytes: usize,
    pub gpu_mem_texture_bytes: usize,
    pub gpu_mem_mask_bytes: usize,
    pub gpu_mem_pool_bytes: usize,
    pub gpu_memory_peak_bytes: usize,
    pub gpu_targets_destroyed: u64,
    pub gpu_pool_reuse_misses: u64,
    pub gpu_budget_aggregate_bytes: usize,
    pub gpu_budget_exceeded: bool,
    /// Reconciliation counters of the last rebuild (06B).
    pub recon_visited: u64,
    pub recon_unchanged: u64,
    pub recon_updated: u64,
    pub recon_inserted: u64,
    pub recon_removed: u64,
    pub recon_replaced: u64,
    pub recon_reordered: u64,
    pub recon_duplicates: u64,
    /// Layout-cache hits/misses in the last frame.
    pub layout_cache_hits: u64,
    pub layout_cache_misses: u64,
    /// Damage tracking of the last frame (06B): regions,
    /// viewport percent, full escalation, partial raster.
    pub damage_regions: usize,
    pub damage_area_percent: f64,
    pub damage_full: bool,
    pub partial_raster: bool,
    /// Last frame reused previous pixels wholesale (06C).
    pub reused_frame: bool,
    pub commands_reused: usize,
    pub commands_executed: usize,
    pub retained_commands: usize,
    pub retained_bytes: usize,
    /// Retained-layer cache counters (lifetime) + entries.
    pub layer_cache_hits: u64,
    pub layer_cache_misses: u64,
    pub retained_layers: usize,
    /// Backend selection reason (06F adaptive policy).
    pub backend_reason: String,
    /// Vector coverage routing (06D): effective mode,
    /// compute capability and cumulative job counters.
    pub vector_mode: String,
    pub vector_compute_supported: bool,
    pub vector_jobs_gpu: u64,
    pub vector_jobs_hybrid: u64,
    pub vector_fallbacks: u64,
    pub vector_dispatches: u64,
    pub vector_edges: u64,
    pub vector_geometry_bytes: u64,
    pub vector_geometry_duration: std::time::Duration,
    pub vector_coverage_duration: std::time::Duration,
    /// Estados locales retenidos *antes* de esta construcción
    /// (el snapshot se toma antes de construir; tras aplicar,
    /// el almacén retiene exactamente las claves reclamadas).
    pub retained_states: usize,
}

/// Asociación puntero→estado (controles con captura, p. ej.
/// `Slider`): a diferencia de `ButtonBinding`, recibe la
/// muestra completa (fase, posición y rectángulo del control).
pub(crate) struct PointerBinding {
    pub(crate) id: ButtonId,
    pub(crate) key: WidgetKey,
    handler: Option<PointerHandler>,
}

impl PointerBinding {
    pub(crate) fn id(&self) -> ButtonId {
        self.id
    }

    pub(crate) fn key(&self) -> &WidgetKey {
        &self.key
    }

    pub(crate) fn invoke(&mut self, store: &mut StateStore, sample: &PointerSample) -> bool {
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let changed = match store.entries.get_mut(&self.key) {
            Some(state) => handler(&mut **state, sample),
            None => false,
        };
        self.handler = Some(handler);
        changed
    }
}

/// A keyboard binding registered during a build (Phase
/// 07G): either an app shortcut (`bind_key`, fires on chord
/// match within its overlay scope) or a focused-control key
/// handler (`bind_focused_key`, fires only while its key
/// owns logical focus, e.g. slider arrows).
pub(crate) struct KeyBinding {
    pub(crate) chord: KeyChord,
    pub(crate) key: WidgetKey,
    pub(crate) overlay_depth: usize,
    pub(crate) requires_focus: bool,
    handler: Option<StateHandler>,
}

impl KeyBinding {
    pub(crate) fn invoke(&mut self, store: &mut StateStore) -> bool {
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let changed = store.apply(&self.key, &mut handler);
        self.handler = Some(handler);
        changed
    }
}

/// Handler for semantics value actions (Phase 07G),
/// adapted to `dyn Any`; receives the requested action so
/// widgets can implement Increment/Decrement/SetValue with
/// their own step/normalization rules.
pub(crate) type ValueActionHandler =
    Box<dyn FnMut(&mut dyn Any, super::semantics::SemanticsActionCall) -> bool + Send>;

/// Value-action registration for a widget key (Phase 07G).
pub(crate) struct ValueBinding {
    pub(crate) key: WidgetKey,
    handler: Option<ValueActionHandler>,
}

impl ValueBinding {
    pub(crate) fn invoke(
        &mut self,
        store: &mut StateStore,
        call: super::semantics::SemanticsActionCall,
    ) -> bool {
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let changed = match store.entries.get_mut(&self.key) {
            Some(state) => handler(&mut **state, call),
            None => false,
        };
        self.handler = Some(handler);
        changed
    }
}

/// Componente con estado local persistente. Lo implementan
/// componentes concretos (p. ej. `CounterWidget`); el usuario
/// puede implementar el suyo. `build` recibe el contexto de
/// construcción y reclama/modifica estado solo a través de él.
pub trait StatefulWidget: Sized {
    type State: 'static;

    /// Identidad estable de esta instancia de componente.
    fn key(&self) -> &WidgetKey;

    /// Estado inicial, creado una sola vez por clave.
    fn initial_state(&self) -> Self::State;

    /// Construye la vista reclamando el estado en `ctx`.
    fn build(self, ctx: &mut BuildContext) -> crate::View;
}

/// Contexto efímero de una construcción de raíz. Lo crea el
/// `Runtime`; la aplicación lo recibe en
/// `Application::build_with_context`. Los widgets sin estado
/// no necesitan conocerlo.
pub struct BuildContext<'store> {
    store: &'store mut StateStore,
    component: Option<WidgetKey>,
    components: HashSet<WidgetKey>,
    callbacks: HashMap<WidgetKey, ButtonId>,
    issued: u64,
    diagnostics: DiagnosticsInfo,
    /// Root theme of this build (installed by the Runtime
    /// from `AppConfig`, or by `set_theme` in manual
    /// previews). Default for ephemeral contexts: light.
    root_theme: MaterialTheme,
    /// Subtree theme overrides (`with_theme`); the top of the
    /// stack is the theme `theme()` resolves to.
    theme_stack: Vec<MaterialTheme>,
    /// Offsets de scroll vigentes al construir (snapshot que
    /// fija el `Runtime` desde el `Frame`); las listas virtuales
    /// derivan su ventana de filas de aquí.
    scroll_offsets: std::collections::HashMap<crate::ScrollId, usize>,
    /// Inserciones de esta construcción, aún sin fusionar: si
    /// la construcción falla se descartan (con su `Drop`) sin
    /// retener claves nuevas en el almacén persistente.
    staged: HashMap<WidgetKey, Box<dyn Any>>,
    present: HashSet<WidgetKey>,
    /// Claves a retener para la GC sin reclamarlas en esta
    /// pasada (listas virtuales: filas ya visitadas). Separado
    /// de `present` para no falsear la detección de duplicados;
    /// `finish` retiene `present ∪ retained`.
    retained: HashSet<WidgetKey>,
    virtual_windows: std::collections::HashMap<crate::ScrollId, super::VirtualWindow>,
    focus_destinations: Vec<crate::runtime::FocusDestination>,
    text_bindings: Vec<TextBinding>,
    focused_snapshot: Option<WidgetKey>,
    bindings: Vec<ButtonBinding>,
    pointer_bindings: Vec<PointerBinding>,
    back_bindings: Vec<BackBinding>,
    /// Current overlay focus scope depth (Phase 07D):
    /// destinations registered at depth > 0 trap focus
    /// cycling until the overlay closes.
    overlay_depth: usize,
    /// Shared Runtime invalidation slot (Phase 07E) used as
    /// the notifier for claimed/observed signals. Installed
    /// by the Runtime per build; `None` in manual previews.
    pending_arc: Option<Arc<std::sync::Mutex<crate::runtime::PendingSlot>>>,
    /// Task hub for this build (Phase 07E).
    task_hub: Arc<TaskHub>,
    /// App-scoped services snapshot (Phase 07E).
    services: Option<ServiceRegistry>,
    /// Subtree service overrides, innermost last.
    scoped_services: Vec<(TypeId, Arc<dyn Any + Send + Sync>)>,
    /// Subscription guards taken by `observe` in this build.
    signal_subscriptions: Vec<Box<dyn Any + Send>>,
    /// Animation controllers claimed in this build.
    animation_handles: Vec<(WidgetKey, AnimationController)>,
    /// Signal identities already observed in this build.
    observed: Vec<usize>,
    /// Live dirty-identity set shared with the Runtime
    /// (RT-22 stage 1): signal sets insert their identity.
    dirty_arc: Option<Arc<std::sync::Mutex<std::collections::HashSet<usize>>>>,
    /// Dirty identities snapshot taken at this build's start.
    dirty_snapshot: Arc<std::collections::HashSet<usize>>,
    /// Keyboard bindings registered in this build (07G).
    key_bindings: Vec<KeyBinding>,
    /// System cursors registered in this build (07G).
    cursors: Vec<(crate::ButtonId, CursorKind)>,
    /// Semantics value-action handlers (07G).
    value_bindings: Vec<ValueBinding>,
    /// Tooltip anchors claimed in this build (07G).
    tooltip_anchors: Vec<crate::ButtonId>,
    /// Local constraints per LayoutBuilder key from the
    /// previous measure pass (Phase 07H.2); empty on the
    /// first build and in manual previews.
    builder_constraints: Arc<HashMap<WidgetKey, crate::BoxConstraints>>,
    /// LayoutBuilder keys claimed in this build (07H.2).
    layout_builders: Vec<WidgetKey>,
    /// Layout debug configuration claimed in this build.
    layout_debug: Option<crate::LayoutDebugConfig>,
    /// Pointer snapshot installed by the Runtime (07G):
    /// hovered/pressed button and focused destination's
    /// button, plus how long the current hover has lasted.
    pointer_hovered: Option<crate::ButtonId>,
    pointer_pressed: Option<crate::ButtonId>,
    pointer_focused_button: Option<crate::ButtonId>,
    hover_age: std::time::Duration,
    fallback: HashMap<TypeId, Box<dyn Any>>,
    error: Option<StateError>,
}

impl<'store> BuildContext<'store> {
    /// Crea un contexto sobre un almacén. En uso normal lo crea
    /// el `Runtime`; público para contextos efímeros de preview.
    pub fn new(store: &'store mut StateStore) -> Self {
        Self {
            issued: store.events.issued,
            store,
            component: None,
            components: HashSet::new(),
            callbacks: HashMap::new(),
            root_theme: MaterialTheme::light(),
            theme_stack: Vec::new(),
            scroll_offsets: std::collections::HashMap::new(),
            diagnostics: DiagnosticsInfo::default(),
            staged: HashMap::new(),
            present: HashSet::new(),
            retained: HashSet::new(),
            virtual_windows: std::collections::HashMap::new(),
            focus_destinations: Vec::new(),
            text_bindings: Vec::new(),
            focused_snapshot: None,
            bindings: Vec::new(),
            pointer_bindings: Vec::new(),
            back_bindings: Vec::new(),
            overlay_depth: 0,
            pending_arc: None,
            task_hub: Arc::new(TaskHub::new()),
            services: None,
            scoped_services: Vec::new(),
            signal_subscriptions: Vec::new(),
            animation_handles: Vec::new(),
            observed: Vec::new(),
            dirty_arc: None,
            dirty_snapshot: Arc::new(std::collections::HashSet::new()),
            key_bindings: Vec::new(),
            cursors: Vec::new(),
            value_bindings: Vec::new(),
            tooltip_anchors: Vec::new(),
            builder_constraints: Arc::new(HashMap::new()),
            layout_builders: Vec::new(),
            layout_debug: None,
            pointer_hovered: None,
            pointer_pressed: None,
            pointer_focused_button: None,
            hover_age: std::time::Duration::ZERO,
            fallback: HashMap::new(),
            error: None,
        }
    }

    /// Registra el destino de eventos de edición para `key`:
    /// solo se invocará cuando esa clave tenga el foco lógico
    /// y la ventana esté activa. Requiere haber reclamado el
    /// estado con `state` antes, en esta construcción.
    pub fn bind_text<S: 'static>(
        &mut self,
        key: WidgetKey,
        mut handler: impl FnMut(&mut S, &crate::editing::EditEvent) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = std::any::TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        if !claimed || (existing.is_some() && existing != Some(expected)) {
            self.record(StateError::BindingWithoutState {
                id: crate::ButtonId(0),
                key,
            });
            return;
        }
        self.text_bindings.push(TextBinding {
            key,
            snapshot: None,
            handler: Some(Box::new(move |raw: &mut dyn Any, event| {
                match raw.downcast_mut::<S>() {
                    Some(state) => handler(state, event),
                    None => false,
                }
            })),
        });
    }

    /// Registra un destino enfocable para esta construcción.
    /// El registro se aplica atómicamente al terminar con éxito
    /// (una construcción fallida conserva el anterior).
    /// Duplicar clave en la misma pasada es error. `button_id`
    /// asocia el destino a un botón existente: pulsarlo solicita
    /// el foco sin consumir su binding propio.
    pub fn register_focus(
        &mut self,
        key: &WidgetKey,
        enabled: bool,
        button_id: Option<crate::ButtonId>,
    ) {
        if self.focus_destinations.iter().any(|d| &d.key == key) {
            self.record(StateError::DuplicateFocusDestination(key.clone()));
            return;
        }
        self.focus_destinations
            .push(crate::runtime::FocusDestination {
                key: key.clone(),
                enabled,
                button_id,
                overlay_depth: self.overlay_depth,
            });
    }

    /// ¿Posee `key` el foco según la instantánea de esta construcción?
    pub fn is_focused(&self, key: &WidgetKey) -> bool {
        self.focused_snapshot.as_ref() == Some(key)
    }

    /// Destino enfocado al construir, si lo hay.
    pub fn focused_widget(&self) -> Option<&WidgetKey> {
        self.focused_snapshot.as_ref()
    }

    /// Destinos registrados hasta ahora en esta construcción.
    pub fn focus_destination_count(&self) -> usize {
        self.focus_destinations.len()
    }

    pub(crate) fn set_focused_snapshot(&mut self, focused: Option<WidgetKey>) {
        self.focused_snapshot = focused;
    }

    /// Registra la ventana construida por una lista virtual en
    /// esta pasada (la usa el Runtime para no reconstruir
    /// cuando un desplazamiento no la cambia).
    pub(crate) fn set_virtual_window(&mut self, id: crate::ScrollId, window: super::VirtualWindow) {
        self.virtual_windows.insert(id, window);
    }

    /// Fija los offsets de scroll para esta construcción
    /// (la usa el `Runtime` desde el `Frame`).
    pub(crate) fn set_scroll_offsets(
        &mut self,
        offsets: std::collections::HashMap<crate::ScrollId, usize>,
    ) {
        self.scroll_offsets = offsets;
    }

    /// Offset actual de una región de scroll (0 si nunca se
    /// desplazó). Es el valor *sin recortar* del `Frame`: el
    /// compositor lo clampea a `max_offset` al pintar.
    pub fn scroll_offset(&self, id: crate::ScrollId) -> usize {
        self.scroll_offsets.get(&id).copied().unwrap_or(0)
    }

    /// Marca una clave como presente a efectos de la GC de
    /// fin de construcción, sin reclamar su estado: las
    /// listas virtuales retienen así el estado de filas ya
    /// visitadas aunque estén fuera del viewport.
    pub fn retain(&mut self, key: &WidgetKey) {
        self.retained.insert(key.clone());
    }

    /// Claves reclamadas/retenidas en esta construcción.
    pub fn claimed_keys(&self) -> Vec<WidgetKey> {
        self.present.iter().cloned().collect()
    }

    /// Fija la instantánea de diagnóstico de esta construcción
    /// (la usa el `Runtime`; disponible para previews manuales).
    pub fn set_diagnostics(&mut self, diagnostics: DiagnosticsInfo) {
        self.diagnostics = diagnostics;
    }

    /// Instantánea del Runtime para esta construcción.
    pub fn diagnostics(&self) -> &DiagnosticsInfo {
        &self.diagnostics
    }

    /// Viewport snapshot for this construction (Phase 07C):
    /// frame logical size and density from the diagnostics
    /// snapshot, plus host-reported insets and keyboard
    /// metrics. Apps branch layout on
    /// `viewport().size_class(&Breakpoints::default())`
    /// while keeping the same keys/scroll ids, so state
    /// survives distribution changes.
    pub fn viewport(&self) -> super::responsive::ViewportInfo {
        let mut viewport = super::responsive::ViewportInfo::from_frame(
            self.diagnostics.logical_width as f32,
            self.diagnostics.logical_height as f32,
            self.diagnostics.density,
            super::responsive::WindowInsets {
                top: self.diagnostics.inset_top,
                left: self.diagnostics.inset_left,
                bottom: self.diagnostics.inset_bottom,
                right: self.diagnostics.inset_right,
            },
            self.diagnostics.keyboard_visible,
            self.diagnostics.keyboard_height,
        );
        viewport.reduced_motion = self.diagnostics.reduced_motion;
        viewport
    }

    /// Theme currently in scope for this construction: the
    /// innermost `with_theme` override, or the root theme
    /// installed by the Runtime. This is build-local state,
    /// never a global: sibling subtrees cannot observe each
    /// other's overrides, and the next build starts again
    /// from the root theme.
    pub fn theme(&self) -> &MaterialTheme {
        self.theme_stack.last().unwrap_or(&self.root_theme)
    }

    /// Installs the root theme of this context (the Runtime
    /// does it before every build from `AppConfig`; manual
    /// previews can do it explicitly). Also clears any
    /// subtree override stack.
    pub fn set_theme(&mut self, theme: MaterialTheme) {
        self.root_theme = theme;
        self.theme_stack.clear();
    }

    /// Builds a subtree under `theme`; the previous theme is
    /// restored when `build` returns, whatever it built.
    pub fn with_theme<R>(&mut self, theme: MaterialTheme, build: impl FnOnce(&mut Self) -> R) -> R {
        self.theme_stack.push(theme);
        let result = build(self);
        self.theme_stack.pop();
        result
    }

    /// Builds a subtree under a clone of the current theme
    /// mutated by `update` (the same derivation rule as
    /// `MaterialTheme::derived`): the enclosing theme is
    /// never modified.
    pub fn with_derived_theme<R>(
        &mut self,
        update: impl FnOnce(&mut MaterialTheme),
        build: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let mut derived = self.theme().clone();
        update(&mut derived);
        self.with_theme(derived, build)
    }

    fn record(&mut self, error: StateError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    /// Estado de reserva para seguir construyendo tras un error
    /// (duplicado o tipo incompatible) sin pánico. Se descarta
    /// al terminar la construcción; el primer error se devuelve
    /// al `Runtime`, que conserva la raíz anterior.
    fn fallback_state<S: 'static>(&mut self, initial: S) -> &mut S {
        match self
            .fallback
            .entry(TypeId::of::<S>())
            .or_insert_with(|| Box::new(initial) as Box<dyn Any>)
            .downcast_mut::<S>()
        {
            Some(state) => state,
            // Inalcanzable: la entrada se creó justo arriba con
            // este mismo tipo. Se evita el unwrap con un estado
            // estático por tipo vía fuga controlada no; en su
            // lugar, este camino no puede ocurrir.
            None => unreachable!("fallback recién insertado con el tipo pedido"),
        }
    }

    /// Reclama (creándolo si falta) el estado local de `key`.
    ///
    /// Inicialización perezosa: `initial` solo se ejecuta la
    /// primera vez que la clave aparece. Reclamar dos veces la
    /// misma clave en una construcción, o con otro tipo,
    /// registra un `StateError` y devuelve estado de reserva:
    /// el componente construye, pero la construcción completa
    /// se rechaza al aplicarla (ver documentación del módulo).
    pub fn state<S: 'static>(&mut self, key: &WidgetKey, initial: impl FnOnce() -> S) -> &mut S {
        if !self.present.insert(key.clone()) {
            self.record(StateError::DuplicateKey(key.clone()));
            return self.fallback_state(initial());
        }
        let expected = TypeId::of::<S>();
        let actual = self
            .store
            .type_of(key)
            .or_else(|| self.staged.get(key).map(|state| (**state).type_id()));
        if let Some(actual) = actual
            && actual != expected
        {
            self.record(StateError::TypeMismatch {
                key: key.clone(),
                expected,
                actual,
            });
            return self.fallback_state(initial());
        }
        if self.store.contains(key) {
            let entry = self.store.entries.get_mut(key).expect("recién comprobado");
            return match entry.downcast_mut::<S>() {
                Some(state) => state,
                None => unreachable!("el tipo se verificó justo arriba"),
            };
        }
        // Clave nueva: nace en staging y solo se fusiona al
        // almacén si finish() aplica la construcción.
        let entry = self
            .staged
            .entry(key.clone())
            .or_insert_with(|| Box::new(initial()) as Box<dyn Any>);
        match entry.downcast_mut::<S>() {
            Some(state) => state,
            None => unreachable!("el tipo se verificó justo arriba"),
        }
    }

    /// Acceso mutable al estado ya reclamado en esta
    /// construcción (sin volver a reclamarlo): para que un
    /// contenedor actualice su propio estado tras construir
    /// hijos (p. ej. las claves retenidas de una lista virtual).
    pub(crate) fn state_mut_existing<S: 'static>(&mut self, key: &WidgetKey) -> Option<&mut S> {
        self.store
            .entries
            .get_mut(key)
            .or_else(|| self.staged.get_mut(key))
            .and_then(|entry| entry.downcast_mut::<S>())
    }

    /// Lee el estado de `key` sin reclamarlo en esta
    /// construcción (debe reclamarse antes con `state` en la
    /// misma pasada para que exista). Para previews después
    /// de construir el propio componente en el mismo build.
    pub fn peek_state<S: 'static>(&self, key: &WidgetKey) -> Option<&S> {
        self.store
            .get_ref(key)
            .or_else(|| self.staged.get(key).and_then(|s| s.downcast_ref::<S>()))
    }

    /// Registers the IME snapshot provider for a binding
    /// previously registered with `bind_text` under the same
    /// key (Phase 06E: custom editors outside `TextField`).
    /// Without one, the Runtime falls back to the legacy
    /// `TextFieldState` snapshot path.
    pub fn bind_text_snapshot<S: 'static>(
        &mut self,
        key: WidgetKey,
        mut handler: impl FnMut(&S) -> Option<TextSnapshot> + Send + 'static,
    ) {
        let Some(binding) = self.text_bindings.iter_mut().find(|b| b.key == key) else {
            self.record(StateError::BindingWithoutState {
                id: crate::ButtonId(0),
                key,
            });
            return;
        };
        binding.snapshot = Some(Box::new(move |raw: &(dyn Any + 'static)| {
            raw.downcast_ref::<S>().and_then(&mut handler)
        }));
    }

    /// Registra la captura de puntero de un control deslizante:
    /// el handler recibe cada `Down`/`Move`/`Up` sobre su
    /// botón (con el rectángulo asignado) y devuelve si el
    /// estado cambió de forma efectiva. Requiere haber reclamado
    /// el estado con `state` antes, en esta construcción. Un
    /// id con binding de puntero no llega a `on_click`.
    pub fn bind_pointer<S: 'static>(
        &mut self,
        id: ButtonId,
        key: WidgetKey,
        mut handler: impl FnMut(&mut S, &PointerSample) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        if !claimed || (existing.is_some() && existing != Some(expected)) {
            self.record(StateError::BindingWithoutState { id, key });
            return;
        }
        self.pointer_bindings.push(PointerBinding {
            id,
            key,
            handler: Some(Box::new(
                move |raw: &mut dyn Any, sample: &PointerSample| match raw.downcast_mut::<S>() {
                    Some(state) => handler(state, sample),
                    None => false,
                },
            )),
        });
    }

    /// Registers a keyboard shortcut for `chord` (Phase
    /// 07G): fires when the Runtime resolves a key press
    /// with that exact chord, within the overlay scope
    /// active at registration. Plain-character chords are
    /// never intercepted while a text field owns focus
    /// (text keeps precedence); command chords (Ctrl/Alt/
    /// Meta) may still fire. `handler` returns whether the
    /// state changed. Requires `state` claimed for `key`.
    pub fn bind_key<S: 'static>(
        &mut self,
        chord: KeyChord,
        key: WidgetKey,
        handler: impl FnMut(&mut S) -> bool + Send + 'static,
    ) {
        self.bind_key_impl(chord, key, false, handler);
    }

    /// Registers a key handler that fires only while `key`
    /// owns logical focus (Phase 07G; slider arrows use
    /// this). Same handler contract as `bind_key`.
    pub(crate) fn bind_focused_key<S: 'static>(
        &mut self,
        chord: KeyChord,
        key: WidgetKey,
        handler: impl FnMut(&mut S) -> bool + Send + 'static,
    ) {
        self.bind_key_impl(chord, key, true, handler);
    }

    fn bind_key_impl<S: 'static>(
        &mut self,
        chord: KeyChord,
        key: WidgetKey,
        requires_focus: bool,
        mut handler: impl FnMut(&mut S) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        if !claimed || (existing.is_some() && existing != Some(expected)) {
            self.record(StateError::BindingWithoutState {
                id: crate::ButtonId(0),
                key,
            });
            return;
        }
        let boxed: StateHandler =
            Box::new(move |raw: &mut dyn Any| match raw.downcast_mut::<S>() {
                Some(state) => handler(state),
                None => false,
            });
        self.key_bindings.push(KeyBinding {
            chord,
            key,
            overlay_depth: self.overlay_depth,
            requires_focus,
            handler: Some(boxed),
        });
    }

    /// Marks `id` as a tooltip anchor (Phase 07G): the
    /// Runtime arms its delayed reveal only for claimed
    /// anchors, so plain hovers never schedule work.
    pub(crate) fn register_tooltip_anchor(&mut self, id: crate::ButtonId) {
        if !self.tooltip_anchors.contains(&id) {
            self.tooltip_anchors.push(id);
        }
    }

    /// Claims a layout debug inspector configuration for
    /// the frame built from this build (Phase 07H.2).
    /// Last call per build wins; the Runtime applies it
    /// to the frame before the next render.
    pub fn set_layout_debug_config(&mut self, config: crate::LayoutDebugConfig) {
        self.layout_debug = Some(config);
    }

    /// Installs LayoutBuilder local constraints from the
    /// previous measure pass (Phase 07H.2). Runtime-only.
    pub(crate) fn set_builder_constraints(
        &mut self,
        constraints: Arc<HashMap<WidgetKey, crate::BoxConstraints>>,
    ) {
        self.builder_constraints = constraints;
    }

    /// Local constraints measured for LayoutBuilder
    /// `key` in the previous pass, if any (07H.2).
    pub fn layout_constraints(&self, key: &WidgetKey) -> Option<crate::BoxConstraints> {
        self.builder_constraints.get(key).copied()
    }

    /// Viewport-derived fallback constraints (Phase
    /// 07H.2): the drawable area as upper bounds. Used by
    /// `LayoutBuilder` on the first build, before any
    /// measure pass has recorded its local allotment;
    /// afterwards the recorded local constraints rule.
    pub fn viewport_constraints(&self) -> crate::BoxConstraints {
        let viewport = self.viewport();
        let width = viewport.available_width();
        let height = viewport.available_height();
        crate::BoxConstraints::new(
            0,
            Some(if width.is_finite() {
                width.ceil().max(0.0) as usize
            } else {
                0
            }),
            0,
            Some(if height.is_finite() {
                height.ceil().max(0.0) as usize
            } else {
                0
            }),
        )
    }

    /// Registers `key` as a LayoutBuilder claimed by
    /// this build (Phase 07H.2): the Runtime measures
    /// the applied tree and rebuilds once with the
    /// recorded local constraints when they changed.
    pub fn register_layout_builder(&mut self, key: WidgetKey) {
        // RT-13 (Phase M03): duplicate builder keys are a
        // build error, not a silent last-wins — same rule
        // as duplicate state claims.
        if self.layout_builders.contains(&key) {
            self.record(StateError::DuplicateKey(key));
        } else {
            self.layout_builders.push(key);
        }
    }

    /// Registers the system cursor shown while `id` is
    /// hovered (Phase 07G). Last registration per id wins.
    pub fn set_cursor(&mut self, id: crate::ButtonId, kind: CursorKind) {
        self.cursors.retain(|(existing, _)| *existing != id);
        self.cursors.push((id, kind));
    }

    /// Registers the semantics value-action handler for
    /// `key` (Phase 07G): Increment/Decrement/SetValue
    /// calls from `Runtime::perform_semantics_action`,
    /// with the widget's own step/normalization rules.
    pub(crate) fn register_value_action<S: 'static>(
        &mut self,
        key: WidgetKey,
        mut handler: impl FnMut(&mut S, super::semantics::SemanticsActionCall) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        if !claimed || (existing.is_some() && existing != Some(expected)) {
            self.record(StateError::BindingWithoutState {
                id: crate::ButtonId(0),
                key,
            });
            return;
        }
        self.value_bindings.push(ValueBinding {
            key,
            handler: Some(Box::new(move |raw: &mut dyn Any, call| {
                match raw.downcast_mut::<S>() {
                    Some(state) => handler(state, call),
                    None => false,
                }
            })),
        });
    }

    /// Hover snapshot from the Runtime (Phase 07G): is
    /// this button the current hover target (mouse/pen)?
    pub fn is_hovered(&self, id: crate::ButtonId) -> bool {
        self.pointer_hovered == Some(id)
    }

    /// Press snapshot from the Runtime (Phase 07G).
    pub fn is_pressed(&self, id: crate::ButtonId) -> bool {
        self.pointer_pressed == Some(id)
    }

    /// Whether this button belongs to the focused
    /// destination in this build's snapshot (Phase 07G).
    pub fn is_button_focused(&self, id: crate::ButtonId) -> bool {
        self.pointer_focused_button == Some(id)
    }

    /// How long the current hover target has been hovered
    /// (Phase 07G; zero when nothing is hovered). Used by
    /// timed hover affordances such as `Tooltip`.
    pub fn hover_age(&self) -> std::time::Duration {
        self.hover_age
    }

    pub(crate) fn set_pointer_snapshot(
        &mut self,
        hovered: Option<crate::ButtonId>,
        pressed: Option<crate::ButtonId>,
        focused_button: Option<crate::ButtonId>,
        hover_age: std::time::Duration,
    ) {
        self.pointer_hovered = hovered;
        self.pointer_pressed = pressed;
        self.pointer_focused_button = focused_button;
        self.hover_age = hover_age;
    }

    /// Registra qué ocurre cuando el botón `id` recibe un click
    /// aceptado: `handler` muta el estado de `key` y devuelve si
    /// cambió de forma efectiva (`false` ⇒ sin reconstrucción).
    /// Requiere haber reclamado el estado con `state` antes, en
    /// esta misma construcción. Los clicks de botones sin
    /// asociación siguen llegando a `Application::on_click`.
    pub fn bind_button<S: 'static>(
        &mut self,
        id: ButtonId,
        key: WidgetKey,
        mut handler: impl FnMut(&mut S) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        let type_ok = existing == Some(expected);
        if !claimed || (existing.is_some() && !type_ok) {
            self.record(StateError::BindingWithoutState { id, key });
            return;
        }
        self.bindings.push(ButtonBinding {
            id,
            handler: ClickHandler::State(key, Box::new(move |raw: &mut dyn Any| {
                match raw.downcast_mut::<S>() {
                    Some(state) => handler(state),
                    None => false,
                }
            })),
        });
    }

    /// Registers a Back/Escape handler for `key` (Phase
    /// 07D): invoked by the Runtime on `Event::BackRequested`
    /// in reverse registration order (after the IME check)
    /// until one returns `true`. Typical use: close the top
    /// overlay, else pop the navigator. Requires `state`
    /// to have been claimed for `key` in this build.
    pub fn bind_back<S: 'static>(
        &mut self,
        key: WidgetKey,
        mut handler: impl FnMut(&mut S) -> bool + Send + 'static,
    ) {
        let claimed = self.present.contains(&key);
        let expected = TypeId::of::<S>();
        let existing = self
            .store
            .type_of(&key)
            .or_else(|| self.staged.get(&key).map(|state| (**state).type_id()));
        if !claimed || (existing.is_some() && existing != Some(expected)) {
            self.record(StateError::BindingWithoutState {
                id: crate::ButtonId(0),
                key,
            });
            return;
        }
        self.back_bindings.push(BackBinding {
            key,
            handler: Some(Box::new(move |raw: &mut dyn Any| {
                match raw.downcast_mut::<S>() {
                    Some(state) => handler(state),
                    None => false,
                }
            })),
        });
    }

    /// Current overlay focus scope depth (0 = base content).
    pub fn overlay_depth(&self) -> usize {
        self.overlay_depth
    }

    /// Builds overlay content under a focus-trapped scope:
    /// destinations registered inside get this depth, focus
    /// cycling stays inside while the overlay is present,
    /// and focus returns to the pre-overlay destination on
    /// close (handled by the Runtime's focus manager).
    pub fn with_overlay_scope<R>(&mut self, build: impl FnOnce(&mut Self) -> R) -> R {
        self.overlay_depth += 1;
        let result = build(self);
        self.overlay_depth -= 1;
        result
    }

    // --- Reactive state, async tasks and services (07E) ---

    pub(crate) fn set_pending_arc(
        &mut self,
        pending: Arc<std::sync::Mutex<crate::runtime::PendingSlot>>,
    ) {
        self.pending_arc = Some(pending);
    }

    pub(crate) fn set_dirty_shared(
        &mut self,
        live: Arc<std::sync::Mutex<std::collections::HashSet<usize>>>,
        snapshot: Arc<std::collections::HashSet<usize>>,
    ) {
        self.dirty_arc = Some(live);
        self.dirty_snapshot = snapshot;
    }

    /// Number of distinct signal/computed identities marked
    /// dirty since the previous applied build (RT-22 stage 1:
    /// dirty-key capture from `observe`/`signal` notifiers,
    /// snapshotted at this build's start). Retained-subtree
    /// skipping itself is not implemented yet.
    pub fn dirty_signal_count(&self) -> usize {
        self.dirty_snapshot.len()
    }

    pub(crate) fn set_task_hub(&mut self, hub: Arc<TaskHub>) {
        self.task_hub = hub;
    }

    pub(crate) fn set_services(&mut self, services: ServiceRegistry) {
        self.services = Some(services);
    }

    fn invalidation_notifier(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let pending = self.pending_arc.clone()?;
        // RT-02 (Phase M00.1): merging the pending slot is
        // not enough — an idle host blocked in `select` /
        // waiting for a frame request never wakes to drain
        // it. The notifier also wakes the host through the
        // task hub (same callback worker completions use);
        // hosts coalesce redundant wakes.
        let hub = Arc::downgrade(&self.task_hub);
        Some(Arc::new(move || {
            // RT-19: a poisoned pending mutex must not silently
            // drop the invalidation — recover uniformly.
            pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .merge(Invalidation::Rebuild);
            if let Some(hub) = hub.upgrade() {
                hub.wake();
            }
        }))
    }

    /// Claims (creating on first use) the reactive signal
    /// stored under `key`, reusing the widget state store:
    /// the same `Signal` handle persists across builds and
    /// is garbage-collected with the key like any state.
    /// The Runtime invalidation notifier is (re)installed
    /// on every claim, so `set` from any thread (including
    /// binding handlers) schedules exactly one rebuild.
    pub fn signal<T: Clone + PartialEq + Send + Sync + 'static>(
        &mut self,
        key: &WidgetKey,
        initial: impl FnOnce() -> T,
    ) -> Signal<T> {
        let signal = self
            .state::<Signal<T>>(key, || Signal::new(initial()))
            .clone();
        if let Some(notifier) = self.invalidation_notifier() {
            let identity = signal.identity();
            let wrapped = self.dirty_wrapped(identity, notifier);
            self.signal_subscriptions.push(Box::new(signal.install_notifier(wrapped)));
        }
        signal
    }

    /// Reads a signal and subscribes this build to it: the
    /// subscription lives only for bugs applied builds —
    /// replaced on the next applied build, so widgets that
    /// stop reading the signal release it automatically.
    pub fn observe<T: Clone + PartialEq + Send + Sync + 'static>(
        &mut self,
        signal: &Signal<T>,
    ) -> T {
        let notifier = self
            .invalidation_notifier()
            .unwrap_or_else(|| Arc::new(|| {}) as Arc<dyn Fn() + Send + Sync>);
        self.observe_source(signal.identity(), notifier, |callback| {
            signal.subscribe_erased(callback)
        });
        signal.get()
    }

    /// Reads a computed value and subscribes this build to
    /// all of its (transitive) dependencies.
    pub fn observe_computed<T: Clone + Send + Sync + 'static>(
        &mut self,
        computed: &Computed<T>,
    ) -> T {
        let notifier = self
            .invalidation_notifier()
            .unwrap_or_else(|| Arc::new(|| {}) as Arc<dyn Fn() + Send + Sync>);
        let identity = computed.identity();
        self.observe_source(identity, notifier, |callback| {
            computed.subscribe_erased(callback)
        });
        computed.get()
    }

    /// Claims (creating on first use) the animation
    /// controller stored under `key` (Phase 07F). The same
    /// handle persists across builds; `spec` is re-applied
    /// each claim preserving progress. Claimed controllers
    /// are advanced by the Runtime tick and released when
    /// the key disappears from builds.
    pub fn animation(&mut self, key: &WidgetKey, spec: AnimationSpec) -> AnimationController {
        // Claiming twice in one build (e.g. an app pre-claims
        // an overlay controller to prune finished exits, then
        // `overlay_host_animated` claims it again) must return
        // the same handle without a DuplicateKey: the second
        // claim reuses the first instead of re-claiming state.
        if let Some((_, existing)) = self
            .animation_handles
            .iter()
            .find(|(existing_key, _)| existing_key == key)
        {
            let controller = existing.clone();
            controller.configure(spec);
            return controller;
        }
        let controller = self
            .state::<AnimationController>(key, || AnimationController::new(spec))
            .clone();
        controller.configure(spec);
        self.animation_handles
            .push((key.clone(), controller.clone()));
        controller
    }

    /// Wraps an invalidation notifier so effective changes
    /// also record their cell identity in the shared dirty
    /// set (RT-22 stage 1). Poison recovery is uniform (RT-19).
    fn dirty_wrapped(
        &self,
        identity: usize,
        notifier: Arc<dyn Fn() + Send + Sync>,
    ) -> Arc<dyn Fn() + Send + Sync> {
        let dirty = self.dirty_arc.clone();
        Arc::new(move || {
            if let Some(dirty) = &dirty {
                dirty
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(identity);
            }
            notifier();
        })
    }

    fn observe_source(
        &mut self,
        identity: usize,
        notifier: Arc<dyn Fn() + Send + Sync>,
        subscribe: impl FnOnce(Arc<dyn Fn() + Send + Sync>) -> Box<dyn Any + Send>,
    ) {
        if self.observed.contains(&identity) {
            return;
        }
        self.observed.push(identity);
        let wrapped = self.dirty_wrapped(identity, notifier);
        let guard = subscribe(wrapped);
        self.signal_subscriptions.push(guard);
    }

    /// Task hub for background work (Phase 07E). Spawn from
    /// handlers/builds; results arrive via `spawn_into`
    /// signals or `TaskHandle` slots after the Runtime
    /// drains completions at frame boundaries.
    pub fn tasks(&self) -> Arc<TaskHub> {
        self.task_hub.clone()
    }

    /// Resolves a shared service by type: innermost subtree
    /// override first, then the app-scoped registry.
    pub fn service<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let wanted = TypeId::of::<T>();
        for (id, erased) in self.scoped_services.iter().rev() {
            if *id == wanted {
                return erased.clone().downcast::<T>().ok();
            }
        }
        self.services.as_ref().and_then(|registry| registry.get())
    }

    /// Provides a service for the rest of this build
    /// (subtree-scoped; does not persist across builds).
    pub fn provide_service<T: Send + Sync + 'static>(&mut self, service: Arc<T>) {
        self.scoped_services
            .push((TypeId::of::<T>(), service as Arc<dyn Any + Send + Sync>));
    }

    /// Builds a subtree with `service` shadowing any
    /// app-scoped instance of `T` for the duration.
    pub fn with_service<T: Send + Sync + 'static, R>(
        &mut self,
        service: Arc<T>,
        build: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.scoped_services
            .push((TypeId::of::<T>(), service as Arc<dyn Any + Send + Sync>));
        let result = build(self);
        self.scoped_services.pop();
        result
    }

    /// Claves reclamadas en esta construcción hasta ahora.
    /// Tras una construcción aplicada, el almacén retiene
    /// exactamente este conjunto (GC de `finish`), así que es
    /// el número de estados retenidos que verá el Runtime.
    pub fn claimed_count(&self) -> usize {
        self.present.len()
    }

    /// Primer error registrado en esta construcción, si lo hay.
    pub fn error(&self) -> Option<&StateError> {
        self.error.as_ref()
    }

    /// Aplica la construcción: fusiona el staging en el
    /// almacén, libera el estado de claves no presentes y
    /// devuelve las asociaciones registradas. Si hubo error,
    /// el staging se descarta con esta llamada (sus estados se
    /// destruyen) y el almacén persistente queda intacto.
    pub(crate) fn finish(mut self, root: &crate::View) -> Result<BuildOutcome, StateError> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        let events = self.validate_callbacks(root)?;
        let all_ids = self
            .bindings
            .iter()
            .map(|b| b.id)
            .chain(self.pointer_bindings.iter().map(|b| b.id));
        let mut unique = HashSet::new();
        for id in all_ids {
            if !unique.insert(id) {
                return Err(StateError::DuplicateBinding(id));
            }
        }
        let inserted = self.staged.keys().cloned().collect();
        self.store.entries.extend(self.staged.drain());
        let retained_all: HashSet<WidgetKey> =
            self.present.union(&self.retained).cloned().collect();
        Ok(BuildOutcome {
            events,
            retained: retained_all,
            inserted,
            bindings: std::mem::take(&mut self.bindings),
            pointer_bindings: std::mem::take(&mut self.pointer_bindings),
            back_bindings: std::mem::take(&mut self.back_bindings),
            signal_subscriptions: std::mem::take(&mut self.signal_subscriptions),
            animation_handles: std::mem::take(&mut self.animation_handles),
            windows: std::mem::take(&mut self.virtual_windows),
            destinations: std::mem::take(&mut self.focus_destinations),
            text_bindings: std::mem::take(&mut self.text_bindings),
            key_bindings: std::mem::take(&mut self.key_bindings),
            cursors: std::mem::take(&mut self.cursors),
            value_bindings: std::mem::take(&mut self.value_bindings),
            tooltip_anchors: std::mem::take(&mut self.tooltip_anchors),
            layout_builders: std::mem::take(&mut self.layout_builders),
            layout_debug: self.layout_debug,
            observed: std::mem::take(&mut self.observed),
        })
    }
}
