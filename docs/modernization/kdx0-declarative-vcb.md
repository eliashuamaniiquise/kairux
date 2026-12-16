# KDX.0 — Declarative VCB Architecture Research

Status: research complete (2026-12-16). No new public API is
implemented by this document. Prototypes cited were built and
executed in an isolated crate against the local tree; they are
evidence, not shipped code.

Baseline: framework `d519c54` on public main (0.0.3 candidate
source `c9de31d`, SDK pin `31c1440` until publication).

## 1. Current API inventory (KDX.0A)

Authorities (all in `lib/src` unless noted):

- `Application` trait (runtime/mod.rs:273): required
  `build(&self, theme) -> View`; optional `build_with_context`
  (default delegates), `tick`, `wants_periodic_ticks`, `config`,
  event hooks. App owns no state itself; state lives in the
  single `StateStore`.
- `App<A>` (app.rs): fluent launch adapter over `launch`
  (`run_app`); title/theme/dimensions/backend overrides.
- `Runtime` (runtime/mod.rs): owns Frame (backend), StateStore,
  TaskHub, pending invalidation (Paint/Rebuild merge), build
  passes with claim/apply/rollback semantics
  (reactive-runtime-contract.md).
- `View` (core/view.rs): retained tree node with
  `Content::{Widget, Image, ...}`; `Widget::build` /
  `CtxWidget::build_with_context` (widgets/mod.rs:42/92, blanket
  impl routing pure widgets). `WidgetKey` (core/view.rs:51):
  `(scope, name)` strings; `root(name)` scopeless.
- `StatefulWidget` (widgets/state.rs:975): associated `State`,
  explicit `key()`, `initial_state()`, `build(ctx)`.
- `BuildContext` (widgets/state.rs:986): per-pass claim API —
  `state<S: 'static>(key, init) -> &mut S` (no Clone bound),
  `signal<T: Clone+PartialEq+Send+Sync>(key, init) -> Signal<T>`,
  `observe`/`observe_computed` (per-applied-build subscriptions),
  scoped identity (`with_component`, `local_key`), callbacks
  (`register_callback`), bindings (`bind_button`, `bind_text`),
  `signal_subscriptions` replaced per applied build.
- `Signal<T>` (widgets/reactive.rs:118): cloneable Arc handle;
  `get` needs `T: Clone`; `set` returns changed flag and merges
  invalidation (coalesced; root rebuild with incremental layout
  cache reuse — no granular per-widget rebuild in the current
  runtime). `update(closure)` runs under the cell lock with
  reentrancy guard (debug). `subscribe` returns a `Subscription`
  that unsubscribes on drop.
- `Computed<T>` (reactive.rs:315): pull-based memo over a fixed
  dependency list (`Vec<Arc<dyn SignalSource>>`); cycles are
  unconstructible (bottom-up). `from_signal` convenience exists.
- `Navigator<S>` (widgets/navigation.rs:69): typed stack over the
  same store; Back ordering owned by the dispatcher.
- `TaskHub` (runtime/async_task.rs:215): `spawn`/`spawn_into`
  (completion into `Signal<AsyncValue<T>>`), cancellation tokens.
- `Theme`/`MaterialTheme` (material): theme is a build-time
  snapshot threaded through `build(theme)`; components read it
  via ctx/theme parameter, not globals.
- `Scaffold` (material/scaffold.rs:28): builder returned by
  `.build(theme)`; opt-in root layout (not auto-applied).
- `live_layout` (hot reload): layout patching channel used by
  `run`; source recompilation is a new process/build (no
  arbitrary Rust hot swap exists).

Controller reality today: **no unified controller abstraction**.
Business logic lives in (a) Application structs with captured
signals, (b) StatefulWidget state structs, (c) service objects in
`ServiceRegistry` (`Arc<T>`), (d) Gallery demo structs mixing all
three. This fragmentation is the DX problem KDX must solve
without adding a second state authority.

