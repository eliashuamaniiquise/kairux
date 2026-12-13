# Architectural Glossary

Canonical terminology for Kairux technical documentation,
specifications and code comments (permanent standard, see
`AGENTS.md`). When a document needs one of these concepts, use the
term as defined here and do not interchange paired concepts.

## Paired distinctions

- **Framework vs application.** The framework (`kairux`) provides
  the engine, runtime and public API. An application (Widget
  Gallery, BrasaCine, a user program) consumes the framework
  through that API and owns its content and state policy. Example
  applications are consumers, not part of the framework.
- **Runtime vs rendering engine.** The runtime (`lib/src/runtime`)
  owns application lifecycle, event dispatch, invalidation,
  rebuilds and frame scheduling. The rendering engine (frame,
  compositor, CPU/Vulkan backends) turns a view tree into pixels.
  The runtime never rasterizes; the engine never dispatches
  application events.
- **Layout vs composition.** Layout measures and arranges views
  into rectangles (`engine/layout`). Composition decides *what
  the tree is* (which widgets, in which order) during a build.
  Changing composition usually requires a rebuild; layout runs
  again on every render inside the existing cache rules.
- **Render transformation vs layout transformation.** A render
  transformation (`Transform`, ADR-T1) changes only painted
  geometry, clips and hit testing around an origin; measured
  layout size and sibling positions are untouched. There is no
  layout-transform behavior: transforms never re-measure.
  Local, transformed, viewport and device coordinates are
  distinct spaces composed in one documented order
  (`transformation-contract.md`).
- **Composition vs rasterization.** Composition produces the
  `View` tree (and display commands). Rasterization (CPU
  pipeline or Vulkan backend) executes those commands into
  pixels. A retained command representation is input to
  rasterization, not proof of retained execution.
- **Widget vs component.** A *widget* is a by-value builder type
  implementing `Widget` or `CtxWidget` whose `build` produces a
  `View` (the framework vocabulary in `lib/src/widgets`). A
  *component* is a user-level reusable unit composed from
  widgets — a function returning `View`, a builder, or a
  `Widget`/`CtxWidget` type. Framework docs say "widget" for the
  built-in builders and "component" for user compositions.
- **Signal vs computed value.** A `Signal<T>` is an observable
  cell claimed in the state store; `set` bumps its version and
  notifies. A `Computed<T>` is a memoized derivation over fixed
  dependencies; it has no setter and recomputes pull-based when
  a dependency version changed. Neither is a widget.
- **Task scheduler vs asynchronous executor.** `TaskHub` is a
  scheduler: it runs closures on a bounded pool of worker
  threads and delivers results at frame boundaries. It is not an
  async executor: there are no `Future`s, no polling of futures,
  and no waker protocol for user futures. Interoperability with
  external async runtimes is an application-level integration,
  currently unverified (not claimed).
- **Worker thread vs Future.** Worker threads are OS threads in
  the hub pool executing plain closures to completion. A
  `Future` is a pollable state machine from the Rust ecosystem;
  Kairux core neither creates nor polls user futures.
- **Native host vs rendering backend.** A native host
  (Linux/X11, Android activity, Windows, macOS in
  `lib/src/platforms` / `platforms/`) owns the window, input
  translation and vsync/wake plumbing. A rendering backend (CPU,
  Vulkan) draws frames into the host surface. The backend is
  selectable per application config; the host is per-platform.
- **Rendering backend vs presentation path.** The backend
  rasterizes commands (offscreen or into a swapchain image);
  the presentation path gets finished pixels to the native
  window: *native presentation* (swapchain acquire →
  render/copy → `vkQueuePresentKHR`) or *CPU-mirror presentation*
  (GPU offscreen render → readback into a CPU mirror → host
  blit). They are selected independently; identifying a Vulkan
  device proves neither. See `presentation-contract.md`.
- **Surface vs swapchain vs native window.** The native window
  is the host-owned OS handle; a `VkSurfaceKHR` is the Vulkan
  view of it; a swapchain is a queue of presentable images
  created from the surface against one queue family. The host
  keeps the window reference alive for the whole attach and
  detaches (idle + destroy) swapchains before releasing it.
- **Frame submission vs completion vs presentation.** Submission
  enqueues GPU work; completion is fence/semaphore signaling;
  presentation is the queue-present hand-off to the compositor.
  API durations measure the calls, not display latency.
- **Declarative macro expansion vs runtime interpretation.**
  `ui!` is a compile-time proc-macro expansion into ordinary
  builder calls; there is no UI interpreter at runtime. The
  separate `live_layout` developer tooling parses at runtime for
  hot reload and is not the application UI mechanism.
- **State invalidation vs visual damage.** Invalidation
  (`Invalidation::Paint`/`Rebuild`) is a *request* produced by
  state changes and events, merged into one pending slot.
  Damage is the set of screen regions the engine computes that
  actually changed between frames. An invalidation does not
  imply damage, and damage tracking does not imply the app must
  rebuild.
- **Component rebuild vs layout recalculation.** A rebuild
  re-runs `Application::build_with_context` and produces a new
  `View` tree. Layout recalculation measures/arranges the
  existing tree. Granular (subtree) rebuilding, when it lands,
  skips *building* unrelated subtrees; layout may still
  recalculate broadly. Neither implies granular rasterization.
- **Pointer event vs pointer contact.** A pointer *event* is one
  normalized occurrence (down/move/up/cancel/hover). A *contact* is
  the sequence one stable `PointerId` spans from down to up/cancel.
