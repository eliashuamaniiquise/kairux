//! Inventario explícito de demostraciones de la galería.
//!
//! Rust no ofrece reflexión sobre la API pública, así que la
//! cobertura se garantiza por declaración: esta lista es el
//! inventario versionado y `tests/gallery.rs` la compara con su
//! propio inventario esperado. Todo widget nuevo debe añadir su
//! entrada aquí y su demostración en la pantalla correspondiente
//! (regla permanente en `AGENTS.md`).

/// Una demostración registrada: nombre público y categoría.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalleryEntry {
    pub name: &'static str,
    pub category: &'static str,
}

macro_rules! entry {
    ($name:literal, $category:literal) => {
        GalleryEntry {
            name: $name,
            category: $category,
        }
    };
}

/// Inventario completo de widgets/componentes demostrados.
pub const GALLERY_REGISTRY: &[GalleryEntry] = &[
    // Typography
    entry!("Text", "Typography"),
    entry!("widgets::text (función)", "Typography"),
    entry!("typography (función)", "Typography"),
    entry!("FontFamily", "Typography"),
    entry!("MaterialTheme.typography", "Material"),
    // Layout
    entry!("Column", "Layout"),
    entry!("Row", "Layout"),
    entry!("Container", "Layout"),
    entry!("Center", "Layout"),
    entry!("Align", "Layout"),
    entry!("Padding", "Layout"),
    entry!("SizedBox", "Layout"),
    entry!("ConstrainedBox", "Layout"),
    entry!("Spacer", "Layout"),
    entry!("Expanded", "Layout"),
    entry!("Flexible", "Layout"),
    entry!("BoxConstraints", "Layout"),
    entry!("SafeArea", "Layout"),
    entry!("LayoutBuilder", "Layout"),
    entry!("Wrap", "Layout"),
    entry!("Stack", "Layout"),
    entry!("Positioned", "Layout"),
    entry!("EdgePadding", "Layout"),
    entry!("OverflowPolicy", "Layout"),
    entry!("LayoutDebugConfig", "Layout"),
    entry!("OverflowReport", "Layout"),
    entry!("MainAxisAlignment", "Layout"),
    entry!("CrossAxisAlignment", "Layout"),
    entry!("column/row (funciones)", "Layout"),
    entry!("sized_box/container/expanded (funciones)", "Layout"),
    entry!("center (función)", "Layout"),
    // Basic Components
    entry!("Image", "Basic Components"),
    entry!("Card", "Basic Components"),
    entry!("AppBar", "Basic Components"),
    entry!("ListTile", "Basic Components"),
    entry!("Divider", "Basic Components"),
    entry!("Chip", "Basic Components"),
    entry!("Badge", "Basic Components"),
    entry!("Avatar", "Basic Components"),
    entry!("LinearProgressIndicator", "Basic Components"),
    // Interactive
    entry!("Button", "Interactive Widgets"),
    entry!("button (función)", "Interactive Widgets"),
    entry!("State (app)", "Interactive Widgets"),
    entry!("Checkbox", "Interactive Widgets"),
    entry!("Switch", "Interactive Widgets"),
    entry!("RadioGroup", "Interactive Widgets"),
    entry!("SelectableChip", "Interactive Widgets"),
    entry!("ExpandableTile", "Interactive Widgets"),
    entry!("Slider", "Interactive Widgets"),
    // Scrolling
    entry!("VerticalScroll", "Scrolling"),
    entry!("vertical_scroll (función)", "Scrolling"),
    entry!("VirtualList", "Lists & Virtualization"),
    entry!("Focusable", "Focus & Input"),
    entry!("TextEditingController", "Focus & Input"),
    entry!("TextSelection", "Focus & Input"),
    entry!("TextField", "Focus & Input"),
    entry!("FocusManager (Runtime)", "Focus & Input"),
    entry!("InputConnection (Android IME)", "Focus & Input"),
    // State & Identity
    entry!("CounterWidget", "State & Identity"),
    entry!("StatefulWidget", "State & Identity"),
    entry!("WidgetKey", "State & Identity"),
    entry!("BuildContext", "State & Identity"),
    // Animation
    entry!("Transition", "Animation"),
    entry!("Reveal", "Animation"),
    entry!("reveal (función)", "Animation"),
    // Declarative animations (Phase 07F)
    entry!("AnimationController", "Animation"),
    entry!("AnimationSpec", "Animation"),
    entry!("Curve", "Animation"),
    entry!("Tween", "Animation"),
    entry!("Interpolate", "Animation"),
    entry!("AnimatedContainer", "Animation"),
    entry!("AnimatedOpacity", "Animation"),
    entry!("AnimatedSize", "Animation"),
    entry!("AnimatedPadding", "Animation"),
    entry!("AnimatedTranslation", "Animation"),
    entry!("AnimatedSwitcher", "Animation"),
    entry!("transition_pair", "Animation"),
    entry!("overlay_host_animated", "Animation"),
    entry!("NavTransition", "Animation"),
    // Engine Diagnostics
    entry!("DiagnosticsInfo", "Engine Diagnostics"),
    entry!("Graphics Diagnostics", "Engine Diagnostics"),
    // Vector Graphics
    entry!("Circle", "Vector Graphics"),
    entry!("Ellipse", "Vector Graphics"),
    entry!("RoundedRect", "Vector Graphics"),
    entry!("Path", "Vector Graphics"),
    entry!("Bézier", "Vector Graphics"),
    entry!("Transform2D", "Vector Graphics"),
    entry!("Alpha Blending", "Vector Graphics"),
    entry!("Linear Gradient", "Vector Graphics"),
    entry!("Clipping", "Vector Graphics"),
    entry!("Alpha Composition", "Vector Graphics"),
    entry!("Translucent Stroke", "Vector Graphics"),
    entry!("Stroke Caps", "Vector Graphics"),
    entry!("Stroke Joins", "Vector Graphics"),
    entry!("Miter Limit", "Vector Graphics"),
    entry!("Radial Gradient", "Vector Graphics"),
    entry!("Multi-Stop Gradient", "Vector Graphics"),
    entry!("Rotated Clipping", "Vector Graphics"),
    // Layers & Effects (Phase 04)
    entry!("Group Opacity", "Layers & Effects"),
    entry!("Nested Layers", "Layers & Effects"),
    entry!("Blend Modes", "Layers & Effects"),
    entry!("Gaussian Blur", "Layers & Effects"),
    entry!("Drop Shadows", "Layers & Effects"),
    entry!("Vector Shadows", "Layers & Effects"),
    entry!("Gradient Mask", "Layers & Effects"),
    entry!("Path Mask", "Layers & Effects"),
    entry!("Backdrop Blur", "Layers & Effects"),
    entry!("Translucent Card UI", "Layers & Effects"),
    // Performance Lab (06A)
    entry!("Performance Lab (scenarios)", "Performance Lab"),
    entry!("Performance overlay (metrics)", "Performance Lab"),
    entry!("Frame history sparkline", "Performance Lab"),
    entry!(
        "Frame history percentiles (DiagnosticsInfo)",
        "Performance Lab"
    ),
    entry!("Profiling export (Runtime JSON/CSV)", "Performance Lab"),
    // Material
    entry!("MaterialApp", "Material"),
    entry!("Scaffold", "Material"),
    entry!("MaterialTheme::card", "Material"),
    entry!("MaterialTheme::badge", "Material"),
    entry!("MaterialTheme::primary_progress", "Material"),
    entry!("MaterialTheme::filled_tonal_button", "Material"),
    entry!("surface (MaterialTheme)", "Material"),
    // Styles & Templates (Phase 07B)
    entry!("ComponentStyle", "Styles & Templates"),
    entry!("ComponentVariant", "Styles & Templates"),
    entry!("ControlState", "Styles & Templates"),
    entry!("ResolvedStyle", "Styles & Templates"),
    entry!("variant_style", "Styles & Templates"),
    entry!("state_style", "Styles & Templates"),
    entry!("resolve_control_style", "Styles & Templates"),
    entry!("ButtonTemplate", "Styles & Templates"),
    entry!("CardTemplate", "Styles & Templates"),
    entry!("ListTileTemplate", "Styles & Templates"),
    entry!("CheckboxTemplate", "Styles & Templates"),
    entry!("SwitchTemplate", "Styles & Templates"),
    entry!("TextFieldTemplate", "Styles & Templates"),
    entry!("BuildContext.theme", "Styles & Templates"),
    entry!("BuildContext.with_theme", "Styles & Templates"),
    // Responsive & Adaptive (Phase 07C)
    entry!("Breakpoints", "Responsive & Adaptive"),
    entry!("SizeClass", "Responsive & Adaptive"),
    entry!("ViewportInfo", "Responsive & Adaptive"),
    entry!("Orientation", "Responsive & Adaptive"),
    entry!("WindowInsets", "Responsive & Adaptive"),
    entry!("BuildContext.viewport", "Responsive & Adaptive"),
    entry!("Runtime.set_window_insets", "Responsive & Adaptive"),
    entry!("pick_size_class", "Responsive & Adaptive"),
    // Navigation & Overlays (Phase 07D)
    entry!("Navigator", "Navigation & Overlays"),
    entry!("OverlayStack", "Navigation & Overlays"),
    entry!("OverlayKind", "Navigation & Overlays"),
    entry!("OverlayView", "Navigation & Overlays"),
    entry!("overlay_host", "Navigation & Overlays"),
    entry!("BuildContext.bind_back", "Navigation & Overlays"),
    entry!("Event::BackRequested", "Navigation & Overlays"),
    entry!("Application.on_back", "Navigation & Overlays"),
    // Reactive State & Services (Phase 07E)
    entry!("Signal", "Reactive State & Services"),
    entry!("Computed", "Reactive State & Services"),
    entry!("Subscription", "Reactive State & Services"),
    entry!("BuildContext.signal", "Reactive State & Services"),
    entry!("BuildContext.observe", "Reactive State & Services"),
    entry!("TaskHub spawn", "Reactive State & Services"),
    entry!("AsyncValue", "Reactive State & Services"),
    entry!("ServiceRegistry", "Reactive State & Services"),
    entry!("BuildContext.service", "Reactive State & Services"),
    // Accessibility & Interaction (Phase 07G)
    entry!("Hover tracking", "Accessibility & Interaction"),
    entry!("PointerEnter/Leave", "Accessibility & Interaction"),
    entry!("CursorKind", "Accessibility & Interaction"),
    entry!("KeyChord + bind_key", "Accessibility & Interaction"),
    entry!("SemanticsNode tree", "Accessibility & Interaction"),
    entry!("AccessibilityRole", "Accessibility & Interaction"),
    entry!("perform_semantics_action", "Accessibility & Interaction"),
    entry!("Tooltip", "Accessibility & Interaction"),
    entry!("Reduced motion", "Accessibility & Interaction"),
    entry!("Button.build_with_context", "Accessibility & Interaction"),
    // Forms & Input (M07.3)
    entry!("Select", "Forms & Input"),
    entry!("SearchField", "Forms & Input"),
    entry!("SegmentedControl", "Forms & Input"),
    // Overlays & Data (M07.4)
    entry!("Dialog", "Overlays & Data"),
    entry!("Toast", "Overlays & Data"),
    entry!("DataTable", "Overlays & Data"),
    entry!("EmptyState", "Overlays & Data"),
    entry!("Alert", "Overlays & Data"),
    entry!("Skeleton", "Overlays & Data"),
    entry!("CircularProgress", "Overlays & Data"),
];

/// Número de demostraciones registradas.
pub fn registry_len() -> usize {
    GALLERY_REGISTRY.len()
}

/// Cuántas demostraciones hay en una categoría.
pub fn registry_count_in(category: &str) -> usize {
    GALLERY_REGISTRY
        .iter()
        .filter(|entry| entry.category == category)
        .count()
}
