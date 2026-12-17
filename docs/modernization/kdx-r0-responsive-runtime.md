# KDX-R0 — Runtime Efficiency, Native Display Metrics &
# Multidimensional Responsive Layout

Status: corrections implemented and measured on Linux
(2026-12-16). Companion to `kdx0-declarative-vcb.md`.
Classification tags used below: FIXED, MITIGATED, VERIFIED,
NOT VERIFIED, DEFERRED, BLOCKED.

## 1. Findings from the NIVORA reference application

| # | Finding | Classification |
|---|---------|----------------|
| F1 | Responsive sizing required manual viewport arithmetic in application code (no reusable container-relative primitives) | Missing capability → primitives added (§5) |
| F2 | Early iterations sized layout from `desktop/window.rc` | Application misuse; corrected — rc is initial preference only (§3) |
| F3 | Width-only branches insufficient (short windows, squarish tiles) | Missing capability → height/aspect axes (§5) |
| F4 | Removing nav detectors in a compact branch aborted the build (`DetectorNotMounted`) | Framework defect → FIXED (§6) |
| F5 | ~98–100% of one core in debug with periodic ticks | Performance limitation (two stacked causes, §7): scheduler grid never advanced on idle due slots (FIXED) + debug full-render cost (MITIGATED by measurement; release is 1.4–18% by backend/size) |
| F6 | Static viewport-branching apps did not rebuild on resize events | Framework defect → FIXED (§4) |
| F7 | Physical scroll/click interaction unverified | NOT VERIFIED (no pointer injection in this environment) |
| F8 | Root/nested `Row`/`Column` shrink-wrapped to content instead of adopting the offered allotment (backgrounds did not fill the window/box) | Framework defect → FIXED (§5, fill semantics) |

## 2. Canonical metric flow and units

One authority chain, no global display state:

```text
native host (ConfigureNotify / ANativeWindow / Win32 / AppKit)
  -> Event::Resize { logical width/height, density }   (or Runtime::resize_physical_with_density on Android)
  -> Frame surface (physical px = logical * density)
  -> Runtime diagnostics snapshot (logical size, density, insets, keyboard)
  -> BuildContext::viewport() -> ViewportInfo (logical px)
  -> LayoutBuilder allotments (container max bounds, logical px)
  -> composition (density applied once, at raster/present)
```

Units, exactly once each:

- **Physical pixels**: surface/buffer extents (`Frame::pixel_dimensions`).
- **Logical units**: everything layout, widgets, `ctx.viewport()`
  and pointer coordinates use. `logical = physical / density`.
- **Density**: desktop hosts use the integer `scale` from
  configuration (see §3 limits); Android uses the activity's
  fractional density. Never applied twice: hosts convert
  physical→logical once when dispatching `Resize`
  (`div_ceil(scale)` on Linux), and the frame converts back
  once when rasterizing/presenting.

Invalid metrics sanitize at the boundary: zero/negative/
inactive sizes never reach layout (zero-size surfaces are
rejected by hosts and frame resize), non-finite densities
fall back to 1.0 in `ViewportInfo`, breakpoint bounds
sanitize to defaults, and `Length` resolution clamps
non-finite/negative values (existing M03 contract).

## 3. `window.rc` responsibilities (unchanged keys, clarified role)

`AppConfig` parses optional `title`, `width`, `height`,
`scale`, `theme`, `font`, `backend` (defaults 640×420,
scale 1). `width`/`height` are the *requested initial*
logical window size; hosts create the window at
`requested * scale` physical pixels and the compositor may
assign anything else (tile, maximize, restore), which then
arrives as resize events and is authoritative from that
moment. **No layout code may read configured dimensions.**
The absence of `width`/`height` (defaults apply) must not —
and does not — affect layout correctness; the NIVORA
regression runs with a size-less `window.rc`.

Residual coupling, documented not hidden: desktop hosts use
the configured integer `scale` as the density for
physical↔logical conversion (no display detection).
Fractional density is available through
`resize_physical_with_density` (Android host uses it).

## 4. Resize invalidation (KDX-R0.6) — FIXED

`Event::Resize` now rebuilds the root whenever logical
dimensions, pixel dimensions or density actually change
(previously only when virtual windows/overlays existed),
and reports `(render_needed = true, rebuilt = true)`.
Duplicate notifications with unchanged metrics still skip
all work. While suspended, geometry changes merge a
`Rebuild` invalidation instead (existing M06.6 contract),
so resume builds once against the new size. Regression:
`static_viewport_branch_rebuilds_on_resize_event`,
`adaptive_grid_reflows_on_resize`, updated
`dispatch_resize_*` expectations in `tests/runtime.rs`.

GPU targets follow the frame resize path (existing soft
retirement; no per-frame `DeviceWaitIdle` introduced or
observed; no GPU lifetime code changed in KDX-R0, so no new
Vulkan validation obligation arose).

## 5. Multidimensional responsive model (KDX-R0.2/3)

Classification axes over *available logical* dimensions
(`responsive.rs`), all configurable, none mandatory:

