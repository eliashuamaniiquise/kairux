# Reactive runtime contract — M04.2/M04.3

Status: **implemented** for root builds (M04.2) and for explicitly
retained boundaries (M04.3, ADR-008). See ADR-006/007/008 and the
architecture glossary.

## Claim, apply and release

The runtime owns one state store, one applied view tree and one set of
interaction registries. A `BuildContext` is borrowed for one pass. It
validates claims, collects subscriptions, stages new values and produces
a `BuildOutcome`. Focus and LayoutBuilder corrections may require another
pass. New entries are journaled across passes so initializers can be
reused. Only the last successful pass commits the event map, bindings,
subscriptions, focus, root and state retention set.

A reported build error discards staged handlers, removes journaled
insertions and preserves previously applied keys and bindings. The dirty
snapshot is merged back with changes arriving during the build. This is
**retention rollback**, not a deep transaction: arbitrary `Any` values,
interior mutations, signal writes and external effects cannot be undone.
Perform mutations in event handlers, not as speculative build effects.
A rendering error after application is not a failed build. User panics
are not `StateError` and do not promise build recovery.

`ctx.signal` claims a handle. Its weak notifier is leased by the applied
build; a surviving orphan handle cannot keep scheduling root work by
itself. `observe` and `observe_computed` subscribe separately for the
applied cycle. An effective signal change records cell identity, merges
pending invalidation and wakes the host. `dirty_signal_count` counts
distinct reactive identities, not changed widgets or affected regions.
Cell identity and version are separate from widget and event keys.

## Dispatch and ownership

`Button` callbacks are synchronous `FnMut() -> () + Send + 'static`.
Capture owned values, cloned signals or `Arc` services. `&mut Application`,
a borrowed context, temporary borrows, non-`Send` captures and `FnOnce`-only
handlers do not satisfy this contract. Callbacks run on the dispatching
thread, outside registry locks. Panics propagate like application clicks;
the binding is not taken out before invocation. User effects are not undone.
Callback-local mutable captures restart when the next binding replaces
them. Put persistent data in the store.

An accepted callback requests immediate reconstruction. Signal
writes during the callback are coalesced; later invalidations retain their
epoch. When the dirtied identities map only to retained boundaries, the
planner rebuilds those regions instead of the root (below). `bind_button` instead uses the existing typed change flag. Explicit
unbound IDs still reach `Application::on_click`. Missing managed bindings
never fall through to the application, even between rebuild and paint.
Disabled buttons keep their mounted identity but no callable closure.
Pointer hit testing and accessibility activation respect the rendered
modal barrier. Callback semantics include the allocated incarnation,
so a restored row does not inherit the removed row's action. An applied
replacement drops the old handler; removal also retires the ID. The
allocator does not change manual ID reuse policy or add automatic focus.

## Application services and background delivery

`ServiceRegistry` provides typed `Arc<T>` handles (`Send + Sync + 'static`).
Resolve an application service with `ctx.service::<T>()` during composition;
`with_service` overrides lookup in a subtree. Move the resolved handle,
never the context, into a callback. `ServiceApp` in `tests/component_events.rs`
executes this pattern: the handler clones the client, `spawn_into` schedules
a closure, and a runtime flush delivers `AsyncValue::Success(42)` through
the claimed signal. This verifies the application-owned service boundary
using a test client, not a network or database backend.

`TaskHub` is a bounded worker pool (four threads, 1,024 queued jobs)
with task handles, cooperative cancellation and UI-side completion
delivery. A task handle tracks asynchronous work; it is not a Rust
`Future`. The hub does not poll futures, drive I/O or supply a Future
executor. Superseded results are filtered by cell and generation, even
after eviction. Serialize operation starts and completion drains on the
runtime thread; cancellation does not interrupt blocking calls.

Delivery is bounded independently (ADR-009): at most 1,024 completions
await delivery; workers block on a full delivery queue until the
runtime drains, while UI-thread producers (cancellations, rejections)
deliver synchronously instead of blocking. Admission is atomic under
the job-queue lock. `terminate`, runtime drop and hub drop cancel
tokens and release blocked producers without joining threads;
cancellation is cooperative at every layer — running closures are
never forcibly terminated, and a completion that cannot be queued
during shutdown is dropped. Verified at 100/1,000/10,000 submissions:
every submission reaches a terminal state (success, explicit overload
error, or cancelled), the delivery queue never exceeds its cap, and
control/sink/generation registries return to empty after delivery.