Lifecycle facts that constrain design: claims are validated per
pass; failed builds roll back staged claims but **cannot undo**
arbitrary mutations, signal writes, or effects (contract, §claim
apply release). Callback handlers are `FnMut + Send + 'static`
owned captures; panics propagate. Subscriptions live exactly one
applied build unless held explicitly.

## 2. Declarative macro audit (KDX.0B)

`kairux-macros` (2159 lines: parser 648 + expand 956 + registry
428 + ast 65): std-only, hand-written tokenizer over
`proc_macro` token trees (no syn/quote). Grammar
(declarative-ui-spec.md):

```text
Ui       := [CtxExpr ';'] Root
Root     := Node | If
Node     := Path ['(' Args ')'] ['{' Body '}']
Body     := (Prop | Child)*
Prop     := snake_ident ':' Expr (',' | lookahead-end)
Child    := Node | 'if' Expr Block ['else' (Block | If)]
          | 'for' Pattern 'in' Expr Block
```

Expansion: registry-known components get typed builder calls;
unknown PascalCase names expand generically (`Name::new(args)`
+ setters + `child`/`child_ctx` + build); lowercase paths call
the function directly (components-as-functions already work).
Contextual form reborrows `&mut *ctx_expr` per sequential use;
children bind to block-local `View`s first (claim order = source
order, no double build). Diagnostics aggregate into one
`compile_error!` with spans preserved.

Measured expansion shape (prototype `-Zunpretty=expanded`):
`__ui_builder` temp + fully-qualified
`::kairux::CtxWidget::build_with_context(builder, &mut *ctx)`
(E0034 disambiguation). No per-node heap beyond the builder
pattern the widgets themselves use; state claims happen in
widget `build_with_context`, not in generated code.

Gaps confirmed by execution:

1. **Callback sites collide on reuse.** Span-derived site
   strings are identical when one component function is used
   N times → runtime error "button … registered by two
   components or reserved for callbacks" (prototype P1 first
   run). Explicit per-instance sites (`Button::callback(ctx,
   "inc-{i}", …)`) are today's boilerplate.
2. **No identity synthesis.** Stateful/registered components
   require explicit `(key, id)` (ADR-002); `for` never
   establishes identity. Three counters need three manual
   key sets.
3. **No interpolation.** `Text("Clicks: {c.count}")` is a
   literal today; users must `format!` with an observed
   local (extra statement + variable).
4. **No dotted-action form.** `on_click: c.increment` is
   parsed as a ButtonId expression today and fails typing;
   closures capturing clones are the only form besides consts.

The macro architecture (tokenizer + registry + generic
fallback) extends cleanly to all four gaps without a rewrite:
they are parser/registry-level concerns with existing spans.

## 3. External research matrix (KDX.0C)

Official docs consulted (living documents, accessed 2026-12-16;
no pinned revisions — principles only, nothing copied):

| Framework | Declaration | State owner | Observation | Identity | Lesson for Kairux |
|---|---|---|---|---|---|
| Flutter | `StatelessWidget`/`StatefulWidget` classes, build() | State object per element | `setState` marks element dirty (subtree-scoped) | Widget key (ValueKey) explicit or type+position | Subtree invalidation is the gold standard we approximate with retained regions; keys must be explicit for lists |
| SwiftUI | `View` structs, property wrappers | `@State` (view-owned), `@StateObject`/`@Observable` (reference model) | Observation framework tracks property access | View identity structural | `@Observable` macro-generated accessors ≈ our derive option; ownership wrapper must be explicit (State vs Observed) |
| Compose | `@Composable` functions | `remember` slot table; state hoisting encouraged | Snapshot reads subscribe the caller | `remember` by call position (+`key()`) | Position-based identity works until structure changes — same tradeoff as ordinal keys; hoisting = controllers as parameters |
| React | function components + hooks | `useState` per fiber | Re-render whole component tree (no fine grain) | `key` prop on lists | Simplicity of mental model vs cost; Kairux already has finer subscriptions |
| SolidJS | components run once; DOM effects | Signals store | Fine-grained: effects subscribe per-read | `keyed`/`For` by index or key | Subscription-per-read is exactly our `observe`; proves the model scales |
| Svelte | compiled components | `$state` runes | Compiler-provenance tracking | each-block keys | Compile-time provenance (macro) beats runtime tracking when available |
| Slint | declarative `.slint` DSL | properties (in/out/in-out) | two-way `bind` syntax | element names | A dedicated DSL needs its own compiler/tooling — rejected for Kairux (Rust-native macro instead) |
| GPUI (Zed) | imperative builder views | entities with subscriptions | notify-based | entity ids | Rust-native precedent: entities + subscriptions + imperative build; validates our direction |
| Makepad | DSL views + widgets | state in widgets | — | — | DSL power vs tooling cost |
| Qt QML | declarative objects | Q_PROPERTY bindings | notify signals | object names/ids | Two-way property binding syntax reference; C++ toolchain cost not applicable |

