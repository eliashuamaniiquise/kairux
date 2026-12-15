# Kairux Public API Inventory (Phase M00)

Ground truth for M01. HEAD `e9e3f75`. Counting method: every *binding* in
`pub use …;` statements in `lib/src/lib.rs` (aliases count once, under their
root name); root-local `pub fn`s and `pub mod`s counted separately.

## 1. Crate-root facade — 188 re-export bindings

| Group | Count | Names |
|---|---|---|
| `app::launch as run_app` | 1 | `run_app` |
| `core::` | 38 | `BlendMode, BoxConstraints, Bounds, Brush, ButtonId, Color, ColorA, CrossAxisAlignment, CustomPaint, EdgePadding, FillRule, GradientStop, HorizontalAlignment, ImageFilter, LayerOptions, MainAxisAlignment, OpacityMask, OverflowPolicy, Paint, PaintSink, PaintStyle, Path, Point, Premultiplied, Rect, ScrollId, Size, StrokeCap, StrokeJoin, Transform2D, Vector, VerticalAlignment, View, button, column, row, row_or_column, vertical_scroll` |
| `editing::` | 3 | `EditError, TextEditingController, TextSelection` |
| `engine::` | 9 | `BackendPreference, Frame, GpuInfo, LayoutDebugConfig, NativeSurface, OverflowAxis, OverflowReport, PresentMode, VectorRasterMode` |
| `runtime::` | 11 | `AsyncValue, CancellationToken, CursorKind, KeyChord, KeyCode, KeyModifiers, PointerDevice, Runtime, ServiceRegistry, TaskHandle, TaskHub` |
| `widgets::` | 117 | `Align, AnimStatus, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedSize, AnimatedSwitcher, AnimatedTranslation, AnimationController, AnimationSpec, AppBar, Avatar, Badge, Breakpoints, BuildContext, Button, ButtonParts, ButtonTemplate, Card, CardTemplate, Checkbox, CheckboxTemplate, Chip, Column, ComponentStyle, ComponentVariant, Computed, ConstrainedBox, Container, ControlState, CounterState, CounterWidget, Curve, DANGER_BACKGROUND, DANGER_CONTENT, DefaultButtonTemplate, DefaultCardTemplate, DefaultListTileTemplate, DefaultTextFieldTemplate, DefaultToggleTemplate, Divider, ExpandableTile, Expanded, Flexible, FlexibleFit, LinearProgressIndicator, ListTile, ListTileParts, ListTileTemplate, LayoutBuilder, NavKind, NavTransition, Navigator, Orientation, Positioned, AccessibilityRole, OverlayEntry, OverlayId, OverlayKind, OverlayStack, OverlayView, Padding, Repeat, SafeArea, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId, SemanticsNode, SemanticsValue, Stack, Tooltip, RadioGroup, RadioState, ResolvedStyle, Row, SelectableChip, Signal, SignalSource, SizeClass, SizedBox, Slider, SliderState, Spacer, StackedButtonTemplate, StateRetention, StatefulWidget, StateError, Subscription, Switch, SwitchTemplate, SwitchTransition, TextField, TextFieldParts, TextFieldState, TextFieldTemplate, StateStore, ToggleParts, VerticalScroll, ViewportInfo, VirtualList, VirtualListState, Widget, WidgetKey, Wrap, Tween, Interpolate, WindowInsets, component_gallery, overlay_host, overlay_host_animated, pick_size_class, resolve_control_style, state_style, token_style, transition_pair, variant_style` |
| `motion::` / `state::` | 2 | `Transition`, `State` |
| `typography::` | 7 | `FontFamily, FontStyle, FontWeight, FontWidth, TextAlign, TextStyle, TextWrap` |
| **Total** | **188** | |

Plus (not in the 188): 3 root-defined functions (`typography`, `text`,
`text_scaled`); 10 unconditional `pub mod`s (`app, core, engine, runtime,
live_layout, material, typography, editing, gallery, widgets`) and 3
cfg-gated platform modules (`linux`, `macos`, `windows`).

