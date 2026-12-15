//! Vocabulario declarativo sobre el árbol y el layout de Kairux.
//!
//! # Modelo (Fase 8.1)
//!
//! Los widgets son *constructores por valor* que se traducen al
//! `View`/`Content` existente con `build(self) -> View`: no hay
//! un segundo árbol persistente, ni reconciliación, ni
//! `Box<dyn Widget>`. La composición es por ownership: cada
//! `child(...)` consume el widget hijo (o un `View` ya construido)
//! y lo mueve al árbol final; el orden de inserción es el orden
//! de dibujo y de layout. La composición condicional es Rust
//! ordinario (`if`, iteradores, `Option`): no hacen falta macros.
//!
//! El trait [`Widget`] existe para que `child`/`children` acepten
//! cualquier widget (incluido `View` mismo y componentes
//! personalizados del usuario) con despacho estático, sin exigir
//! conversiones previas. Los constructores funcionales anteriores
//! (`column`, `button`, `vertical_scroll`, …) se conservan como
//! API compatible y son exactamente lo que los builders invocan.
//!
//! Los builders aplican sus modificadores en un orden fijo
//! documentado en `modifiers` —una sola semántica, la de `View`—
//! y solo exponen propiedades que el motor representa hoy.
//!
//! ```text
//! Column::new().spacing(16).padding(24)
//!     .child(Text::new("Hello, Kairux").size(32.0).weight(FontWeight::Bold))
//!     .child(Button::new("Incrementar").id(INCREMENT))
//!     .build()
//! ```
use crate::{
    Color, Content, HorizontalAlignment, TextStyle, VerticalAlignment, View,
};
pub use crate::{button, column, row, row_or_column, vertical_scroll};

/// Un constructor declarativo que se traduce a un `View`.
///
/// `build` consume el widget por valor (ownership): no hay
/// clonaciones ni estado retenido. Un componente personalizado
/// solo necesita implementar este trait; también puede ser una
/// función que devuelva `View`, insertable directamente.
pub trait Widget {
    fn build(self) -> View;

    /// Context-aware build (Phase M01, ADR-001): defaults
    /// to the pure `build`. Widgets that read build-time
    /// snapshots (hover/focus, local constraints) override
    /// this instead of growing a second entry point, and
    /// containers reach it through `CtxWidget`.
    fn build_with_context(self, _ctx: &mut BuildContext) -> View
    where
        Self: Sized,
    {
        self.build()
    }
}

/// Un `View` ya construido es un widget trivial: permite mezclar
/// vistas funcionales y declarativas en los mismos hijos.
impl Widget for View {
    fn build(self) -> View {
        self
    }
}

/// A widget that builds against the live `BuildContext`
/// (Phase M01 component contract, API-13/UI-04).
///
/// Pure widgets ([`Widget`]) build through the blanket
/// impl below; stateful widgets build through their
/// existing `build(ctx)` entry points. Containers accept
/// both through `child()` (pure) and `child_ctx(ctx, …)`
/// (context-aware), so stateful controls compose inside
/// any container without manual pre-building:
///
/// ```ignore
/// fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
///     Column::new()
///         .child(Text::new("Level"))
///         .child_ctx(ctx, Slider::new(key, ButtonId(1)))
///         .build()
/// }
/// ```
///
/// The context is threaded explicitly at the insertion
/// point — no type erasure, no deferred thunks, no second
/// tree: `build_with_context` runs exactly when the
/// inherent/trait `build(ctx)` would have run in the old
/// manual pattern. See `docs/modernization/component-contract.md`
/// (ADR-001) for the rejected alternatives.
pub trait CtxWidget {
    fn build_with_context(self, ctx: &mut BuildContext) -> View;
}

impl<T: Widget> CtxWidget for T {
    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Widget::build_with_context(self, ctx)
    }
}

/// Manual `CtxWidget` impls for widgets with inherent
/// `build(ctx)` entry points (stateful controls and the
/// animated family): each delegates to its existing
/// build, preserving state-claiming order exactly. A
/// blanket impl over `StatefulWidget` was rejected by
/// coherence (E0119 against the `Widget` blanket above);
/// see ADR-001 in `docs/modernization/component-contract.md`.
macro_rules! ctx_widget {
    ($($t:ty),+ $(,)?) => {
        $(impl CtxWidget for $t {
            fn build_with_context(self, ctx: &mut BuildContext) -> View {
                self.build(ctx)
            }
        })+
    };
}