Cross-cutting principles adopted: hoisted controller state as
parameters (Compose), explicit ownership wrappers (SwiftUI),
read-subscription (Solid), structural identity + explicit keys
for dynamic lists (Flutter/React), compile-time transformation
over runtime interpreters (Svelte/Slint lesson, inversely:
stay in Rust).

## 4. Rust feasibility (KDX.0D/E evidence)

Prototype crate (isolated, path-dep on this tree) results:

- **Signal-field controller compiles and runs**: a `Counter`
  struct holding `Signal<u32>` fields, claimed once via
  `ctx.state::<Counter>(key, …)` (whole struct = one store
  entry, no per-field keys), methods `increment(&self)` via
  `Signal::update`, cloned cheaply into callbacks. Three
  independent instances increment independently through real
  pointer routing (`three_independent_counters…` PASS).
- **Plain-field controller cannot work**: `#[state] count: u32`
  with `self.count += 1` in actions is unreachable — claimed
  state is `&mut` only during build; callbacks need owned
  `FnMut + Send + 'static` captures. Prototype compile-fail
  captured (disconnected clone). Attribute macros also
  **cannot see sibling `impl` blocks** — mutation detection
  for plain fields is impossible without rewriting user impls,
  which proc macros must not do.
- **`Signal` has no `Default`**: manual `Default` impls or
  `Signal::new(T::default())` initializers are required
  (derive(Default) on controllers fails — demonstrated).
- **Span-derived callback sites collide** on component reuse
  (demonstrated runtime error above) → auto-identity must
  incorporate a per-instance discriminator (explicit key or
  build-pass ordinal), never span alone.
- Micro-perf (release, this machine, medians): signal
  update+get 34.6 ns; claim+observe cycle 149.5 ns; plain
  state claim 124.3 ns; signal clone 19.5 ns. Generated
  Signal-field access is the same cost class as today's
  manual pattern (no new runtime machinery).

## 5. Decisions (canonical target)

1. **`ui!` remains the canonical entry.** Two forms stay;
   `#[view]`/`#[component]` attribute macros are **not**
   needed: lowercase functions are already components via
   generic expansion, and PascalCase types via registry.
   One concept, two spellings by shape. (REJECTED: separate
   annotations.)
2. **Controller representation: Signal-fields (Alternative B)**
   as the primary model — a plain Rust struct whose reactive
   fields are `Signal<T>`, claimed as ONE `ctx.state` entry.
   - `#[state]` plain-field reactivity: **REJECTED**
     (infeasible without rewriting impls; unsafe workarounds
     rejected).
   - Transaction/whole-controller compare (A/E): fallback
     for non-Signal state via `ctx.state` + explicit
     invalidation; no PartialEq requirement imposed.
   - Generated accessors (C) only as optional derive sugar
     (claim fn), never as the storage model.
   - Handles borrowing the store (D): **REJECTED** (lifetime
     and reentrancy hazards; Signal handles already are the
     safe capability).