### Notable public items NOT at root

| Path | Items |
|---|---|
| `kairux::app::` / `kairux::runtime::` | **`AppConfig`, `Application`** (needed by every app), `app::render_app`, `app::run_app` (2-arg; **not** the root `run_app`) |
| `kairux::material::` | `MaterialTheme, ColorScheme, Typography, DesignTokens, SpacingScale, ShapeTokens, ElevationTokens, OpacityTokens, MotionTokens, ComponentTokens, MaterialApp, Scaffold` |
| `kairux::widgets::` | `Text` (builder!), `Center`, `center`, `Custom`, `Focusable`, `Image`, `RgbImage`, `TOOLTIP_DELAY`, `VirtualWindow`, `visible_range`, `DiagnosticsInfo`, `PointerPhase`, `PointerSample`, `TextSnapshot`, `container()`, `sized_box()`, `expanded()`, `reveal()` |
| `kairux::runtime::` | `Event, EventOutcome, PointerButton, FocusCommand, FocusDestination, FocusError, FocusTransition, Invalidation, LifecycleState, FrameOutcome, FrameScheduler, TickOutcome` |
| `kairux::engine::` | `FrameStats` (returned by `Frame::frame_stats()`, unnameable at root) |
| `kairux::editing::` | `EditCommand, EditEvent, MultilineTextGeometry, TextGeometry, geometry_from_layout, layout_geometry, clamp_to_boundary, is_valid_offset, scalar_count, utf16_len, …` |
| `kairux::typography::` | `FontManager, FontManagerError, ManagedLayout, Font, Glyph, GlyphId, GlyphMetrics, FontParser, ParsedFont, FontMetrics, HorizontalMetrics, FontParseError, Rasterizer, RasterError, GlyphCache, CacheStats, FontId, GlyphKey, HintingKey, LayoutConfig, LayoutError, LayoutResult, TextLayout, TextLine, PositionedGlyph, Kerning, Gamma, GammaMode, Hinting*, RasterConfig, RasterQuality, Subpixel*` |
| `kairux::live_layout::` | `LiveLayout, live_region, InlineView, compile_inline, inline_changes, rust_widget_changes, scaffold_changes` + `#[macro_export] live_view!` |

Correctly hidden (`pub(crate)`): `core::{Axis, Content, Flow}`,
binding/outcome types in `widgets::state`, `semantics_id` helpers.

## 2. App entry surface

| Item | Shape | Evidence |
|---|---|---|
| `AppConfig` | Private fields; `Default` = 640×420, scale 1, light, Auto. No size/title constructor. Parsed from rc text (`title,width,height,scale,theme, font(roboto only), backend`); unknown/dup keys rejected; error strings are Spanish `io::Error`s | `runtime/mod.rs:54-192` |
| `Application` | Required: `build(&self, theme) -> View` only. Defaulted: `config`, `build_with_context`, `tick`, `wants_periodic_ticks`, `on_click`, `vector_raster_mode`, reload hooks, `live_value`, `services`, `on_back`, `take_focus_command`, lifecycle hooks | `runtime/mod.rs:195-294` |
| Launch | root `run_app(app)` = `app::launch` (`--ppm` or native host). `app::run_app(config, app)` is a different 2-arg desktop opener. `app::render_app` (preview/PPM, ephemeral store, ignores backend pref) not at root | `app.rs:26,53,69-81` |
| `Runtime::new(config, app)` / `from_application` | Builds frame/store/services before first build; LayoutBuilder two-pass; renders first frame | `runtime/mod.rs:512,811-814` |

## 3. Builder conventions (audit summary)