ctx_widget!(
    Slider,
    TextField,
    Checkbox,
    Switch,
    RadioGroup,
    SelectableChip,
    ExpandableTile,
    CounterWidget,
    VirtualList,
    AnimatedContainer,
    AnimatedOpacity,
    AnimatedSize,
    AnimatedPadding,
    AnimatedTranslation,
    AnimatedSwitcher,
    Focusable,
    Tooltip
);

/// Texto proporcional con estilo explícito; alias de `crate::typography`.
pub fn text(value: impl Into<String>, style: TextStyle, color: Color) -> View {
    crate::typography(value, style, color)
}

mod align;
pub mod inspector;
pub use inspector::{
    InspectorConstraints, InspectorNode, InspectorSnapshot, InspectorTransform, RegionCount,
    RuntimeSnapshot, ScopeCount,
};
mod animation;
mod checkbox;
mod appbar;
mod avatar;
mod badge;
mod button;
mod card;
mod center;
mod chip;
mod constrained;
mod column;
mod container;
mod counter;
mod custom;
mod data_table;
mod feedback;
mod skeleton;
mod dialog;
mod toast;
mod divider;
mod expandable;
mod flex;
mod focusable;
mod gallery;
mod gesture_detector;
mod key;
mod layout_builder;
mod list_tile;
mod modifiers;
mod navigation;
mod overlay;
mod padding;
mod progress;
mod radio;
mod reactive;
mod responsive;
mod safe_area;
mod scroll;
mod semantics;
mod stack;
mod tooltip;
mod virtual_list;
mod wrap;
mod slider;
mod switch;
mod sized_box;
mod state;
mod style;
pub(crate) use style::logical_px;
mod text;
mod textfield;

