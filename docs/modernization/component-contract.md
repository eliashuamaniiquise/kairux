# Component Contract — Architecture Decision Records (M01 and M04.2)

ADR-006 and ADR-007 extend ADR-002 and supersede the proposed closure
synthesis in ADR-004. ADR-008 adds retained boundaries for M04.3.
ADR-009 bounds TaskHub delivery for M04.4. The earlier records
describe the M01 decisions.

## ADR-001: One composition contract via `CtxWidget` + `child_ctx` (API-13/UI-04)

**Context.** Three build shapes coexisted: pure `Widget::build(self)`,
inherent `build(self, ctx)` on stateful widgets (which therefore could not
be passed to `Column::child(...)` at all and had to be manually pre-built
with ctx at every composition site), and two different
`build_with_context` signatures (`Button`: `&BuildContext` immutable;
`LayoutBuilder`: `&mut BuildContext`). `StatefulWidget::build(self, ctx)`
existed as a trait but most stateful widgets use inherent builds and claim
state directly.

**Decision.**

- `Widget` gains a defaulted `build_with_context(&mut BuildContext)`
  delegating to `build()`. Widgets needing build-time snapshots override
  it (`Button`: immutable-snapshot inherent build; `LayoutBuilder`:
  constraint-aware inherent build).
- New trait `CtxWidget::build_with_context(&mut ctx)` is the composition
  entry containers consume. Blanket impl for all `T: Widget` (delegates to
  the trait method above, so overrides win); explicit delegating impls for
  the 17 widgets with inherent `build(ctx)` (macro-generated one-liners
  in `widgets/mod.rs`).
- Containers accept pure children via `child(...)` and context-built
  children via `child_ctx(ctx, ...)` / `children_ctx(...)`. The context is
  threaded explicitly at the insertion point, inside any
  `build_with_context` body — exactly where the old manual pattern
  required it, but without pre-building into variables.

**Alternatives considered and rejected.**

1. *Dual blankets* (`T: Widget` and `T: StatefulWidget` both →
   `CtxWidget`): rejected by the compiler (E0119) — a type could implement
   both traits, so the impls overlap in coherence checking even though no
   current type does. Verified empirically during M01.
2. *Deferred child thunks* (store `Box<dyn FnOnce(&mut BuildContext) -> View>`
   for stateful children, resolved by the Runtime after the app build):
   rejected — `FnOnce` breaks `View: Clone` (would force `Arc` per deferred
   node), direct `Frame::render` trees without a Runtime could not resolve
   thunks, and resolution order vs. bindings/state claims becomes a second
   hidden build pass. The explicit-threading design needs none of that.
3. *Sealing `Widget`*: rejected — user components implement `Widget`
   today; sealing would break extensibility for a coherence technicality
   that the manual-impl list already solves.
4. *Changing `Widget::build` to take ctx*: rejected — every pure widget
   and user component would churn for zero semantic gain; the defaulted
   method achieves the same dispatch statically.

**Cost.** Zero per-widget allocation/erasure added: `child_ctx` calls the
same inherent/trait build the manual pattern called, at the same moment,
in the same order. Verified by the interaction contract tests (drag,
identity across rebuilds, duplicate-key rejection identical to before).

**Consequences.** `ui!` expansion (M02) emits `child_ctx(ctx, …)` calls
with the ambient context — no trait change needed later. New stateful
widgets must add one delegating `CtxWidget` impl (documented pattern);
forgetting it is a compile error at the `child_ctx` call site, not a
runtime surprise.

## ADR-002: Identity stays explicit; no synthesized keys (API-21/UI-05)

**Context.** `WidgetKey` docs already forbid auto-derived hierarchy
(order-dependent identity). The audit asked M01 to define rules for
explicit vs synthesized keys for the future macro.

**Decision.** Keys remain author-chosen `(scope, name)` pairs, claimed
transactionally per build (`StateStore` GC unchanged). Stateful
constructors require them positionally; `Button` identity is an explicit
setter (`.id()`/`.on_click()`). No key synthesis anywhere in M01, and the
`ui!` grammar contract (public-api-spec §7) **requires** explicit
`key:`/`id:` on stateful/interactive nodes, reserving synthesis (if ever)
for stateless nodes only. Memory addresses and sibling indexes are
forbidden as persistent identity (existing `WidgetKey` documentation is
now in `core`, translated, semantics unchanged).

