// So `ui!` expansions (`::kairux::widgets::...`) also
// resolve when used inside this crate itself (Phase M02
// hygiene). Renamed external dependencies remain a
// documented limitation of the absolute-path emission.
extern crate self as kairux;

pub mod app;
pub mod core;
pub mod engine;
pub mod runtime;
pub mod live_layout;


mod state;


pub mod material;
pub mod typography;
pub mod editing;
pub mod gallery;
pub mod widgets;


#[cfg(target_os = "linux")]
#[path = "../../platforms/linux/mod.rs"]
pub mod linux;

#[cfg(target_os = "macos")]
#[path = "../../platforms/macos/mod.rs"]
pub mod macos;

#[cfg(target_os = "windows")]
#[path = "../../platforms/windows/mod.rs"]
pub mod windows;

// Pure Win32 input translation (WIN-01): compiled on
// Windows for the host and under test on every host so
// its rules are unit-verified without a Windows machine.
#[cfg(any(target_os = "windows", test))]
#[path = "../../platforms/windows/input.rs"]
pub(crate) mod windows_input;

pub use app::launch as run_app;
pub use app::{App, AppError};
/// The `ui!` declarative syntax compiler (Phase M02,
/// std-only proc-macro in `kairux-macros`). Also available
/// through the prelude.
pub use kairux_macros::ui;
pub use core::{
    BlendMode, BoxConstraints, Bounds, Brush, ButtonId, Color, ColorA, CrossAxisAlignment,
    CustomPaint, EdgePadding,
    FillRule, GradientStop, HorizontalAlignment, ImageFilter, Insets, LayerOptions, Length,
    MainAxisAlignment, OpacityMask, OverflowPolicy, Paint, PaintSink, PaintStyle,
    Path, Point, Premultiplied, Rect, ScrollDirection, ScrollId, ScrollPhysics, Size, StrokeCap,
    StrokeJoin, Transform2D, TransformOrigin, Vector,
    VerticalAlignment, View, button, column, horizontal_scroll, row, row_or_column,
    scroll_view, transform_view, vertical_scroll,
};
pub(crate) use core::{Axis, Content, Flow};
pub use editing::{EditError, TextEditingController, TextSelection};
pub use engine::{
    BackendPreference, Frame, FrameStats, GpuInfo, LayoutDebugConfig, NativeSurface, OverflowAxis,
    OverflowReport, PresentMode, VectorRasterMode,
};
pub use material::MaterialTheme;
/// The design-system theme type. Today this is
/// `MaterialTheme` (the only implemented system); the
/// generic `Theme` trait/system split is M07 work — see
/// `docs/modernization/public-api-spec.md` §Themes.
pub use material::MaterialTheme as Theme;
pub use runtime::{
    AppConfig, Application, AsyncValue, CancellationToken, CursorKind, KeyChord, KeyCode,
    KeyModifiers, PointerDevice, Runtime, ServiceRegistry, TaskHandle, TaskHub,
};
pub use widgets::{
    Align, AnimStatus, Icon, IconButton, IconGlyph, Surface, SurfaceTone, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedSize,
    AnimatedSwitcher, AnimatedTranslation, AnimationController, AnimationSpec, AppBar, Avatar,
    Badge, Breakpoints, BuildContext, Button, ButtonParts, ButtonTemplate,
    Card, CardTemplate, Center, Checkbox, CheckboxTemplate, Chip, Column, ComponentStyle,
    ComponentVariant,
    Computed, ConstrainedBox, Container, ControlState, CounterState, CounterWidget, CtxWidget,
    Curve,
    DANGER_BACKGROUND,
    DANGER_CONTENT, DefaultButtonTemplate, DefaultCardTemplate, DefaultListTileTemplate,
    DefaultTextFieldTemplate, DefaultToggleTemplate, Divider, ExpandableTile, Expanded, Flexible,
    FlexibleFit,
    Alert, AlertSeverity, CircularProgress, DataColumn, DataTable, DataTableState, EmptyState,
    LinearProgressIndicator, ListTile, Skeleton, ListTileParts, ListTileTemplate, LayoutBuilder, NavKind,
    NavTransition,
    Navigator, Orientation, Positioned,
    AccessibilityRole, OverlayEntry, OverlayId, OverlayKind, OverlayStack, OverlayView, Padding,
    Repeat, SafeArea, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId, SemanticsNode,
    SemanticsValue, Stack, Tooltip,
    RadioGroup, RadioState, ResolvedStyle, Row, SelectableChip, Signal, SignalSource, SizeClass,
    SizedBox, Slider, SliderState, Spacer,
    StackedButtonTemplate, StateRetention, StatefulWidget, StateError, Subscription, Switch,
    SwitchTemplate, SwitchTransition,
    Dialog, DialogAction, SearchField, SegmentedControl, SegmentedOption, SegmentedState,
    Select, SelectOption, SortDirection, Toast,
    SelectState, Text, TextField, TextFieldParts,
    TextFieldState, TextFieldTemplate,
    FormValidator, ValidationTiming, max_length_validator, min_length_validator,
    required_validator, sanitize, sanitize_for_mode, sanitize_multiline,
    DiagnosticsInfo, InspectorConstraints, InspectorNode, InspectorSnapshot, InspectorTransform,
    RegionCount, RuntimeSnapshot, ScopeCount,
    StateStore,
    ToggleParts,
    VerticalScroll, ViewportInfo, VirtualList, VirtualListState, Widget, WidgetKey, Wrap,
    Tween, Interpolate, WindowInsets, component_gallery, overlay_host, overlay_host_animated,
    pick, pick_size_class, resolve_control_style, state_style, token_style, transition_pair,
    variant_style,
};
pub use widgets::Transition;
pub use state::State;
pub use typography::{
    FontFamily, FontStyle, FontWeight, FontWidth, TextAlign, TextStyle, TextWrap,
};