An application can supply a blocking HTTP client or database pool as a
service and use its own timeouts and error mapping in a worker closure.
For a thread-affine connection, provide a channel handle to its owner.
For an async client, let the application's external runtime own and poll
the future; publish an owned result to an observed signal from that task,
and manage cancellation and stale-result checks there. Cross-thread signal
wake is tested in `tests/reactive.rs`. No particular third-party executor,
HTTP library, TLS stack or database integration was tested or added.

## Retained boundaries and the regional planner (M04.3)

`ctx.retained(name, factory)` declares one independently rebuildable
boundary. The key is `local_key(name)`; the factory is a repeatable
`Fn(&mut BuildContext) -> View + Send + Sync + 'static` stored in the
runtime's region registry (lifecycle metadata only — the applied `View`
tree remains the single visual tree). Registration stamps the returned
subtree root with the boundary key (nested boundaries sharing a root node
list several keys), captures the resolved theme, service snapshot,
scoped-service stack and overlay depth, and executes the factory
immediately so composition order and claim order match source order.
After every commit the runtime records each key's child-index path; a
boundary not mounted exactly once rejects the build
(`StateError::RetainedNotMounted`). The full design, rejected
alternatives and consequences are in ADR-008.

Ownership is the innermost active boundary at registration time (`None`
at the root). Direct claims, retention-only keys, observed identities,
subscription guards, click/pointer/text/key/back/value bindings,
animation handles, cursors and tooltip anchors record their owner in
the staged outcome. The planner keeps a cell-to-owners index built from
those observations.

Rebuild planning (flush and click paths; explicit `rebuild()`, viewport
and keyboard paths always force the root):

1. Snapshot live dirty identities. Empty means "not a regional request":
   the forced root rebuild runs (click handlers may mutate non-reactive
   state).
2. Map every identity to its owners. Any root (`None`) owner, any
   unowned identity, a missing boundary/path, any LayoutBuilder in the
   applied tree, a live-layout/live-text patch intersecting a target, a
   focused key claimed by a target, or focus/LayoutBuilder/virtual-window
   features in a target subtree fall the whole plan back to a recorded
   root rebuild before any factory executes.
3. Deduplicate: targets sort by depth then key; an ancestor target
   absorbs descendant requests (counted as coalesced). Accepted targets
   count as invalidated boundaries.
4. Execute targets in order, at most three planner rounds per rebuild
   call. Invalidations arriving during execution replan in the next
   round; identities they added before a target ran are consumed by that
   target's commit, later ones stay live for the next flush (epoch rules
   unchanged).

Regional application is transactional per boundary with the M04.2
retention scope: the factory runs against the shared store with fresh
runtime snapshots (diagnostics, scroll, focus, pointer, constraints)
under the captured inheritance; the subtree is validated (callbacks
mounted, boundaries mounted exactly once, no duplicate explicit binding
against surviving entries, no blocking features); then the node at the
recorded path is replaced, registry entries owned by the target subtree
are swapped for staged ones, the callback allocator map merges
(surviving sites plus staged sites; incarnation counter only advances),
state is reclaimed only against the recomputed global retained set
(root claims + surviving regions + staged claims), and paths are
recomputed. Any failure discards staged registrations, rolls back
journaled insertions, restores the dirty snapshot and falls back to the
root rebuild, which surfaces the error or succeeds in root context.
Mutations to pre-existing `Any` values, signals and external services
are not rolled back, exactly as in root builds.

Fallback reasons recorded in diagnostics: `root-dependency`,
`unowned-dependency`, `missing-boundary`, `layout-builders-present`,
`unsupported-feature`, `live-region`, `live-text`, `focused-claim`,
`regional-build-failed`, `duplicate-binding`. Fallbacks count only while
retained regions exist; applications without boundaries keep the plain
root path.

Truthful metrics (`DiagnosticsInfo` fields and `Runtime` getters) count
actual executions: root build passes, regional factory executions,
accepted/coalesced boundary requests, committed regional rebuilds,
fallbacks with the last reason, active factories and regional
subscriptions. Layout still recalculates across the whole applied tree
at render and rasterization is unchanged: skipping composition is not
localized layout, damage or rasterization, and no FPS claim follows
from build timings.

Supported syntax is the runtime method (also usable with ordinary
functions and `CtxWidget` composition); `ui!` grammar is unchanged and
factories may use `ui!(ctx; …)` inside. `#[component]` was evaluated
and not implemented (ADR-008): the closure factory already carries
identity, properties and context explicitly.