3. **Mutation contract:** actions mutate via `Signal::set/
   update` (interior, thread-safe, versioned). No-change
   writes are suppressed by `PartialEq` in `set` (existing
   signal semantics); multiple field writes in one action
   coalesce into the existing pending-invalidation merge
   (one rebuild). Panics in actions propagate like today's
   callbacks (no transactional undo — documented).
   Bounds: `Signal<T>` storage itself needs no bounds;
   `ctx.signal` claiming requires `T: Clone+PartialEq+Send+
   Sync` (existing). Non-Clone state stays in plain
   `ctx.state` entries (whole-controller invalidation).
4. **Identity:** explicit `key:`/`id:` wins. Otherwise the
   macro+runtime derive `(parent scope, component type,
   ordinal among same-type siblings in this parent, build
   pass)` — runtime-assigned during the pass (macro emits a
   scoped claim through ctx helpers), never span/address/
   random. Duplicate explicit keys = existing diagnosable
   DuplicateKey. Reordering without keys migrates state by
   position (documented); keyed collections (`key:` in
   `for`) are stable. Source edits effect: ordinal shifts
   only within the edited parent (documented hot-reload
   limitation; explicit keys survive).
5. **Bindings:** one-way reads are ordinary expressions
   evaluated at build (`ctx.observe` inside interpolation
   or `text:` props); two-way = existing `bind_text`/
   `bind_button` channels driven by controller methods;
   **actions are deferred**: dotted paths `c.method` /
   `c.method(args)` in `on_click:`/`callback:` expand to
   closures capturing a clone of the receiver at build —
   never evaluated during construction. Bare paths keep
   today's ButtonId meaning (back-compat); closures keep
   working unchanged (advanced escape hatch).
6. **Interpolation (restricted):** inside a string literal in
   `ui!`, `{path}` where path is a dotted ident chain over a
   `Signal` field expands to `ctx.observe(&path)` in a
   `format!`-equivalent; other expressions stay literal or
   error with a span diagnostic. No expression language:
   braces escape as `{{`/`}}` (format! rules), Unicode
   passes through. Plain values must be formatted by the
   user today (documented).
7. **Components:** functions (lowercase) are the canonical
   reusable unit; typed props = fn parameters (borrowed
   `&str`/`&T` where the call site allows, owned otherwise);
   children via existing child slots; generics are just Rust
   generics on the function. No controller required.
8. **Control flow:** existing `if`/`for` stay; add optional
   `key:` on `for` bodies (wired to identity derivation);
   virtual lists remain the registered `VirtualList`
   contract (macro does not duplicate virtualization).
9. **Derived values:** plain methods called during build by
   default (root-rebuild model makes memoization optional);
   `Computed::new(deps, closure)` claimed via ctx when the
   derivation is expensive. `#[computed]` on methods:
   **REJECTED** (impl blocks invisible to macros). Cycles
   impossible by construction (deps fixed at `Computed::new`).
10. **Entry point:** keep `App::new(...)`; add a generated
    root adapter only as sugar: `App::view(|ctx| …)`-style
    closure adapter implementing `Application` internally
    (no new trait). Scaffold stays opt-in (never auto-added).
11. **Navigation/services:** existing `Navigator` + typed
    `ServiceRegistry` only; controller scope = the key the
    controller is claimed under (app/route/component scope
    is expressed by key choice, not a new locator).
12. **Async actions:** initial support = existing `TaskHub`
    `spawn_into(signal)` (completion writes a Signal; no
    controller borrow crosses await points). Cancellation via
    existing tokens. No async runtime added.

## 6. Ergonomic baseline (measured on prototypes)

Counter today (manual): Application impl + build_with_context
boilerplate, per-counter WidgetKey, Signal claim, observe
local, format!, two closures with explicit callback sites =
~55 nonblank lines, 6 framework concepts (Application,
BuildContext, WidgetKey, Signal, observe, callback site).
Target form (Signal-field controller + plain fn component +
ui!): ~30 lines, 3 concepts (controller struct, ui!, App).
Estimated reduction ≈ 40–45% on the counter; full 10-app
matrix is KDX.10 acceptance work (target ≥40% repetitive
framework code, §28 of directive — design target, not yet a
measured claim across all references).

