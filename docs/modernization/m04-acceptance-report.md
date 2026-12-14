# M04 Acceptance Report — Reactive Component Runtime

Consolidated evidence for Phase M04 (M04.1 reliability, M04.2 identity
and declarative events, M04.3 granular rebuilding, M04.4 integration
and acceptance). Baseline at M04 entry: `ce005c0`; acceptance HEAD:
`ed596cd` plus this report's documentation commit.

## Implemented and validated contracts

- **Reactive core**: one Runtime, one StateStore, one dispatcher, one
  visual tree and one layout engine throughout (ADR-001…009).
- **TaskHub**: bounded worker pool (4 threads, 1024 queued jobs) with
  panic isolation, generation-safe stale filtering, cooperative
  cancellation with cancel-before-drain precedence, and — since M04.4 —
  a bounded 1024-entry delivery queue with worker backpressure,
  synchronous explicit rejections and atomic admission (ADR-009).
  TaskHub is a scheduler over plain closures on worker threads. It is
  not a `Future` executor: no futures are created or polled.
- **Identity**: explicit component scopes (`with_component`,
  `local_key`, `WidgetKey::child`), mounted callback sites with
  non-recycled incarnations under the `0xfffe` prefix, and retained
  boundaries stamped on subtree roots (ADR-006/007/008).
- **Declarative events**: const-id routing, state bindings and owned
  zero-argument callbacks (closures or typed function items) through
  the one dispatcher; `ui!` grammar unchanged since M02 except for
  contextual callback forms approved in M04.2.
- **Granular rebuilding**: explicit retained boundaries rebuild
  independently with owner-tagged registries, a cell-to-owner planner
  index, ancestor deduplication and bounded rounds; everything else
  takes the recorded root fallback. Layout recalculation and
  rasterization remain whole-tree operations.
- **Transactions**: root and regional commits are staged and applied
  atomically per build/boundary. Retention is transactional; mutations
  to pre-existing `Any` values, signals and external services are
  never rolled back (documented scope since M04.2).
- **Diagnostics**: actual root/regional execution counts, coalesced
  and invalidated boundaries, fallback count with last reason, active
  factories and regional subscriptions.

## Confirmed defects corrected in M04.4

1. **Unbounded completion queue.** Completions awaiting delivery grew
   without limit, independently of the submission bounds. Fixed with
   the bounded delivery queue and backpressure of ADR-009; verified
   under slow drain and at 100/1,000/10,000 submissions — every
   submission reaches a terminal state, registries return to empty.
2. **Admission overshoot.** The job-queue cap was checked before the
   push, so concurrent submitters could exceed it. Check and push are
   now atomic under one lock; rejected work never runs and receives an
   explicit synchronous `Error`.
3. **Worker spawn failure accounting.** A failed `thread::spawn`
   permanently consumed a pool slot. The counter now rolls back.
4. **RT-03 dropped wakes (Android).** A completion landing while a
   non-frame JNI entry held the host lock dropped its wake. The
   `with_state_mut` epilogue now re-requests a frame when completions
   are pending (guarded by window presence and active lifecycle, so
   suspension stays idle). Residual Android lifecycle items remain
   assigned to M10.
5. **Runtime drop stranded blocked producers.** Dropping a Runtime now
   shuts its hub down, releasing workers blocked on the bounded
   delivery queue. Shutdown remains cooperative: running closures are
   never forcibly terminated and drop never joins them.

## Regional transaction guarantee (exact scope)

Transactions are **per boundary**, not across a whole regional plan.
Targets execute in deterministic order (depth, then key); each commits
independently. If a later target fails, earlier committed regions stay
applied, the failed region keeps its previous subtree, bindings and
subscriptions, journaled insertions are rolled back, the dirty snapshot
is restored, and the forced root fallback runs over that coherent
hybrid state. `tests/acceptance.rs` exercises exactly this sequence
(region A applied, region B failing regionally and at the root, then
recovery) and asserts no registry inconsistency afterwards.

## Resource and stress evidence

- Submission workloads 100 / 1,000 / 10,000 (`representative_submission_
  workloads_all_reach_terminal_states`): all submissions accounted for
  as success or explicit overload rejection; delivery queue never
  exceeds 1024; controls/sinks empty after drain.
- Overload with occupied workers (1100 `spawn_into`): excess signals
  read `Error` immediately (never stuck `Loading`); all accepted
  signals reach `Success`; generations/controls/sinks empty at end.
- Repeated cycles (25 structural create/remove cycles, 100 task
  cycles): retained factories, regional subscriptions and store
  entries return to exact bounds after every cycle.
- Factory captures release on removal, including nested boundaries,
  proven by drop counters (`removed_factories_release_captured_resources`).
- No RSS claim is made: process-resident memory was not measured
  reliably in the harness; structural counts above are the evidence.

## Performance evidence

Build-only measurement (`regional_build_measurements`, 40 retained
counters, debug profile, CPU backend configuration, desktop):
M04.3 run — regional median 0.106 ms vs root 1.281 ms; M04.4 rerun
after the delivery-queue changes — regional median 0.080 ms vs root
1.232 ms, 0 fallbacks, sibling factories untouched. Same order of
magnitude; the measured path is unchanged in kind. These are build
timings only: no FPS, layout or rasterization claim follows.

## Wake, idle and native validation

- Desktop contract (`idle_runtime_reports_no_frame_wait_until_work_
  arrives`): idle runtime reports `frame_wait == None`; a queued
  completion makes it `Some(ZERO)`; after consumption it returns to
  `None`. No permanent polling.
- Physical Android (the authorized physical POCO device, arm64, Adreno 619): Gallery
  identifies Vulkan; host resize logs report the CPU-mirror
  presentation path (assigned to M06 — unchanged by M04.4). Regional
  counter tap rebuilt only that boundary and the shared total;
  background-task completion (success and intentional failure)
  arrived with no further input via the wake path; HOME + relaunch
  resumed the same process (HOT start) with state intact. No crashes
  or panics in logcat. `dumpsys gfxinfo` reports 0 frames for this
  native-surface host and is not used as evidence; frame evidence is
  the runtime counters plus on-device screenshots.

## External Rust interoperability

Verified end to end without new framework dependencies: an
application-owned service resolved through `ServiceRegistry`, invoked
from a retained-region callback, executed on TaskHub workers over a
real loopback TCP request/response, and published back through a
signal into a regional rebuild. Application-owned executors remain
responsible for polling their own futures and publishing owned
results to signals; no specific third-party crate compatibility is
claimed (none was added or tested beyond the std-only loopback).

## Remaining limitations (assigned)

| Limitation | Classification | Owner phase |
|---|---|---|
| Focus destinations inside a boundary force root fallback | Required for correctness (focus release passes are root-staged) | Later focus/navigation work |
| LayoutBuilder trees force root fallback | Required (measure/convergence is tree-global) | Later layout work |
| VirtualList windows inside a boundary force root fallback | Required (scroll-driven window rebuilds are root events) | Later virtualization work |
| Live-layout/live-text intersection forces root fallback | Temporary debt (external patching has no regional registry contract) | Later tooling/runtime work |
| CPU-mirror presentation on Android despite Vulkan identification | Rendering path, not runtime | M06 |
| Residual Android lifecycle/wake edges beyond the epilogue | Suspicion remains for destroy-time races | M10 |

No unresolved correctness or safety defect blocks M04 acceptance.