Three `build()` shapes coexist: pure `build(self)` (most widgets),
inherent `build(self, ctx: &mut BuildContext)` (stateful widgets —
Slider/TextField/Checkbox/Switch/…, all `Animated*`), and
`build_with_context` in two mutabilities (`Button` immutable-ctx,
`LayoutBuilder` mutable-ctx), plus `build(self, theme)` (Scaffold) and
`LiveLayout::build(&self, theme, value_fn)`. Stateful widgets do **not**
impl `Widget`, so `Column::child(slider)` does not compile today; they must
be pre-built with ctx and passed as `View` (API-13). `Focusable`/`Tooltip`/
`Animated*` claim ctx state while implementing neither trait.

`child()` means *append* on stacks (Column/Row/Stack/Wrap) and *replace*
on single-child builders (Container/SizedBox/Card/VerticalScroll) —
same name, opposite semantics (API-15). Some constructors take
`impl Widget` (Align, SafeArea, Expanded…), others `View` only (Center,
functional `container()/sized_box()/expanded()/reveal()`, Scaffold,
OverlayView) (API-16). Slot names: `label` is `Into<String>` on
Checkbox/Switch/Counter but `impl Widget` on Slider/TextField (API-17).
Modifiers: `box_modifiers!` / `stack_modifiers!` macro bodies are
hand-duplicated; Animated* hand-copy a subset (API-19); Text/Center/
Custom/Image/Tooltip/Positioned/LayoutBuilder have none or custom subsets.
Constructors: `new()` / `new(label)` / `new(child)` / `new(key, button_id)`
and identity sometimes positional, sometimes `.id(...)` optional (API-21).

## 4. Type/value inconsistencies (detail in findings.md)

Lengths: `usize` logical px in layout (`View`, `BoxConstraints`,
`EdgePadding`, modifiers) vs `f32` in `TextStyle`, `WindowInsets`,
`ViewportInfo`, `Point/Vector/Rect`, slider ranges (API-22).
Colors: opaque `Color` everywhere in widget APIs; `ColorA` only in
drop-shadow/gradients/Paint (API-24). Ids: `ButtonId` lacks `Hash`
(`ScrollId`/`OverlayId`/`SemanticsId` have it); all hand-allocated (API-25).
Bitflags are hand-rolled (`SemanticsActions`) — necessary under zero deps
(API-26). "None = intrinsic" is expressed three ways (API-27). Bool setters
vs argless opt-ins mixed (API-28).

## 5. Proposed tiering for M01 (proposal only — not implemented)

| Tier | Contents |
|---|---|
| **Prelude** (`kairux::prelude` + curated root) | `Application, AppConfig, run_app/launch, Runtime`; `View, Color`; `Column, Row, Text, Button, Container, SizedBox, Padding, SafeArea, VerticalScroll, Spacer, Expanded, Align/Center`; `MaterialTheme, Scaffold/MaterialApp`; `ButtonId, ScrollId, WidgetKey`; `Widget`; `TextStyle, FontWeight` |
| **Advanced** | BuildContext bind/state/signal/animation APIs; `StateStore`; `Signal/Computed/Subscription`; `AnimationController, Animated*, Tween, Curve`; `Navigator, Overlay*, Semantics*`; `LayoutBuilder, VirtualList, Focusable, Tooltip`; style templates; editing controller; `CustomPaint/Custom`; responsive types; `live_layout` |
| **Private/diagnostics** (leave root) | `FrameStats` internals, `GpuInfo` detail fields, `DiagnosticsInfo` detail, `LayoutDebugConfig/OverflowReport` (keep types, move tier), `component_gallery`, `CounterWidget`, whole `gallery` module, `motion::Transition`, `state::State<T>`, `render_app` |

Compatibility rule for M01 (ECO-04): old paths keep `pub use` shims for at
least one cycle; the three template mirrors (cli, web JS, examples) migrate
in the same phase.

## 6. `ui!` feasibility data (no implementation)

### Expansion targets (representative, current signatures)

