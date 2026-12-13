# Kairux Public API Specification (Phase M01)

Status: implemented facade as of M01 (commits `12b4714`, `2c2ddbb`,
`fb485d0`). This document is the contract M02/M03 build on; it does not
describe unimplemented features as done. Anything marked *future* is a
design decision awaiting its phase.

## 1. Access tiers

| Tier | Where | Contents |
|---|---|---|
| **Prelude** | `kairux::prelude::*` | ~50 curated names for conventional apps: launch (`App`, `AppError`, `run_app`, `Application`, `AppConfig`, `Runtime`), `View`, colors, layout vocabulary (`Column`…`Wrap`, constraints), core components (`Button`, `Text`, `Card`), state (`BuildContext`, `Signal`, `Computed`, `Widget`, `CtxWidget`, `WidgetKey`, ids), theme (`MaterialTheme`, `Theme`, `Scaffold`, `MaterialApp`), responsive (`Breakpoints`, `ViewportInfo`, `WindowInsets`, `SizeClass`), typography (`TextStyle`, `FontWeight`, `FontFamily`, `TextWrap`), habitual events (`KeyChord/KeyCode/KeyModifiers`, `PointerDevice`, `CursorKind`), `BackendPreference`, `OverflowPolicy` |
| **Main root** | `kairux::*` | The historical 188 bindings plus M01 additions (`App`, `AppError`, `Application`, `AppConfig`, `MaterialTheme`, `Theme`, `Text`, `Center`, `DiagnosticsInfo`, `FrameStats`, `CtxWidget`, `pick`, `ButtonId: Hash`). Kept for compatibility; new code should prefer `prelude` |
| **Namespaces** | `kairux::{ui, layout, theme, reactive, text, animation, navigation, accessibility, debug}` | Thin re-export facades grouping vocabulary by concern. No logic lives there |
| **Advanced** | existing module paths (`kairux::widgets::*`, `kairux::runtime::*`, `kairux::editing::*`, `kairux::typography::*`, `kairux::engine::*`) | Bindings/registries, templates/styles, `VirtualList`, `LayoutBuilder` internals, `CustomPaint`, editing controller, diagnostics detail. Reachable explicitly, not via prelude |
| **Internal** | `pub(crate)` / private modules | `Content`, `Flow`, binding/outcome types, planner internals. Not contracts |

No files were moved for this organization: namespaces are re-export
facades over the existing modules (per spec §2).

## 2. Launch contract (API-02/09/11)

One trait, one runtime, three entries onto the same path:

- `Application` (required: `build`; everything else defaulted) — unchanged.
- `AppConfig` — rc-text parsing plus programmatic builders
  (`with_theme`, `with_backend_preference`, `with_title`,
  `with_dimensions`; invalid title NULs / sizes are ignored at resolution,
  matching parser validation).
- Entries:
  - `kairux::run_app(app)` (= `app::launch`): config from the app,
    `--ppm <file>` headless export or native host. **Canonical.**
  - `App::new(app).title(..).theme(..).size(..).backend(..).run()`:
    thin adapter resolving effective config (app `config()` + overrides)
    into the same `launch_inner` path. `App::config()` exposes the
    resolution for headless composition/tests.
  - `app::run_with_config(config, app)`: explicit-config form.
    `app::run_app(config, app)` (the colliding 2-arg shape) is a
    **deprecated alias** kept one cycle (`#[deprecated]`).
- Errors: `AppError` = `io::Error` (named alias; no new error type).
- Lifecycle/backend/services/theme semantics are exactly the existing
  `Runtime` ones; `App` adds no second lifecycle. Headless rendering is
  `app::render_app` (ephemeral store, preview semantics) or `--ppm`.

## 3. Component contract (summary; ADRs in component-contract.md)

- `Widget::build(self) -> View` — pure, context-free (unchanged).
- `Widget::build_with_context(self, ctx)` — new default method delegating
  to `build()`; snapshot/constraint-aware widgets override it
  (`Button`, `LayoutBuilder`).
