pub mod app;
pub mod core;
pub mod engine;
pub mod runtime;
pub mod live_layout;


mod motion;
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

pub use app::launch as run_app;
pub use core::{
    BlendMode, BoxConstraints, Bounds, Brush, ButtonId, Color, ColorA, CrossAxisAlignment,
    CustomPaint, EdgePadding,
    FillRule, GradientStop, HorizontalAlignment, ImageFilter, LayerOptions, MainAxisAlignment,
    OpacityMask, OverflowPolicy, Paint, PaintSink, PaintStyle,
    Path, Point, Premultiplied, Rect, ScrollId, Size, StrokeCap, StrokeJoin, Transform2D, Vector,
    VerticalAlignment, View, button, column, row, row_or_column, vertical_scroll,
};
pub(crate) use core::{Axis, Content, Flow};
pub use editing::{EditError, TextEditingController, TextSelection};
pub use engine::{
    BackendPreference, Frame, GpuInfo, LayoutDebugConfig, NativeSurface, OverflowAxis,
    OverflowReport, PresentMode, VectorRasterMode,
};
pub use runtime::{
    AsyncValue, CancellationToken, CursorKind, KeyChord, KeyCode, KeyModifiers, PointerDevice,
    Runtime, ServiceRegistry, TaskHandle, TaskHub,
};
pub use widgets::{
    Align, AnimStatus, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedSize,
    AnimatedSwitcher, AnimatedTranslation, AnimationController, AnimationSpec, AppBar, Avatar,
    Badge, Breakpoints, BuildContext, Button, ButtonParts, ButtonTemplate,
    Card, CardTemplate, Checkbox, CheckboxTemplate, Chip, Column, ComponentStyle, ComponentVariant,
    Computed, ConstrainedBox, Container, ControlState, CounterState, CounterWidget, CtxWidget,
    Curve,
    DANGER_BACKGROUND,
    DANGER_CONTENT, DefaultButtonTemplate, DefaultCardTemplate, DefaultListTileTemplate,
    DefaultTextFieldTemplate, DefaultToggleTemplate, Divider, ExpandableTile, Expanded, Flexible,
    FlexibleFit,
    LinearProgressIndicator, ListTile, ListTileParts, ListTileTemplate, LayoutBuilder, NavKind,
    NavTransition,
    Navigator, Orientation, Positioned,
    AccessibilityRole, OverlayEntry, OverlayId, OverlayKind, OverlayStack, OverlayView, Padding,
    Repeat, SafeArea, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId, SemanticsNode,
    SemanticsValue, Stack, Tooltip,
    RadioGroup, RadioState, ResolvedStyle, Row, SelectableChip, Signal, SignalSource, SizeClass,
    SizedBox, Slider, SliderState, Spacer,
    StackedButtonTemplate, StateRetention, StatefulWidget, StateError, Subscription, Switch,
    SwitchTemplate, SwitchTransition,
    TextField, TextFieldParts, TextFieldState, TextFieldTemplate,
    StateStore,
    ToggleParts,
    VerticalScroll, ViewportInfo, VirtualList, VirtualListState, Widget, WidgetKey, Wrap,
    Tween, Interpolate, WindowInsets, component_gallery, overlay_host, overlay_host_animated,
    pick_size_class, resolve_control_style, state_style, token_style, transition_pair,
    variant_style,
};
pub use motion::Transition;
pub use state::State;
pub use typography::{
    FontFamily, FontStyle, FontWeight, FontWidth, TextAlign, TextStyle, TextWrap,
};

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