pub use align::Align;
pub use animation::{
    AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedSize, AnimatedSwitcher,
    AnimatedTranslation, AnimStatus, AnimationController, AnimationSpec, Curve, Interpolate,
    Repeat, SwitchTransition, Transition, Tween, transition_pair,
};
pub use appbar::AppBar;
pub use checkbox::Checkbox;
pub use avatar::Avatar;
pub use badge::Badge;
pub use chip::{Chip, SelectableChip};
pub use button::Button;
pub use center::{Center, center};
pub use column::{Column, Row};
pub use container::Container;
pub use counter::{CounterState, CounterWidget};
pub use dialog::{Dialog, DialogAction};
pub use toast::Toast;
pub use data_table::{DataColumn, DataTable, DataTableState, SortDirection};
pub use feedback::{Alert, AlertSeverity, EmptyState};
pub use skeleton::Skeleton;
pub use custom::Custom;
pub use constrained::ConstrainedBox;
pub use divider::Divider;
pub use expandable::ExpandableTile;
pub use gallery::{GALLERY_COUNTER_IDS, GALLERY_TILE_ID, component_gallery};
pub use list_tile::ListTile;
pub use navigation::{
    NavKind, NavTransition, Navigator, RoutePreservation, SWIPE_COMMIT_MIN_PROGRESS,
    SWIPE_COMMIT_PROGRESS, SWIPE_COMMIT_VELOCITY, SwipeBackHandle, bind_navigator_back,
    route_key, swipe_back_detector,
};
pub use overlay::{
    OverlayEntry, OverlayId, OverlayKind, OverlayStack, OverlayView, overlay_host,
    overlay_host_animated,
};
pub use progress::{CircularProgress, LinearProgressIndicator};
pub use radio::{RadioGroup, RadioState};
pub use reactive::{Computed, Signal, SignalSource, Subscription};
pub use responsive::{
    Breakpoints, Orientation, SizeClass, ViewportInfo, WindowInsets, pick,
    pick as pick_size_class,
};
pub use slider::{Slider, SliderState};
pub use switch::Switch;
pub use flex::{Expanded, Flexible, FlexibleFit, Spacer};
pub use layout_builder::LayoutBuilder;
pub use safe_area::SafeArea;
pub use stack::{Positioned, Stack};
pub use wrap::Wrap;
pub use focusable::Focusable;
pub use card::Card;
pub use key::WidgetKey;
pub use padding::Padding;
pub use scroll::VerticalScroll;
mod scroll_bar;
mod scroll_view;
mod search_field;
mod segmented;
mod select;
mod transform;
pub use scroll_bar::ScrollBar;
pub use transform::Transform;
pub use scroll_view::{
    ScrollActivityState, ScrollController, ScrollMetrics, ScrollView,
};
pub(crate) use semantics::{SemanticsActionCall, semantics_id};
pub use semantics::{
    AccessibilityRole, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId,
    SemanticsNode, SemanticsValue,
};
pub use tooltip::{TOOLTIP_DELAY, Tooltip};
pub use virtual_list::{
    StateRetention, VirtualList, VirtualListState, VirtualWindow, visible_range,
};
pub use sized_box::SizedBox;
pub use state::{
    BuildContext, DiagnosticsInfo, PointerPhase, PointerSample, StatefulWidget, StateError,
    StateStore, TextSnapshot,
};
pub use gesture_detector::{GestureDetector, GestureEvent};
pub use style::{
    ButtonParts, ButtonTemplate, CardTemplate, CheckboxTemplate, ComponentStyle,
    ComponentVariant, ControlState, DANGER_BACKGROUND, DANGER_CONTENT, DefaultButtonTemplate,
    DefaultCardTemplate, DefaultListTileTemplate, DefaultTextFieldTemplate, DefaultToggleTemplate,
    ListTileParts, ListTileTemplate, ResolvedStyle, StackedButtonTemplate, SwitchTemplate,
    TextFieldParts, TextFieldTemplate, ToggleParts, resolve_control_style, state_style,
    token_style, variant_style,
};
pub(crate) use state::{
    BackBinding, BuildOutcome, ButtonBinding, DetectorRegistration, GestureBinding, KeyBinding,
    OwnedSubscription, PointerBinding, RegisteredOverlay, RetainedRegion, TextBinding,
    ValueBinding,
    dependency_owners_from, regions_from_outcome,
};
pub(crate) use gesture_detector::GestureCallbackKind;
pub(crate) use scroll_view::{ScrollCommand, ScrollControllerInner};
pub use text::Text;
mod icon;
mod image;
mod surface;
pub use icon::{Icon, IconButton, IconGlyph};
pub use surface::{Surface, SurfaceTone};
pub use image::{Image, RgbImage};
pub use search_field::SearchField;
pub use segmented::{SegmentedControl, SegmentedOption, SegmentedState};
pub use select::{Select, SelectOption, SelectState};
pub use textfield::{
    FormValidator, TextField, TextFieldState, ValidationTiming, max_length_validator,
    min_length_validator, required_validator, sanitize, sanitize_for_mode, sanitize_multiline,
};

/// Contenedor decorable con los modificadores de View.
pub fn container(child: View) -> View {
    column([child]).stretch()
}

/// Reserva dimensiones opcionales. Con `None`, usa el tamaño del hijo en ese eje.
pub fn sized_box(width: Option<usize>, height: Option<usize>, child: Option<View>) -> View {
    View::new(Content::Box {
        child: Box::new(child.unwrap_or_else(|| column([]))),
        width: crate::core::pack_len(width),
        height: crate::core::pack_len(height),
        min_width: crate::core::pack_len(None),
        max_width: crate::core::pack_len(None),
        min_height: crate::core::pack_len(None),
        max_height: crate::core::pack_len(None),
        halign: HorizontalAlignment::Start,
        valign: VerticalAlignment::Start,
    })
}

/// Pide una parte del espacio restante del eje principal.
pub fn expanded(child: View) -> View {
    child.flex(1)
}

/// Revela verticalmente el hijo sin cambiar su ancho medido. Los hermanos se
/// colocan con la altura revelada y el contenido oculto queda fuera de los clics.
pub fn reveal(progress: u16, child: View) -> View {
    View::new(Content::Reveal(progress, Box::new(child)))
}
