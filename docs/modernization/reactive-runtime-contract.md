# Reactive runtime contract — M04.2

Status: **implemented** for root builds. Regional reconstruction is
**planned**, not verified. See ADR-006/007 and the architecture glossary.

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

An accepted callback requests immediate root reconstruction. Signal
writes during the callback are coalesced; later invalidations retain their
epoch. `bind_button` instead uses the existing typed change flag. Explicit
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

An application can supply a blocking HTTP client or database pool as a
service and use its own timeouts and error mapping in a worker closure.
For a thread-affine connection, provide a channel handle to its owner.
For an async client, let the application's external runtime own and poll
the future; publish an owned result to an observed signal from that task,
and manage cancellation and stale-result checks there. Cross-thread signal
wake is tested in `tests/reactive.rs`. No particular third-party executor,
HTTP library, TLS stack or database integration was tested or added.

## M04.3 entry requirements — design only

1. An opt-in repeatable factory must own or share all retained inputs.
   Borrowed properties and one-shot builders remain valid for root builds.
   Define factory compatibility and replacement when properties change.
2. Associate each region with its mounted identity, parent, incarnation
   and position in the **existing** tree. Capture inherited theme and
   service scopes; refresh viewport, focus, overlay depth, pointer state,
   virtual windows and layout constraints before invocation.
3. Map observed cell IDs to every owner. Stage region-local claim sets,
   subscriptions, callbacks, focus destinations, animations and input
   bindings with deterministic ordering and cross-region conflict checks.
   A partial pass must never reclaim untouched siblings.
4. Replace a region and its registries together only on success. Fall
   back to a root rebuild for unknown ownership, incompatible context,
   ambiguous positions, changed parent topology or failed convergence.
   Preserve the applied snapshot on errors and pending changes during work.
5. Verify removal, rollback and unrelated build counts in Gallery before
   closing RT-22. Skipping composition does not imply skipped layout,
   partial rasterization or a measured performance gain.