- `CtxWidget::build_with_context(self, &mut BuildContext)` — the
  composition entry: blanket impl for all `Widget` (delegating to the
  trait method above), explicit delegating impls for the 17 widgets with
  inherent `build(ctx)` (9 `StatefulWidget` types, `Animated*` ×6,
  `Focusable`, `Tooltip`).
- Containers: `child(impl Widget)` for pure children,
  `child_ctx(ctx, impl CtxWidget)` / `children_ctx` for context-built
  children (Column/Row/Stack/Wrap multi; Container/SizedBox/Card/
  Padding/SafeArea/VerticalScroll/Align single-child replace;
  `Center::child_ctx`, `Scaffold::new_ctx`, `Positioned::new_ctx`).
- `StatefulWidget::build(self, ctx)` remains the stateful build entry;
  its blanket `CtxWidget` impl was rejected by coherence (E0119) in favor
  of the explicit delegation macro — see ADR-001.

## 4. Composition semantics (API-15/16/17)

- Multi-child containers (`Column`, `Row`, `Stack`, `Wrap`): `child()`
  **appends**; `children()` appends a collection; ctx variants build
  immediately in call order.
- Single-child builders (`Container`, `SizedBox`, `Card`, `Padding`,
  `SafeArea`, `VerticalScroll`, `Align`): `child()`/`child_ctx()`
  **replace** (a second call discards the first; documented per type).
- Constructors accepting children take `impl Widget` (API-16 fixed for
  `Center::new`, `Scaffold::new/app_bar`, `OverlayView::new`;
  functional `sized_box(Option<View>)`/`container(View)` keep `View`
  signatures as the functional layer).
- Slot glossary (documentation convention, renames deferred to need):
  `label` = text label (String) except Slider/TextField where `label`
  is a widget slot (legacy); `title/subtitle/leading/trailing` =
  ListTile/AppBar slots; `helper/prefix/suffix` = TextField slots.
  New widgets should follow: text slots take `impl Into<String>`,
  view slots are named by position.
- `spacing()` and `gap()` are the same setter on builders; `View` now
  exposes both names too (API-06).

## 5. Identity contract (API-21/25, UI-05)

- `WidgetKey(scope, name)`: explicit, author-chosen, stable across
  rebuilds/reorders; duplicates in one build are a build error; absent
  keys are GC'd transactionally on successful builds. No memory addresses,
  no dynamic indexes, no random values, **no silently synthesized keys**
  in M01. Future `ui!` synthesis rules are constrained in §7.
- Interactive identity: `ButtonId` (now `Hash`), `ScrollId`, overlay ids,
  animation keys — hand-allocated constants by the author (no allocator
  type in M01; considered and deferred, see ADR-002).
- Stateful constructors require identity positionally
  (`new(key, button_id)`); `Button` identity is optional via
  `.id()`/`.on_click()` — a button without an id is inert (documented).

## 6. Events contract (spec §8)

One dispatch architecture (unchanged): `Runtime` dispatch → bindings or
`Application::on_click`. Two sanctioned binding paths:

1. **Const-id routing**: `.id(ButtonId)` / `.on_click(ButtonId)` →
   `Application::on_click`. This is what `ui! { on_click: START }` expands to.
2. **State bindings**: `ctx.bind_button(id, key, |state| …)` (+ pointer/
   text/key/back siblings) requiring the state already claimed in the
   same build; closures are `'static + Send` and mutate store-owned
   state (they cannot capture `&mut App`).

Future closure form (`on_click: handle_save`) requires the macro to
synthesize a key + state claim — possible only when the sketch declares
state; that synthesis is an M02 grammar decision depending on M04
(binding capture semantics), specified now so M02 does not improvise it:
**no macro magic may hide ownership**. Stale bindings cannot outlive a
build (registries are replaced atomically per applied build).

## 7. `ui!` specification (preliminary, for M02 — no parser yet)

Canonical model (preserved exactly):

```rust
ui! {
    Column {
        spacing: 12.0,
        padding: 16.0,

        Text("Bienvenido") {
            font_size: 28.0
        }

        Button("Comenzar") {
            on_click: START
        }
    }
}
```