- **Width**: existing `SizeClass` + `Breakpoints`
  (compact <600, medium <840, expanded ≥840 by default).
- **Height**: new `HeightClass` + `HeightBreakpoints`
  (compact <360, medium <640, expanded ≥640 by default).
  Defaults are content budgets (header + minimum hero
  before scrolling; reduced rhythm below 640), not device
  categories. Boundaries are deterministic: strictly below
  a bound is the lower class, the bound itself the higher.
- **Aspect**: `AspectClass` from the available rect ratio
  (portrait <0.9, square [0.9, 1.1], landscape (1.1, 2.0),
  ultrawide ≥2.0). Classification never replaces real
  constraints.

`ViewportInfo::size_classes(..)` resolves all three axes;
`classify_container(constraints, ..)` resolves them for a
container allotment, which is how a 300px sidebar inside a
1920px window correctly classifies compact (unbounded axes
classify Expanded/Square per documented fallbacks).

Primitives (all LayoutBuilder-based, container-relative by
construction, no new engine):

- `AdaptiveGrid` — columns =
  `max(1, floor((available + gap) / (min_item + gap)))`,
  capped by `max_columns` and child count; rows of
  `Expanded` cells. Pure `build()` (no Runtime) stacks one
  column.
- `AspectRatio` — contain-fit (`aspect_contain_size`):
  largest ratio-true rect inside the allotment, sanitized
  inputs. Caveat: inside a `Column` the height allotment
  is the remaining space, so the box can shrink to that
  remainder (ratio-true but thin); bound the height
  budget explicitly when a minimum height matters. The
  Gallery therefore sizes its aspect demo box from the
  viewport (documented in the demo), while the widget is
  covered by unit/integration tests.
- `Responsive` — mounts one variant by container class.
  Precedence: compact-height `short` variant first, then
  exact width class, then nearest lower, then nearest
  higher. Variants are distinct subtrees: unmounted
  variant state is collected by the usual GC; application
  state claimed outside the variants survives (hoist with
  application/signal scope — see KDX.0 controller model).

**Fill semantics (F8, FIXED).** A layout stack's arranged
rect now adopts the size its parent offers, on both axes:
the root stack fills the whole window, a stack inside a
sized box fills that box, and flex/stretch allotments are
unchanged. Measure is untouched — parents still size by
content during measure, so siblings never lose space to a
filling stack — only the arranged rect (background,
borders, damage) grows to the allotment. When content is
larger than the allotment the natural size wins and the
existing overflow inspector reports it; fill never creates
overflow. Exception: stacks carrying a button identity
keep their measured hit rect unless the parent allots more
via flex/stretch, so controls never silently become
full-window click targets. Regression:
`root_and_nested_stacks_adopt_the_offered_size` plus the
unchanged fractional-density hit-testing contract.

Existing primitives audited as sufficient and reused:
`Row`, `Column`, `Stack`, `Flexible`/`Expanded`, `Wrap`,
`LayoutBuilder`, `ConstrainedBox`, `ScrollView`/
`VerticalScroll`, `VirtualList`. Proposed `ui!` forms
(`Grid { columns: Auto }`, `Responsive { compact {} }`,
`adaptive(..)` values) are **not** implemented grammar;
they are recorded as KDX.6/KDX.7 expansion targets over
these primitives (see `kdx0-declarative-vcb.md`).

Typography: no engine changes. Responsive guidance is to
reflow/wrap and scroll rather than shrink below readable
sizes; text wrapping/ellipsis behavior is unchanged.

## 6. Conditional mounting (KDX-R0.4) — FIXED

Root cause: `GestureDetector::build(ctx)` registers the
detector (and stages bindings) at build time, before the
caller decides whether to insert the returned view. A
responsive branch that built detectors for a variant it did
not mount therefore failed validation
(`DetectorNotMounted`) and aborted the whole build.

Correction (`validate_detectors_mounted`): declared-but-
unmounted detectors are discarded with their staged
bindings; mounting the same detector twice and stale
markers without a declaration remain hard errors. Discarded
keys are absent from the previous build's detector map, so
a later mount receives a fresh incarnation — no stale
gesture state or callback can survive. Regression tests in
`tests/gesture_arena.rs` (discard, toggle on/off/on,
duplicate keys still error).

Retained boundaries keep the strict exactly-once rule in
this checkpoint (their registrations execute factories and
stage subtree state; pruning them safely needs the KDX
identity work). Conditional `GestureDetector`s — the
reported defect class — are fully supported.

## 7. Scheduler and CPU (KDX-R0.5) — FIXED + measured

Two stacked causes, measured separately:

1. **Idle grid never advanced (framework defect, FIXED).**
   `FrameScheduler::note_frame` ran only after an actual
   render. A due tick with no pending work left
   `time_until_due == 0` forever, so hosts polling with
   `frame_wait` busy-looped `Runtime::tick`. Tick now
   advances the grid on due-but-idle slots (missed slots
   skipped, no burst). Regression:
   `idle_due_tick_advances_the_frame_grid`. Android host
   shares the same Runtime path and benefits identically.
