# Developer Tools Contract (M09.0)

Status: architecture and inventory for M09, audited at
`379b9ab` (+ M08.1–M08.5). This document classifies what
exists, fixes the contracts for the inspector, profiler
and runtime/memory inspection on top of current
instrumentation, and sequences the minimum increments.
It implements nothing by itself. Developer Tools observe
the framework; they never become a second runtime,
renderer, state manager, or visual tree.

## 1. Inventory (classified)

| Capability | State | Evidence |
|---|---|---|
| `FrameStats` (layout/composition/raster/GPU/damage/cache timings) | Complete for executed frames; **incomplete propagation** on reuse/error paths (zeroed defaults) | `engine/frame.rs:134-297,1127-1500` |
| `GpuInfo` inventory (device, submissions, caches, memory breakdown, timestamps) | Complete; **stale `gpu_time_ns` possible** when timestamp read unavailable (never reset in `begin_frame`) | `engine/frame.rs:304-496`, `backend/gpu/mod.rs:7851` |
| `DiagnosticsInfo` snapshot (build/regional/gesture/scroll/frame counters) | Complete broad snapshot; **duplicated** GPU timing pair (`gpu_time_ms` vs `gpu_execution_ms`); missing prep/record/fence/readback durations, errors, animation registry state | `widgets/state.rs:481-798`, `runtime/diagnostics.rs` |
| Bounded frame history (240) + percentiles/jitter/slow frames | Complete for totals; samples carry only total/layout/composition/raster/gpu | `runtime/history.rs:14-146` |
| Profile export JSON/CSV | Complete and numeric-only (escaped strings); **device name emitted despite doc claim** | `runtime/history.rs:243-313` |
| Layout inspector engine (8 overlay families + `OverflowReport`) | Complete, `cfg(debug_assertions)` only (zero release cost) | `engine/layout_debug.rs`, `compositor.rs:953-1094` |
| Layout inspector Gallery UI | Incomplete: all-or-nothing toggle, overflow **count only**, no structured report list | `gallery/layout.rs:101-115,309-333` |
| Semantics inspector demo | Incomplete: scratch frame sample, not the live tree | `gallery/accessibility.rs:145-174` |
| Widget-tree viewer for arbitrary apps | **Missing** | — |
| Gallery Diagnostics screen | Complete for frame/GPU/font; regional/focus/gesture/scroll counters exist but are **not displayed** | `gallery/diagnostics.rs` |
| Performance Lab (5 scenarios + overlay + sparkline) | Complete scenarios; overlay hand-duplicates ~30 Diagnostics rows; **no continuous refresh** (rebuild-only cadence) | `gallery/performance_lab.rs` |
| Registry claims (`FrameMetrics`, “Profiling export”) | **Overclaim**: no `FrameMetrics` type exists; export exists on `Runtime` only | `gallery/registry.rs:151-152` vs `runtime/history.rs:243` |
| CLI `new/build/migrate/version` | Complete (iOS host deferred) | `kairux-cli/src/main.rs` |
| CLI desktop hot-reload | Complete (full rebuild + reopen) | `main.rs:2106-2175` |
| CLI Android live-patch | Incomplete: debug-only, narrow patterns, no auto-rebuild fallback | `main.rs:1763-2012` |
| `KAIRUX_*` knobs | Incomplete/fragmented (11 ad-hoc vars, no unified diagnostics switch) | both repos |
| PPM headless export | Complete single-frame; no CLI pass-through, no flag combos | `app.rs:46-68` |
| Backend selection | Complete on Android (env > sysprop > CLI); desktop config-text only | `ffi.rs:198-237`, `runtime/mod.rs:245` |
| System-theme env | Incomplete: Linux only; Windows/macOS fall back to light | `platforms/linux/mod.rs:288` |
| `pipeline_bench` | Complete harness, **print-only** (no thresholds/checksum gate, TST-07) | `benches/pipeline_bench.rs` |
| RT-22 staging measurements | Complete as ignored tests; not surfaced in Gallery/benches | `tests/regional.rs:711`, `tests/m082_measure.rs` |
| Test suites (513 integration + 354 lib + 40 platform units) | Complete breadth; **helpers duplicated** in ~15 files, no shared harness; macros crate 0 unit tests; macOS 0 tests | `tests/`, `lib/src` |
| Golden-image/PPM assertions | **Missing** (manual PPM page only, TST-06) | `tests/typography/visual.rs` |
| Vulkan test parameterization | Incomplete: Frame-level only, **vacuous pass** without GPU (TST-09) | `tests/gpu.rs` |
| CI gates (check, clippy ×2, test ×2, MSRV 1.88) | Complete for Linux; no doc/release/bench/Android steps; `rust-version` undeclared in manifests; fmt non-blocking debt | `.github/workflows/ci.yml` |
| Diagnostics redaction | **Missing**: semantics text, overflow labels, device name, focused widget keys are plaintext; no password/obscure concept exists | `core/semantics.rs`, `history.rs`, `layout_debug.rs` |
| Diagnostics overhead model | Always-on timers/counters/history/snapshot per build (incl. ≤240-sample sort + totals alloc each build); inspector overlays debug-gated | `runtime/diagnostics.rs`, `scheduler.rs` |