Contracts the expansion must satisfy (decided in M01):

- **Expansion target**: existing builders and `View` only
  (`Column::new().spacing(..).child_ctx(ctx, …)` style). No runtime
  interpreter, no second tree.
- **Components with arguments**: positional constructor args map to the
  widget's `new(...)` (labelled by the macro's per-component table in M02).
- **Typed properties**: property names map to builder setters; kinds are
  length / text-size / bool / enum-ident / color / widget-slot / event.
  Literal policy **decided in M03** (layout-contract ADR-L1): bare
  numeric literals mean `Length::Fixed`; `Fill`/`Auto`/`Percent(v)` map
  directly; negative/NaN/infinite literals are macro compile errors.
  Padding/spacing literals resolve to whole logical px (macro-defined
  coercion in M02).
- **Composition**: children blocks expand to ordered `child()` /
  `child_ctx(ctx, …)` calls with the ambient `BuildContext` threaded
  explicitly (ADR-001). Heterogeneous children are pre-built `View`s.
- **Context**: expansion assumes a `ctx: &mut BuildContext` in scope
  (inside `build_with_context`); pure subtrees may use `child()`.
- **Identity**: stateful/interactive nodes require explicit `key:`/`id:`
  properties (or constructor args); the macro **must not** synthesize
  path-based keys (UI-05). Stateless nodes need none.
- **Events**: `on_click: CONST_ID` → `.id(CONST_ID)` routing (path 1).
  Closure forms require declared state in the sketch (path 2) — grammar
  to be designed in M02 with M04 dependencies (§6).
- **Custom components**: user types implementing `Widget` (pure) or
  `CtxWidget` (context) participate identically; `StatefulWidget`
  impls participate via their `CtxWidget` delegation.
- **Conditionals/iterations**: statement-level `if { … }` and
  `for x in expr { … }` blocks expanding to ordered builder accumulation;
  expression splices for values. (Grammar detail in M02.)
- **State**: sketches declare state explicitly (future grammar);
  M01 imposes no syntax, only the ownership rule above.

## 8. Themes (spec §10)

`Theme` is today an alias of `MaterialTheme` (the only implemented
system). `MaterialTheme` (tokens + templates + derivation via
`with_accent`/`with_font_scale`/`derived()`) is preserved unchanged,
including Gallery appearance. A generic `Theme` trait / multiple design
systems are **M07** work; M01 only fixes the name and the prelude surface
so M07 does not break imports again.

## 9. Conventions fixed in M01 (parser-relevant)

- Constructors: `new()` empty / `new(label)` / `new(child)` /
  `new(key, button_id)` by widget kind (documented per widget; no further
  unification in M01 — see API-21 note in migration doc).
- `enabled(bool)`/`selected(bool)`/`readonly(bool)` value setters;
  argless opt-ins (`stretch()`, `heading()`, `loose()`) mean "turn on".
- Dimensions are `Length` (M03): `View::width/height/size/min_*/max_*`
  and `Container::width/height/size` take `impl Into<Length>`;
  `SizedBox` keeps exact `usize` pixel semantics (documented exception).
- Identity setters: `.id(ButtonId)` (`.on_click(id)` alias for events).
- Modifiers are uniform via `ViewModifiers` (box/stack macros) except the
  documented hand-written subsets (Text, Animated*, — API-19 → M07).
- `ButtonId: Hash` now derived (API-25); `pick` alias restored (API-03).

## 10. Deferred to later phases (explicit non-goals of M01)

- `Length`/`Constraints`/`Insets` types and literal policy → **M03**
  (entry criterion for M02).
- `ui!` parser/expansion → **M02** (after M03 type decisions).
- Granular rebuild → **M04** (RT-22 staging in roadmap).
- Control/theme completion (`themed()` unification API-20, animated
  modifier dedup API-19, `ColorA` acceptance API-24, token units API-23)
  → **M07**.
- Legacy removal (`motion::Transition` API-30, `state::State` attribute
  deprecation API-31) → **M08** (consumers identified in migration doc).
- Ecosystem migration (templates, web mirror, ejemplos, pinning) → **M11**.