**Alternatives.** Path-based synthesized keys (rejected: reorder/insert
breaks state identity, contradicts the documented policy, and cannot name
`ButtonId`/`ScrollId` without an allocator — deferred with API-25's
allocator question to M02/M04). A global id allocator type was considered
and deferred: hand-allocated constants are the documented pattern in every
example/test today; an allocator is additive whenever M04's granular
rebuild needs incarnation generations (RT-22 blocker 5).

## ADR-003: One launch path, `App` as thin adapter (API-02/09/11)

**Context.** Root `run_app` (= `app::launch`, 1-arg) collided with
`app::run_app(config, app)` (2-arg); `Application`/`AppConfig` were not
root-exported; the spec's target shape was
`App::new(Home).title(..).theme(..).run()`.

**Decision.** Canonical entry stays `launch`/`run_app` (config from the
app, `--ppm` support). The 2-arg form becomes `app::run_with_config`;
`app::run_app` remains as a `#[deprecated]` alias one cycle. `App<A>` is a
pure adapter: it stores the existing `Application` plus overrides and
resolves an `AppConfig` (existing `config()` + `with_*` builders, two of
which are new: `with_title`, `with_dimensions`) into the same
`launch_inner` path. No new trait, no second runtime, no lifecycle change.
`AppError` is a named alias of `io::Error` so signatures read as the spec
sketch without inventing an error taxonomy prematurely.

**Alternatives.** Replacing `Application` with an `App` trait (rejected:
duplicates the contract and breaks every app for zero capability gain).
Making `App::run` the *only* entry (rejected: `Runtime::new` headless and
host-driven flows are legitimate embeds; deprecation path above keeps
compat).

## ADR-004: Events keep one dispatch; const-id first, closures via declared state (spec §8)

**Context.** The `ui!` sketch shows `on_click: START` now and
`on_click: handle_save` later. Today there is no `Button::on_click`
setter; routing is `.id()` → `Application::on_click`, or
`ctx.bind_button(id, key, closure)` requiring pre-claimed state.

**Decision.** M01 adds `Button::on_click(id)` as the named alias of
`.id()` (the const-id form). The closure form is specified, not
implemented: the macro may only synthesize a binding when the sketch
declares the state it mutates (key + initial value), because bindings
require a prior claim in the same build and closures must be
`'static + Send` over store-owned state. Whether that synthesis is legal
also depends on M04's binding-capture staging (RT-22 blockers). The
dispatcher itself is untouched: one `Runtime` dispatch, registries
replaced atomically per applied build, no parallel event system.

## ADR-005: Layering — fundamental types live in `core` (ARQ-03)

**Decision.** `WidgetKey`, `WindowInsets`, the semantics vocabulary
(`core/semantics.rs`), and `RgbImage` moved from `widgets` to `core`;
historical paths (`kairux::widgets::WidgetKey`, `widgets::responsive::WindowInsets`,
`widgets::semantics::*`) are re-export shims. Acceptance met literally:
`grep crate::widgets lib/src/core/` returns nothing. `core` still depends
on `typography` for `TextStyle`/`FontFamily` (pre-existing, acyclic,
documented in `core/mod.rs`).

**Alternatives.** Keeping the inversion (rejected: every M01 module
reshuffle would touch three layers); moving whole subsystems (rejected:
mass churn for no contract gain — re-export facades carry the organization).

## ADR-006: Explicit component scopes, absolute widget keys (M04.2, accepted)

**Decision.** A component is still a function, a pure `Widget`, or a
context-aware `CtxWidget`. `ctx.with_component(name, |ctx| …)` enters an
explicit instance for one synchronous composition. Its identity is the
parent's `WidgetKey::child(name)`, or `WidgetKey::root(name)` at the root.
`ctx.local_key(name)` derives an absolute child key for `signal`, `state`,
focus, animation or a widget constructor. A child scope encodes the parent
scope's byte length, scope and name. Use `child` rather than constructing
that encoding manually. Equality compares both strings, not just a hash.
Existing absolute keys stay absolute. Scope, state, focus and event claims
have distinct roles; duplicates within a role fail the pass.