## 2. Widget & Layout Inspector contract

Status (M09.2, implemented): on-demand capture during
the debug composition walk (pre-order, including
clip-culled laid-out nodes), bounded by a configurable
node limit with explicit truncation, converted at the
Runtime boundary with focus/hit/retained joins under
snapshot-local identities. Capture is compiled out in
release builds (explicit enable is stored but inert
there, exactly like the layout overlays). Gallery: live
tree with selection-by-path, parent navigation, focused
markers, per-family overlay toggles, and structured
overflow reports (labels redacted).


One read-only snapshot, captured on demand from data
the frame already produced — never a second retained
visual tree:

- **Source of truth:** the applied `View` tree (walked
  crate-internally reusing the `retained_paths`/`node_at`
  patterns), the last layout pass records (allocated and
  measured rects, `local_constraints` for LayoutBuilder
  keys), the semantics snapshot, frame hit/button rects,
  the focus registry, overlay stack entries, and the
  retained-region registry. The snapshot is
  `Option`-gated: `None` unless explicitly enabled.
- **Node record (bounded):** child-index path, stable
  identity where the widget declared one (`WidgetKey`,
  semantics id, button id), content kind, logical bounds,
  physical bounds (× density, fractional kept), measured
  vs allocated size, transform (matrix + origin kind),
  clip/visibility flags, hit-testability, focus
  destination info, overlay/retained ownership.
- **Text safety:** labels/values are redacted by
  default — text-bearing nodes report role + length (and
  widget key), never the payload. Redaction is
  unconditional, independent of enablement.
- **Capture cost:** only when enabled; in release the
  capture is off unless explicitly enabled (layout
  already records measured/allocated transiently, so
  capture piggybacks the existing layout pass; no extra
  measurement pass). Disabled ⇒ byte-identical frames
  (existing pixel tests are the regression gate).
- **LAY-04 acceptance:** the snapshot must surface
  measured-vs-allocated discrepancies (the audit's
  false-negative cases) instead of hiding them.

## 3. Performance Profiler contract

M09.1 delivered the accuracy fixes: per-frame GPU
timestamp reset (unavailable reads report `None`, never
stale values), reuse/strict-GPU stats propagation from
the previous frame with execution fields reset, the
missing `DiagnosticsInfo` fields (prep/record/fence/
readback durations, GPU errors, animation registry and
scheduler activity), and `gpu_execution_ms` as the single
canonical GPU metric (`gpu_time_ms` is its projection).


Existing counters are the profiler; M09 fixes accuracy
and presentation, not new instrumentation engines:

- **Canonical GPU time:** `gpu_execution_ms`
  (`Option`, from timestamp queries) is authoritative;
  the duplicated `gpu_time_ms` alias is documented as
  legacy-compatible, never summed with CPU stages.
  CPU stage durations (layout/composition/raster/submit/
  acquire/present, `total_duration` wall) stay separate
  from GPU device time; stage sums may overlap and must
  not be presented as additive.
- **Accuracy fixes (M09.1):** reset `gpu_time_ns` when a
  timestamp read is unavailable; propagate lifetime
  fields on the reuse path instead of zeroed defaults;
  expose prep/record/fence-wait/readback durations,
  error counters, and animation registry state
  (count/active) in `DiagnosticsInfo`.
- **History:** keep the bounded 240 ring; extend samples
  with build/event durations so percentiles can be
  split by phase. `summarize()` results are cached and
  invalidated only by new samples (snapshot cost drops
  when nothing changed).
