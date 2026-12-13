# Component Contract — Architecture Decision Records (Phase M01)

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
identity across rebuilds, duplicate-key rejectionidentical to before).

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