Choose stable domain IDs, independent of order, labels and mutable props.
Include the component kind in the name when replacing incompatible types.
Compatible instances retain state by key; an absent key is reclaimed on
successful application unless explicitly retained (e.g. virtual rows).
Reinsertion after reclamation initializes new state. See the retention
boundary in [the reactive contract](reactive-runtime-contract.md).

```rust
use kairux::prelude::*;
fn counter(ctx: &mut BuildContext, name: &str) -> View {
    ctx.with_component(name, |ctx| {
        let count = ctx.signal(&ctx.local_key("count"), || 0u32);
        let label = format!("Count: {}", ctx.observe(&count));
        ui!(ctx; Button(label) {
            on_click: move || count.update(|n| *n += 1)
        })
    })
}
```

This is a `Button::callback` doctest. For a typed builder see `Counter`
in `lib/src/gallery/reactive.rs`: `new` receives the name, step and shared
signal; `CtxWidget` consumes the builder. `Counter(name, step, total.clone())`
inside `ui!(ctx; …)` uses the same constructor and trait as manual composition.
Synchronous properties may be borrowed or moved. Only captured data must
outlive the build; clone handles selectively. No blanket `Clone` requirement.

**Rejected.** Implicit sibling indexes break reordering. Automatically
prefixing all widget references would double-scope absolute keys and break
cross-component access. `#[component]` would currently add syntax without
solving ownership or retained reconstruction; no attribute was added.

## ADR-007: Mounted callback sites in the existing click registry (M04.2, accepted)

`Button::callback(ctx, site, handler)` declares a named local event slot.
For `ui!`, the site is the property token's file, line and column. Its
identity is stable for the same compiled declaration under the same
component path, independent of captured values. Source edits, rebuilding
the binary and new runtimes have no continuity guarantee. Multiple
expansions with the same span or repeated rows require distinct scopes
or named builder sites. Do not use a shared site for unrelated logical
actions without changing the component key.

The runtime's store holds allocator metadata, **not** callback bodies.
The applied key-to-`ButtonId` map is replaced on commit. Each pass permits
4,096 distinct callback declarations including disabled controls. Fresh
incarnations use a 48-bit non-wrapping counter under prefix `0xfffe`.
Capacity exhaustion rejects the build. Removed slots leave the map;
their numbers never return to the pool. This avoids stale events without
unbounded tombstones. Legacy applications can use the whole `u64` range,
but explicit use of that prefix and callback allocation are mutually
exclusive for a runtime's lifetime, including explicit focus and pointer
routes. Mixing them rejects the build, regardless of declaration order.
Use other prefixes for manual IDs. Live-layout patches cannot introduce
reserved IDs or replace a region owning callbacks.

The existing `ButtonBinding` owns either a typed store adapter or an
owned closure. A view carries routing metadata only. No dummy state
claim, second dispatcher, global counter or retained component tree.
Numeric recycling without generations and compiler-owned registries
were rejected because neither can safely reject stale input.

## ADR-008: Explicit retained boundaries replace regions in place (M04.3, accepted)

**Context.** M04.2 scoped keys, owned callbacks and transactional claim
retention, but every applied rebuild still executes the application root.
The registries are global vectors without owners, `observe()` deduplicates
by cell identity alone, subscriptions are replaced as one list, and the
builder-produced `View` tree has no component-position metadata. Live
regions (`find_live_region`) locate named developer-tooling patches, but
they carry no state claims, subscriptions or binding ownership, so they
cannot safely stand in for stateful reconstruction.

**Decision.**

- `BuildContext::retained(name, factory)` declares an explicit boundary.
  Its key is `local_key(name)`; the factory is
  `Fn(&mut BuildContext) -> View + Send + Sync + 'static`, stored as an
  `Arc` in the runtime's retained registry. The registry is lifecycle
  metadata only — the applied `View` tree remains the single visual tree.