- **Presentation:** Gallery Diagnostics gains the
  regional/focus/gesture/scroll counter groups that
  already exist; the Performance Lab overlay stops
  duplicating rows and reads the same snapshot fields.
- **Overhead contract:** timers/counters stay always-on
  but bounded (fixed-cost `Instant` reads + increments);
  enabling the inspector adds snapshot capture only.
  Disabled-vs-enabled overhead is measured with
  `pipeline_bench` A/B in the acceptance increment and
  reported, never assumed.

Status (M09.3, implemented): frame samples carry
build/event durations (0 when no rebuild/dispatch
preceded the frame); summaries are cached per sample
generation (nearest-rank percentiles, mean and
GPU-missing counts added); GPU execution is attributed
to the submission its timestamp pool recorded
(`gpu_execution_submission`), with unavailable reads
reporting `None`; profile exports apply a safe-label
policy (allowlisted labels pass through escaped, anything
else becomes a digest token) on top of the M09.1 device
redaction. Diagnostics and Performance Lab share
formatting helpers and common metric groups; the Lab
overlay adds regional/animation/scheduler/GPU-phase rows
and explicit unavailable states.

Status (M09.4, implemented): `Runtime::runtime_snapshot()`
converts on demand from live registries (StateStore
entries/scopes/root claims, retained regions by local
index, subscriptions, animation registry, scroll/gesture/
focus counts, task hub counters, preserved-route count
from the retention-suffix registry, GC reclaimed total)
plus classified memory fields (glyph bytes exact-recorded,
framebuffer and retained-command bytes labeled estimates,
pool/target gauges as backend accounting). No combined
total is computed across overlapping categories; process
RSS stays harness-only. Builds may opt into a cached
copy via `ctx.set_runtime_inspection_enabled` +
`ctx.runtime_snapshot()` (converted at commit, like the
widget inspector cache).

## 4. Runtime & Memory Inspector contract

Read-only, logical accounting first, estimates labeled:

- **Expose (counts, not payloads):** StateStore entry
  count (exists as `retained_states`), signal
  subscriptions total (today only regional-owned are
  counted), retained regions (key, claimed count,
  feature flags), animation registry (count + active),
  scroll activities, gesture arenas, task-hub queue
  depth if the hub exposes it.
- **App-owned state is invisible by design:** Navigator
  entries, preserved-route snapshots, and app data are
  reported only as *unavailable* unless the app
  registers counts explicitly (future opt-in hook; not
  assumed in M09.1–M09.4).
- **Memory honesty:** `framebuffer_bytes` and retained
  command bytes are *estimates* (documented as such);
  GPU memory breakdown is backend-reported accounting;
  process RSS is host-specific and stays a harness-only
  measurement (`/proc`), never a framework claim.

## 5. Testing infrastructure contract

- **Shared harness (M09.5):** a test-only common module
  (config builder, semantics-first activation, pointer/
  keyboard drivers, chord builders) adopted
  incrementally by suites; brute-force pixel scans and
  duplicated `activate`/`find_point` families retire
  suite by suite. No speculative framework.
- **Golden fixtures:** deterministic scenes rendered
  via PPM with raw-pixel comparison (tolerance-counted,
  no new dependencies) for a small curated set; the
  typography visual page gains real assertions.
- **GPU honesty (TST-09):** Vulkan tests print an
  explicit SKIP summary and fail under a strict env
  (`KAIRUX_STRICT_GPU=1`); CPU matrix unchanged.
- **Bench gating (TST-07, partial; budgets stay M12):**
  `pipeline_bench` checksums compared by a local
  CI-style script; no absolute-ms budgets.
- **Clock discipline (TST-F1..F4):** synthetic `tick`
  instants anchored to a real render, following the
  `m082_measure` virtual-clock pattern; no sleep-polling.
- **Manifests:** declare `rust-version = "1.88"` in
  both manifests (CI pin already enforces it).

## 6. Security & overhead requirements

- **Explicit enablement:** inspector capture defaults
  off; layout overlays remain `cfg(debug_assertions)`
  (zero release cost as today). No remote exposure, no
  debug server, no automatic upload — exports are local
  files only (`--ppm`, profile JSON/CSV to caller).
- **Redaction boundary:** profile *exports* carry no
  user text, widget keys, or device identifiers (today
  the device name leaks into JSON despite the doc
  claim — fixed in M09.1); in-process snapshots redact
  text payloads by default (§2). Diagnostics stay
  in-process objects, never serialized automatically.