## 7. Performance baseline

Same release build/machine: signal update+get 34.6 ns;
claim+observe cycle 149.5 ns; plain claim 124.3 ns; signal
clone 19.5 ns. Macro expansion adds no runtime layer (builder
pattern identical to hand-written). Compile-time: ui! is
token-stream based (no syn); expansion cost is linear in
node count (existing benches unchanged).

## 8. Roadmap KDX.1–10 (dependencies ordered)

1. **KDX.1 Minimal entry**: `App::view` closure adapter +
   controller claim helper (`ctx.state` pattern documented
   as `Controller::claim`-style free fn in prelude docs).
   No macro changes. Acceptance: counter vertical slice in
   Gallery with ≤30 lines.
2. **KDX.2 Components**: lowercase-fn components in registry
   docs + typed prop examples; generic component fixtures.
3. **KDX.3 Identity**: macro+ctx ordinal derivation for
   stateful/custom nodes (opt-in per node), explicit-key
   precedence, duplicate diagnostics. Depends: KDX.1.
4. **KDX.4 Reactive fields/bindings**: Signal-field
   controller pattern formalized (docs + derive-lite
   `claim` generation optional), interpolation transform
   in ui! strings. Depends: KDX.3 (observe sites need
   identity), KDX.2.
5. **KDX.5 Actions**: dotted-action expansion in on_click/
   callback props; argument capture rules; stale-instance
   rejection via existing incarnation semantics.
6. **KDX.6 Property/style ergonomics**: registry additions
   (Fill/Auto/Percent already exist for Length; audit
   remaining widgets), checked constructors, diagnostics.
7. **KDX.7 Control flow**: `key:` on `for`, optional-child
   patterns; VirtualList unchanged.
8. **KDX.8 Navigation/services/async**: scope recipes over
   Navigator + TaskHub; no new router.
9. **KDX.9 Diagnostics/tooling**: macro error spans audit,
   rust-analyzer expansion guidance, hot-reload identity
   limits documented; no LSP in this milestone.
10. **KDX.10 Acceptance**: 10 reference apps (Hello, Counter,
    3×Counter, Login, Searchable list, ProductCard,
    Dashboard, Navigation, Messaging list, Spatial
    viewport design), ≥40% boilerplate reduction measured,
    Gallery native rendering of the slice.

## 9. Rejected alternatives (recorded)

- Plain-field `#[state]` reactivity (infeasible, §4).
- `#[computed]` method attribute (impls invisible).
- Separate `#[view]`/`#[component]` attributes (one concept
  suffices; function components already exist).
- Global service-locator controller ownership.
- Dedicated DSL (Slint-style) — tooling cost, splits Rust tooling.
- React-hooks/Flutter-class emulation — conflicts with the
  one-store, root-rebuild-with-cache architecture.
- Unrestricted string-interpolation interpreter.

## 10. Classification of proposed features

- Signal-field controllers: DEMONSTRATED (prototype runtime).
- Auto-identity (ordinal-scoped): FEASIBLE WITH CONDITIONS
  (needs ctx ordinal tracking + macro emission; reorder
  semantics documented).
- Dotted actions: FEASIBLE WITH CONDITIONS (token-shape rule;
  ButtonId back-compat preserved by path shape).
- Restricted interpolation over Signal paths: FEASIBLE WITH
  CONDITIONS (macro can only rewrite ident-chain holes;
  type errors surface from rustc).
- `#[derive(Controller)]` claim generation: FEASIBLE
  (plain derive transforming struct only).
- App::view closure adapter: DEMONSTRATED pattern exists
  (Application is a trait; adapter is trivial).
- Full keyed collections/virtualization integration:
  REQUIRES FURTHER RESEARCH (KDX.7).
- LSP/server: DEFERRED (KDX.9 evaluates need).
- Plain-field reactivity, #[computed] methods, global
  locator, DSL: REJECTED with reasons above.