| Widget | Constructor | Build call | Notable setters (types) |
|---|---|---|---|
| Column/Row | `::new()` | `.build()` | `child(impl Widget)`, `children(impl IntoIterator)`, `spacing/gap/padding(usize)`, alignments |
| Button | `::new(label)` | `.build()` / `.build_with_context(&ctx)` | `id(ButtonId)`, slots `impl Widget`, `text_color(Color)`, `enabled(bool)` — **no `on_click`** |
| Text | `::new(value)` | `.build()` | `size(f32)`, `weight(FontWeight)`, `letter_spacing(f32)`, `wrap(TextWrap)`, `align(TextAlign)`, `heading()` |
| Container/SizedBox | `::new()` | `.build()` | `width/height/size(usize)`, `child` (replace) |
| TextField | `::new(key, button_id)` | `.build(&mut ctx)` inherent | colors, `initial/placeholder(String)`, slots `impl Widget` |
| Slider | `::new(key, button_id)` | `.build(&mut ctx)` | `range/step/initial(f32)`, `label(impl Widget)` |
| VerticalScroll | `::new(ScrollId)` | `.build()` | `child` (replace) |
| SafeArea | `::new(child)` | `.build()` | side bools, `minimum(EdgePadding)` |
| Stack/Positioned | `::new()` / `::new(child)` | `.build()` | edges `usize` |
| Wrap | `::new()` | `.build()` | `spacing/gap(usize)`, alignments |
| AnimatedContainer | `::new(key)` | `.build(&mut ctx)` | `spec`, animated subset |
| LayoutBuilder | `::new(key, closure)` | `.build()` / `.build_with_context(&mut ctx)` | — |

### Type conflicts with a float-based sketch

`spacing: 12.0`-style literals fail today: spacing/padding/width/height/
rounded are `usize`; Text `size` and Slider ranges are `f32`. A macro must
define a literal coercion policy (or M03 lands `Length` first — API-22).
Colors have no `FromStr`; enums (`FontWeight`, `TextWrap`, alignments) need
bare-ident → path mapping rules.

### Callbacks and identity (the real blockers)

- No `Button::on_click` exists (UI-01). Paths: `.id(ButtonId)` →
  `Application::on_click` fallback, or `ctx.bind_button(id, key, closure)`
  which requires state **already claimed** in the same build and closures
  `'static + Send` that cannot capture `&mut App` (UI-02). A sketch
  `on_click: START` (const id) maps cleanly to app-level routing only;
  closure forms need synthesized key+state claims (UI-03).
- `Widget::build(self) -> View` has no ctx and `StatefulWidget` does not
  extend it; parents eagerly build children at insertion, so ctx cannot
  thread through nested `child()` chains. `ui!` must either emit bottom-up
  statements with ambient ctx, or M01 must change the trait convention
  (UI-04/API-13).
- `WidgetKey` docs explicitly forbid auto-derived hierarchy keys
  (order-dependent identity). Macro-synthesized path keys contradict the
  policy and break on reorder; viable contract: explicit `key:`/`id:` on
  stateful/interactive nodes, synthesis only for stateless ones (UI-05).

### Conditionals / iterations

Today plain Rust: mutable builder + `if`/`for`, or homogeneous
`.children(iter)` (single concrete `W: Widget`). A macro needs statement
forms (`if {…}`, `for x in xs {…}`, splices) expanding to ordered
accumulation into a builder variable; heterogeneous children must be
pre-built `View`s (interacts with UI-04).

### Implementation constraints (zero dependencies)

Workspace has zero external crates and no proc-macro crate. Options:
(a) std-only `proc_macro` crate with hand-written `TokenStream` parsing —
literal typing and diagnostics become the parser's problem; spans are
coarse (`compile_error!` granularity); (b) `macro_rules! ui!` like the
in-tree `live_view!` precedent — zero deps today, but property errors are
runtime panics, not compile errors. M02 must choose explicitly, with a
compile-time budget. Either way expansion targets existing builders/`View`;
no interpreted runtime language is involved.