- **Bounded storage:** history ring 240; inspector
  snapshot single-latest with a node cap and truncation
  flag; overflow reports deduped (existing behavior).
- **Non-interference:** with tools disabled, frames are
  pixel-identical (existing equivalence suites gate
  this); enabling tools must not change layout,
  hit-testing, focus, or scheduling outcomes.

## 7. Presentation decision

Gallery-first, CLI-second, no new application:
Diagnostics/Performance screens and the layout demo
gain the missing groups and structured reports;
semantics inspection moves from the scratch-frame demo
to the live snapshot; CLI keeps `new/build/run/migrate`
and may adopt a unified `KAIRUX_DIAGNOSTICS` knob only
if a consumer proves the need. A dedicated dev-tools
app is out of scope unless a later increment
demonstrates the Gallery surfaces are insufficient.

## 8. Canonical M09 sequence

- **M09.1 — Diagnostic accuracy fixes.** Stale
  `gpu_time_ns` reset; reuse-path propagation; missing
  `DiagnosticsInfo` fields (prep/record/fence/readback,
  errors, animation registry); export device-name
  redaction; registry `FrameMetrics` wording fix;
  `rust-version` in manifests. Acceptance: accuracy
  tests per field group, export snapshot test, clippy
  clean, suites green.
- **M09.2 — Widget & Layout Inspector.** On-demand
  snapshot (§2) + Gallery structured overflow reports,
  per-flag overlay toggles, live semantics tree.
  Acceptance: LAY-04 false-negative cases reported,
  identity/geometry correctness vs semantics/focus/hit
  records, redaction test, disabled = identical pixels.
- **M09.3 — Performance Profiler consolidation.**
  Diagnostics/PerfLab dedupe, regional/gesture/scroll
  counter display, extended history samples, summary
  caching; A/B overhead measurement. Acceptance:
  before/after overhead report, no invented FPS.
- **M09.4 — Runtime & Memory Inspector.** Total
  subscriptions, retained-region listing, task queue
  depth if exposed; estimates labeled. Acceptance:
  counts vs constructible ground truth in tests.
- **M09.5 — Testing ergonomics + integrated acceptance.**
  Shared harness adoption (pilot suites), golden PPM
  fixtures, GPU SKIP/strict reporting, bench checksum
  gate script, CI doc-step evaluation. Acceptance:
  harness pilot green with less duplicated code,
  strict-GPU failure demonstrated off-GPU, checksum
  gate passes/fails on demand.

Deferred beyond M09: bench budgets (M12), host-loop
test coverage and platform acceptance (M10), API-30
adapter retirement (examples authorization), advanced
IME/predictive back (platform contracts).


## 10. Integrated performance research reconciliation

Evidence categories are preserved verbatim in reports:
VERIFIED SOURCE (read in-tree), VERIFIED DOCUMENTATION,
REPORTED MEASUREMENT (historical, conditions recorded),
SIMULATED, and PROPOSED TARGET (never presented as
achieved). No competitive superiority is claimed without
equivalent reproducible workloads.

Historical integrated baseline (REPORTED MEASUREMENT,
M07.5 dashboard, 10,000 projects, Linux, CPU backend,
release, headless, 480x800, 60 scroll samples; final
M07.5 acceptance): construction+first render 28.3 ms,
warm render 2.2 ms, scroll P50 10 ms / P95 12 ms,
localized update 9 ms, search/filter 7.3 ms, sorting
19.2 ms at 1280x800, idle render 1.6 ms, RSS ~31 MB.
These predate M08.2/M08.4/M08.5 and are not current
claims. Aspirational values (warm 1.8 ms, scroll P95
6.5 ms, localized 3 ms, search 5 ms, sorting 12 ms,
construction 20 ms) remain PROPOSED TARGETS, not gates.

Workstream mapping (no parallel roadmap):
R01 frame-cost attribution → M09.3 delivered above
(phase counters exist; proposed layout sub-counters
evaluated and not committed — cache hits/misses plus
aggregated layout duration already attribute layout
cost, and per-node sub-phase timing would tax every
node);
R02 regional invalidation → delivered M08.2;
R03 virtualized scroll cost → inspector visible-node
counts (M09.2) plus existing counters (virtualized
items constructed, layout cache); no new scroll counters
were justified by measurement;
R04 allocation/ownership → M09.4;
R05 paint-only motion → delivered M08.2/M08.4.
Competitive references (Flutter, GPUI, Slint, Makepad,
Iced, egui) are research-only; no external engine,
layout, typography, allocator or reactive framework is
adopted. Every future optimization follows: reproducible
baseline → identified bottleneck → explicit hypothesis →
minimal justified implementation → equivalent
post-change measurement → focused correctness regression.
A reproducible integrated dashboard benchmark vs the
M07.5 baseline is prepared in M09.5 and requires owner
authorization to touch the examples repository.