- **Pointer routing vs hit testing.** Hit testing maps a point to
  candidate areas of the existing tree. Routing assigns the contact
  to recognizers/capture and delivers events through the dispatcher.
- **Pointer capture.** Exclusive movement delivery to one control for
  a contact, released on up, cancel, rejection or owner removal.
- **Recognizer.** A stateful participant that tracks one pattern
  (tap, drag, pan, long press, scale, rotation) for one contact or
  contact group. A **collective gesture** coordinates two contacts
  under one detector (pinch/rotation) without merging unrelated
  contacts.
- **GestureDetector.** The public layout-transparent wrapper that
  registers recognizers for a subtree; it is not a recognizer itself.
- **Gesture recognition vs arbitration vs dispatch.** Recognition
  tracks one pattern (tap, drag, scroll); arbitration picks one
  winner per contact; dispatch delivers the outcome through the
  existing callback/binding paths. The arena arbitrates; it does not
  hit-test or dispatch by itself.
- **Provisional delivery.** Pointer-binding controls receive
  `Down` (and pending `Move`s) before the arena arbitrates. That
  delivery is provisional visual feedback, not a committed
  mutation: framework controls defer commit to claim/`Up` and
  restore pre-press state on arena-loss `Cancel` (ADR-023).
  Host cancellation does not deliver `Cancel` and keeps the last
  provisional value.
- **Runtime clock.** The single monotonic clock (`now_hint`,
  ADR-022) read by hover age and tooltip timing: the maximum
  instant observed via dispatch, tick and flush. Distinct from
  host event timestamps, which feed gesture deadlines through the
  ADR-016 anchor only.
- **Scroll offset vs scroll physics.** The offset is the current
  clamped logical position (one canonical state per container,
  ADR-019). Physics is runtime-owned motion applied to that state:
  a **ballistic activity** (fling decay after release), a
  **spring-back** (overscroll return), or a **programmatic
  animation** (controller-driven). **Overscroll** is visual-only
  displacement past either edge under bouncing physics; it never
  enters the logical position. The write-back clamp on shrink
  stays lossy by policy (GST-13).
- **Scroll controller vs scroll container.** The container
  (`ScrollView`) owns geometry and state in the frame; the
  **controller** is a clonable programmatic handle whose queued
  commands the runtime drains at tick/flush boundaries (ADR-020).
  **Scroll metrics** are the published snapshot (offset, extents,
  max offset, overscroll, activity) observers receive only on
  change. A scrollbar is presentation over metrics plus
  controller drags; it owns no scroll state.
- **Anchoring (virtualization).** When items are inserted or
  removed above the visible window, the stored offset is adjusted
  by the same rows so the anchor item keeps its screen position
  (ADR-021). Supported for fixed-extent lists; variable extents
  remain a planned extension, not implemented.
- **Plugin vs internal module.** Plugins are external, separately
  compiled extensions loaded by an application (none exist in
  core today). Internal modules are private source organization
  inside the framework crate (`runtime/focus`, `engine/layout`,
  …) and are not extension points.
- **Public API vs internal implementation.** The public API is
  the documented surface (`kairux`, `prelude`, `ui`, `layout`,
  `theme`, `reactive` facades). Everything else — module layout,
  helper structs, internal fields — may change without a
  migration path. Internal types named in docs are implementation
  detail unless a spec marks them public.

## Runtime vocabulary

- **Component identity**: an explicitly named composition instance in
  its parent's scope. A scope qualifies local keys without owning state.
- **Widget identity**: an absolute `WidgetKey` used for claims such as
  local state and focus. It is not an event destination.
- **Reactive dependency identity**: a signal or computed cell's identity,
  distinct from its changing version and from any number of observers.
- **Event identity**: a `ButtonId` routed by the dispatcher. A managed
  callback site has a mounted incarnation; removal retires its number.
  A binding is the current handler, not the identity itself.
- **Retained boundary**: an explicit `ctx.retained` declaration whose
  repeatable factory the runtime may rerun without rebuilding the root.
  Its key is a boundary identity, distinct from widget, cell and event
  identities above.
- **Regional rebuild**: replacing one boundary's subtree and its owned
  registry entries in the existing tree. It is composition work only —
  not localized layout, damage or rasterization.
- **Root fallback**: a recorded planner decision to rebuild the whole
  root instead of a regional plan. A fallback root execution is never
  reported as a regional rebuild.
- **Backpressure**: bounded-queue producer waiting. TaskHub workers
  block when the completion queue is full; the UI thread never blocks
  on delivery — rejections and cancellations deliver synchronously.

- **Build**: one execution of `build_with_context` producing a
  root `View` plus a `BuildOutcome` (registries, subscriptions,
  claimed state). A *pass* is one build inside a multi-pass
  rebuild; passes are staged and committed atomically.
- **Flush**: applying the pending invalidation (rebuild and/or
  render) exactly once. **Render**: rasterizing the current
  root; it never rebuilds by itself outside a flush/tick.
- **Claim**: registering a `WidgetKey` as present in a build so
  its state survives garbage collection. `observe` subscribes
  the build to a signal/computed for one applied cycle.
- **Pending slot**: the single merged invalidation with its
  epoch counter; merges during a build bump the epoch and
  survive the consuming flush.
- **Backends**: `Cpu` is the semantic reference backend;
  `Vulkan` is the GPU backend; `Auto` probes once and falls back
  permanently to CPU on GPU rejection. Backend selection is a
  rendering decision, never a layout or runtime one.
- **Damage / frame plans**: engine-side reuse levels
  (Full/ReusePrevious/Partial) describing how much of the
  previous frame is repainted. They are rendering facts, not
  runtime invalidation ranks.