- Registering a boundary stamps the returned subtree root with the
  boundary key. Nested boundaries sharing one root node carry several
  markers. After each commit the runtime records each marker's child-index
  path in the existing tree; a regional rebuild replaces the node at that
  path and recomputes paths. A registered boundary that is not mounted
  exactly once rejects the build.
- Ownership is the innermost active retained boundary at registration
  time (`None` outside any boundary). State claims and retention-only
  keys, observed cell identities, subscription guards, click/pointer/
  text/key/back/value bindings, animation handles, cursors and tooltip
  anchors record that owner in the staged `BuildOutcome`. The runtime
  keeps a cell-to-owners index; a dirty identity owned only by retained
  boundaries plans those boundaries, any root (`None`) owner plans a root
  rebuild, and ancestor targets absorb descendant targets.
- Each registration captures the resolved theme, app service snapshot,
  scoped-service stack and overlay depth at declaration. A regional
  execution reinstalls that inheritance over fresh runtime snapshots
  (viewport, scroll, focus, pointer, diagnostics, builder constraints).
  Ancestor-local changes re-register boundaries during the ancestor's own
  root or regional execution, so replacements never execute with obsolete
  captured input. Factories reread `local_key` state on every execution;
  they must not retain borrowed build inputs.
- Regional execution stages a subtree and a regional `BuildOutcome`
  against the shared store. Commit removes registry entries and direct
  state claims of the target and its registered descendants, merges the
  allocator map (surviving sites ∪ staged sites), installs staged entries
  and reclaims only keys absent from the recomputed global retained set.
  Failure discards staged registrations, rolls back journaled insertions,
  keeps the applied region and restores the dirty snapshot — the same
  retention scope, and the same no-rollback of pre-existing mutations,
  as M04.2 root builds.
- Boundaries that register focus destinations, LayoutBuilders or virtual
  windows are not regionally rebuildable in M04.3: the planner falls back
  to a recorded root rebuild instead of executing them regionally.
  Live-layout/live-text patches intersecting a target also fall back.
  Fallback reasons and actual root/regional execution counts are runtime
  diagnostics; a root execution is never reported as regional.

**Alternatives considered and rejected.**

1. *Reusing `live_region` names*: string names have no owner, claims or
   subscription contract, and developer live patches already replace
   subtrees outside builds. Keyed markers keep one replacement mechanism
   with explicit ownership instead of overloading the tooling path.
2. *Retaining builders (`Box<dyn FnOnce>`) or deferred child thunks*:
   one-shot builders cannot rerun and would force `Arc` nodes through
   `View: Clone`; repeatable `Arc` factories keep composition a plain
   synchronous call at registration time.
3. *Implicit boundaries at every `with_component` scope*: not every scope
   owns repeatable inputs, and auto-retaining them would execute user
   closures later with captured borrows. Retention stays opt-in.
4. *Per-region stores or registries*: a second state owner would split
   garbage collection, focus and dispatch. Owner tags over the existing
   single registries preserve one store and one dispatcher.
5. *`#[component]` attribute*: the function/closure factory already
   carries identity, properties and context explicitly. The attribute
   would only shorten syntax and hide where retention begins, so it is
   not implemented in M04.3.

**Consequences.** Components that need independent rebuilding declare
one boundary per instance and keep factories repeatable with owned or
shared (`Arc`/`Signal`) inputs. Everything else — including all existing
applications without `retained(...)` calls — keeps the root path with
unchanged counts.

## ADR-009: Bounded completion delivery with worker backpressure (M04.4, accepted)

**Context.** The submission side was bounded in M04.1 (4 workers, 1024
queued jobs, atomic admission), but completions awaiting UI delivery
accumulated in an unbounded queue: a burst of fast tasks could grow
memory independently of both caps while the UI was busy, and admission
checked the job queue length before pushing, so concurrent submitters
could overshoot the bound.

**Decision.** The delivery queue is capped at 1024 completions,
independently of the submission queue:

- Worker completions use a blocking enqueue: producers wait for
  delivery space (backpressure) and `deliver_all` signals the space
  condvar. Workers never grow the queue past the cap.