/// Curated application surface (Phase M01, §3): everything
/// needed to write a conventional app with one import.
/// Advanced/extensibility APIs stay in their `kairux::*`
/// modules; diagnostics stay in [`debug`].
pub mod prelude {
    pub use crate::app::{App, AppError};
    pub use crate::core::{BoxConstraints, EdgePadding, Insets, Length, OverflowPolicy};
    pub use crate::material::{MaterialApp, MaterialTheme, Scaffold};
    pub use crate::Theme;
    pub use crate::runtime::{
        AppConfig, Application, CursorKind, KeyChord, KeyCode, KeyModifiers, PointerDevice,
        PointerId, Runtime,
    };
    pub use crate::BackendPreference;
    pub use crate::ui;
    pub use crate::typography::{FontFamily, FontWeight, TextAlign, TextStyle, TextWrap};
    pub use crate::widgets::{
        Align, Breakpoints, BuildContext, Button, Card, Center, Column, Computed, Container,
        GestureDetector, GestureEvent, ScrollBar, ScrollController, ScrollMetrics, ScrollView,
        ConstrainedBox, CtxWidget, Expanded, Flexible, LayoutBuilder, Orientation, Padding,
        Positioned, Row, SafeArea, Signal, SizedBox, Spacer, Stack, StatefulWidget, Subscription,
        Text, Transform, VerticalScroll, ViewportInfo, Widget, WindowInsets, Wrap,
    };
    pub use crate::{
        ButtonId, Color, ColorA, ScrollDirection, ScrollId, ScrollPhysics, SizeClass, TransformOrigin, View,
        WidgetKey,
    };
}

/// Component/layout vocabulary (Phase M01 facade): the
/// builders a declarative tree is composed from. Pure
/// re-exports — implementations stay in `widgets`/`core`.
pub mod ui {
    pub use crate::widgets::{
        Align, Button, Card, Center, Column, Container, ConstrainedBox, CtxWidget, Expanded,
        Flexible, LayoutBuilder, Padding, Positioned, Row, SafeArea, SizedBox, Spacer, Stack,
        Text, Transform, VerticalScroll, Widget, Wrap,
    };
    pub use crate::{ButtonId, Color, ColorA, ScrollId, View, WidgetKey};
}