## M09.5 — testing infrastructure and integrated acceptance (status)

Track A (delivered): shared harness `tests/common/mod.rs`
adopted by inspector/runtime_snapshot/keyboard pilots
(config, virtual clock, pointer/key/edit dispatch,
semantics activation, legacy button scan); golden-frame
suite `tests/golden.rs` (4 committed PPM fixtures,
byte-exact CPU comparison, regeneration only via the
ignored `generate_golden_fixtures` test); GPU
PASS/FAIL/SKIP contract via `common::gpu_frame` +
`KAIRUX_STRICT_GPU` adopted in gpu/incremental/
transforms suites; deterministic bench checksum gate
`scripts/check_bench_checksums.py` with committed
`benches/checksums.txt` (23 CPU entries, timings never
asserted) and a dedicated CI job; CI gains release-check
and rustdoc `-D warnings` steps (6 pre-existing rustdoc
warnings fixed; inspector capture items scoped with
`cfg_attr(not(debug_assertions), allow(dead_code))` so
release checks are warning-free). Developer guide:
`docs/testing.md`.

Track B (delivered as research, examples untouched):
controlled A/B of the existing dashboard harness
(`integrated_metrics_10k`, release, CPU headless,
480x800 density 1, 10,000 projects, 60 scroll samples,
sorting at 1280x800) in isolated copies pointing at
framework worktrees A=`0fd3ff1` (M07.5) and B=`b188023`
(current). Machine: AMD Ryzen 5 7520U, Linux x86_64,
default rustc 1.100.1 for both sides. Medians of 3 runs
(A -> B): construction 27.5 -> 28.3 ms, warm 2.13 ->
2.22 ms, scroll P50 9.24 -> 9.38 ms, scroll P95 11.1 ->
10.9 ms, localized 9.4 -> 9.0 ms, search 6.9 -> 6.5 ms,
sorting 17.9 -> 18.0 ms, idle 1.76 -> 1.48 ms, RSS
~31.1 -> ~31.3 MB, materialized 5 (1 after search) on
both. Differences are within run-to-run variance:
no measured regression or improvement is claimed.
Aspirational targets remain unmet and are not gates.

CPU vs Vulkan (separate copy, `backend=gpu` +
vulkan feature): warm wall-clock 6.1-6.7 ms vs CPU
2.2 ms. Last warm frame phases: layout 225 us,
composition 65 us, recorded raster 907 us, GPU submit
80 us, fence wait 2 us, readback 5.70 ms (dominant,
headless mirror), asynchronous GPU execution 3.38 ms
on submission 8 (overlapping the readback wait, never
summed with it); logical GPU memory ~10.2 MB (backend
accounting); process RSS 68.9 MB including loader/
driver (not framework attribution). First-frame
construction ~220 ms includes Vulkan initialization.
Native presentation was not measured; GPU timestamps
are never compared directly with CPU frame durations.

R01: on CPU the last warm frame attributes layout
87 us + composition 32 us + raster 1.62 ms, so card
rasterization dominates warm/scroll frames; event and
application-data processing inside localized/search
totals remain unavailable without owner-authorized
app instrumentation. R02: M08.2 regional evidence
stands; the dashboard harness does not split root vs
regional builds, so no new claim is made. R03:
window-only materialization confirmed (5 of 10,000);
scroll cost follows raster of newly windowed cards.
R04: process RSS parity on CPU; GPU logical accounting
stays separate from process/driver memory. R05: M08.2/
M08.4 paint-only measurements preserved, not
extrapolated to the dashboard (no transform-only
workload in the harness).

M09 acceptance: M09.0-M09.5 are complete within their
demonstrated scope. Deferred by design or pending
owner/physical validation: API-30 adapter retirement
(examples migration authorization), Windows/Android
physical acceptance, MSVC verification, advanced IME
and predictive Back, international typography limits,
standalone/remote DevTools, and controlled-hardware
timing gates.