- UI-thread producers never block: cancellations `try_enqueue` first
  and deliver synchronously when the queue is full; admission
  rejections (shutdown or full job queue) deliver their explicit
  `Error` outcome synchronously on the submitting thread and the work
  never runs. Admission check and push happen under one lock.
- Shutdown (`terminate`, runtime drop, hub drop) cancels tokens and
  wakes blocked producers; with a full queue at shutdown a completion
  is dropped rather than stranding the worker. Completions already
  queued still deliver. Cancellation remains cooperative: running
  closures are never forcibly terminated and shutdown never joins.

**Alternatives rejected.** Dropping overflow completions silently
(stuck `Loading`); blocking the UI thread on a full delivery queue
(deadlock against its own drain); unbounded delivery with monitoring
(the growth is the defect, not a metric).

**Consequences.** A rejected `spawn_into` reads `Error` immediately
instead of at the next drain — the only visible timing change, and
only on the rejection path. Accepted tasks always reach a terminal
state under any submission burst, verified at 100/1,000/10,000
submissions in `runtime::async_task::tests`.


## ADR-010: Theme precedence and `ThemeMode` (M07.1)

**Context.** Theme resolution had three divergent paths:
pure widgets (`Button`/`Card`/`ListTile`) resolving an
explicit `themed(&MaterialTheme)` clone or falling back to
light defaults in ctx builds, stateful widgets
(`Checkbox`/`Switch`/`TextField`) resolving only from
`ctx.theme()` behind a no-arg `themed()` flag (legacy fixed
palette otherwise), and no appearance mode at all (manual
light/dark booleans in apps).

**Decision.** One precedence contract everywhere: explicit
component theme (`themed(theme)` on pure widgets,
`themed_with(theme)` on stateful ones) > inherited subtree
theme (`with_theme`/`with_derived_theme` stack) > application
root theme (`AppConfig`/Runtime) > light defaults. Pure
widgets resolve the context theme in `build_with_context`
when they carry a variant or control style and no explicit
theme; fully unstyled widgets keep their historical legacy
look bit-for-bit. `ThemeMode::{Light, Dark, System}` lives
on `AppConfig`; explicit `with_theme` always wins over mode
resolution. `System` follows the host-reported appearance
(Android `uiMode` via the existing JNI bridge; Linux via the
documented `KAIRUX_SYSTEM_THEME` env contract read once at
startup) with a deterministic light fallback — explicit
`Light`/`Dark` are never overridden by the OS. Token units
converged to logical-pixel `f32` (`ShapeTokens`,
`ComponentTokens`); conversion to the layout engine's
integer logical pixels happens once at consumption
(`logical_px`). Style colors are `ColorA` (`From<Color>`
opaque); alpha below 255 folds into the widget's group
opacity at apply time (pressed-overlay alpha folds into
effective coverage instead), because core `View` surfaces
remain opaque by design — no renderer change was needed.

**Alternatives considered and rejected.**

1. *Forcing every widget to resolve the context theme
   always:* rejected — it would silently retheme every
   legacy-unstyled control in existing apps and Gallery
   screens; the opt-in layers above preserve their pixels.
2. *Breaking `themed()` signatures to one shape:* rejected —
   pure widgets have no ctx in `build()` (the explicit clone
   is their only chance to theme palettes), while stateful
   widgets already resolve from ctx; the two spellings now
   share one precedence contract instead of one signature.
3. *A `Theme` trait / second theme type:* rejected — one
   `MaterialTheme` value with derived clones already
   expresses custom design systems; a trait would fork the
   token/style resolution paths.
4. *Linux D-Bus settings-portal detection:* rejected for
   this increment — hand-rolling a D-Bus client violates the
   smallest-compatible-change rule; the env contract plus
   documented fallback is honest and deterministic.

**Consequences.** `set_theme_middle`/`set_system_appearance`
re-resolve and invalidate through the existing rebuild path
(theme-dependent properties are ordinary `View` fields, so
paint-key and layout-cache invalidation already cover them;
no theme-specific scheduler exists). Apps using
`App::theme_mode(...)` or `theme = system` in `app.rc` get
host-driven appearance with zero per-widget code.