2. **Debug render cost (performance limitation).**
   NIVORA rebuilds its whole tree on any observed signal
   change (root-level `observe`), then re-layouts and
   re-rasters in an unoptimized build. With instrumentation
   (temporary, removed after measurement) ticks were
   <50/s while CPU stayed ~100% of one core in debug at
   1912×1072 — render cost, not spin.

Measurements (this machine, Linux/Wayland session via
XWayland host, CLK_TCK=100 verified with `getconf`,
/proc/<pid>/stat utime+stime deltas, 5 s windows):

| Scenario | Profile | Backend | Size | CPU (% of 1 core) | RSS |
|----------|---------|---------|------|-------------------|-----|
| Static template app (idle) | release | CPU | tile | 0.00 | 4.3 MB |
| NIVORA ticks+animation | debug | CPU | 1912×1072 | ~99 | 30 MB |
| NIVORA ticks+animation | release | CPU | 1912×1072 | 18 | 27 MB |
| NIVORA ticks+animation | release | CPU | 954×1072 | 8.6 | 19 MB |
| NIVORA ticks+animation | release | Vulkan | 954×1072 | 1.4 | 116 MB |

TickOutcome correctness (`changed` from `Signal::set`
equality suppression) was already in place; returning
`needs_next_frame=true` alone did not change CPU, which
isolated cause (1) to grid advancement. Frame pacing
remains interval-based (default 60 Hz grid, configurable
via `set_target_frame_rate`); no fixed-FPS assumption was
added. Per-frame counters beyond the above (build/layout/
paint/present splits) were not separately instrumented;
`frames_executed`/`frames_presented` exist in Runtime
diagnostics for future work.

## 8. Native metric sources by platform (audit)

| Metric | Linux X11/XWayland | Windows Win32 | macOS | Android |
|--------|--------------------|---------------|-------|---------|
| Window client/surface size | ConfigureNotify → Resize (logical via div_ceil(scale)) | **not propagated** (no WM_SIZE handling) | **not propagated** (fixed contentRect, no delegate) | ANativeWindow content rect → physical resize |
| Physical pixels | X11 window px | bitmap extent (creation size) | backing px (creation) | buffer px |
| Density/scale | config integer `scale` (no detection, no fractional) — **superseded by KCP.01D**: explicit override or discovered (XSettings / Xft.dpi hint / fallback) with provenance | config integer `scale` | config integer `scale` (backing scale queried since KCP.01B) | activity density (fractional) |
| Monitor identity/work area | not queried — **superseded by KCP.01D**: XRandR monitors queried (selection + diagnostics; work area still not used) | not queried | not queried | not exposed as monitor concept |
| Orientation | derived from rect aspect | derived (once sizes propagate) | derived (same) | derived + activity config changes |
| Safe-area/system insets | 0 (X11 has none) | 0 | 0 | content-rect insets → `set_window_insets` |
| Keyboard occlusion | n/a desktop | n/a desktop | n/a desktop | IME tracking exists |

## 9. Platform limitations and follow-ups

- Windows/macOS resize propagation is missing (DEFERRED):
  implement WM_SIZE + WM_DPICHANGED (Per-Monitor DPI) and
  NSWindow resize notification → `Event::Resize`, with
  native acceptance on real hosts. Until then, responsive
  claims do not extend to those hosts beyond compile checks.
  **Superseded by KCP.01B** (`kcp01b-native-surface-lifecycle.md`):
  both hosts now implement resize propagation through
  `SurfaceMetrics`/`resize_surface` and cross-compile
  cleanly, but native execution/visual acceptance on
  Windows/macOS remains pending — the "beyond compile
  checks" caution still applies to runtime claims.
- Linux density is configuration-driven; detecting output
  scale (and fractional scaling) needs an XRandR/Wayland
  host decision (DEFERRED, Wayland-native out of scope).
- Retained-boundary conditional pruning (DEFERRED to KDX
  identity work, §6).
- Physical pointer interaction (scroll drag, clicks) not
  verified in this environment (NOT VERIFIED); routing is
  covered by runtime tests.
- Debug-profile render cost at fullscreen (MITIGATED by
  guidance: quantize animations, prefer regional rebuilds;
  release + Vulkan measured healthy).

## 10. Acceptance evidence in this checkpoint

- Unit: height/aspect boundaries, container classification,
  grid column formula edges, aspect contain edges
  (`responsive.rs`, `adaptive_layout.rs` test modules).
- Integration: container-relative switch, grid reflow
  800→400→800, static viewport-branch rebuild on resize,
  conditional detector discard/toggle/duplicate, idle
  scheduler pacing (`tests/responsive.rs`,
  `tests/gesture_arena.rs`, `tests/runtime.rs`).
- Native visual: Gallery Responsive & Adaptive screen
  (metrics axes, adaptive grid, container-relative note)
  and NIVORA at 1912/954/634 widths (cards via
  `AdaptiveGrid`, planet bounded, scroll fallback) —
  screenshots captured under niri/Wayland in this session.
- Performance: table in §7 (debug vs release, CPU vs
  Vulkan at equivalent 954×1072).