/// Layout contracts and containers (Phase M01 facade).
pub mod layout {
    pub use crate::core::{
        BoxConstraints, CrossAxisAlignment, EdgePadding, HorizontalAlignment, Insets, Length,
        MainAxisAlignment, OverflowPolicy, VerticalAlignment, WindowInsets,
    };
    pub use crate::widgets::{
        Align, Center, Column, ConstrainedBox, Container, Expanded, Flexible, FlexibleFit,
        LayoutBuilder, Padding, Positioned, Row, SafeArea, SizedBox, Spacer, Stack, VerticalScroll,
        VirtualList, Wrap,
    };
}

/// Theme system (Phase M01 facade). Today there is one
/// system, Material; `Theme` is its alias. Generic theme
/// traits and additional systems are M07 work.
pub mod theme {
    pub use crate::material::{
        ColorScheme, ComponentTokens, DesignTokens, ElevationTokens, MaterialApp, MaterialTheme,
        MotionTokens, OpacityTokens, Scaffold, ShapeTokens, SpacingScale, Typography,
    };
    pub use crate::Theme;
}

/// Reactive state and build context (Phase M01 facade).
pub mod reactive {
    pub use crate::widgets::{
        BuildContext, Computed, CtxWidget, Signal, SignalSource, StatefulWidget, StateStore,
        Subscription, Widget, WidgetKey,
    };
}

/// Text widget, styles and editing (Phase M01 facade).
pub mod text {
    pub use crate::editing::{EditError, TextEditingController, TextSelection};
    pub use crate::typography::{
        FontFamily, FontStyle, FontWeight, FontWidth, TextAlign, TextStyle, TextWrap,
    };
    pub use crate::widgets::{Text, TextField, TextFieldState};
}

/// Animation controllers and declarative widgets (Phase M01 facade).
pub mod animation {
    pub use crate::widgets::{
        AnimStatus, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedSize,
        AnimatedSwitcher, AnimatedTranslation, AnimationController, AnimationSpec, Curve,
        Interpolate, Repeat, SwitchTransition, Tween, transition_pair,
    };
}

/// Typed navigation and overlays (Phase M01 facade).
pub mod navigation {
    pub use crate::widgets::{
        NavKind, NavTransition, Navigator, OverlayEntry, OverlayId, OverlayKind, OverlayStack,
        OverlayView, overlay_host, overlay_host_animated,
    };
}

/// Accessibility semantics vocabulary (Phase M01 facade).
pub mod accessibility {
    pub use crate::widgets::{
        AccessibilityRole, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId,
        SemanticsNode, SemanticsValue,
    };
}

/// Debug/diagnostics surface (Phase M01 facade): layout
/// inspector types and frame diagnostics. Compiled-in
/// types only; the inspector itself draws nothing in
/// release builds (Phase 07H.2).
pub mod debug {
    pub use crate::engine::{FrameStats, GpuInfo};
    pub use crate::widgets::DiagnosticsInfo;
    pub use crate::{LayoutDebugConfig, OverflowAxis, OverflowReport};
}

// Los constructores de texto permanecen en la fachada, no en
// `core`: dependen del widget concreto `widgets::Text`, y el
// núcleo no debe depender de widgets.

/// Texto proporcional con suavizado de bordes y estilos tipográficos integrados.
pub fn typography(value: impl Into<String>, style: TextStyle, color: Color) -> View {
    widgets::Text::new(value).style(style).color(color).build()
}

/// Texto proporcional con el estilo predeterminado (14 px, Roboto regular).
pub fn text(value: impl Into<String>, color: Color) -> View {
    typography(value, TextStyle::default(), color)
}

/// Dibuja el texto con un tamaño de `14 × scale` píxeles lógicos.
/// Una escala de cero equivale a uno. El tamaño físico se aplica
/// una sola vez en el layout, según la densidad del frame.
pub fn text_scaled(value: impl Into<String>, color: Color, scale: usize) -> View {
    typography(
        value,
        TextStyle::new(14.0 * scale.max(1) as f32),
        color,
    )
}
