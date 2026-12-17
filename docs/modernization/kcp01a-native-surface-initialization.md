# KCP.01A — Native Surface Initialization Contract

Status: implemented and validated on Linux (2026-12-17).
Baseline: `e3b64e2`. Owner directive: Kairux Consolidation
Program, first milestone. Classification tags: CONFIRMED,
FIXED, VERIFIED, MITIGATED, NOT VERIFIED, DEFERRED, BLOCKED.

## 1. Previous initialization contract

```text
AppConfig (window.rc or inline parse)
  -> Runtime::new(config, app)
       Frame at config.dimensions(), density 1.0
       first application build + layout + render
  -> native host(run) creates the window at the same size
  -> window manager may assign another size
  -> first Resize notification rebuilds the root
     (KDX-R0.6 correction path)
```

Application preferences therefore participated as
authoritative dimensions and density during initialization:
the first build could run against fabricated metrics, and
the correction cost a second build, layout, render and
framebuffer allocation. `desktop/window.rc` was only the
vehicle; the coupling lived in the construction order.

## 2. Reproduced problem (measured before the fix)

Controlled harness (temporary, not committed; tiny app
recording every build's viewport, services registration
once, release CPU backend):

| Scenario | Builds | First build viewport | Correct-size build | Services |
|----------|--------|---------------------|--------------------|----------|
| Headless: request 640x420, actual 1280x800 | 2 | 640x420 @ ~1ms | @ ~3-4ms | 1 |
| Native niri tiling: request 640x420, tile 954x1072 | 2 | 640x420 @ ~1ms | @ ~25ms | 1 |

Confirmed consequences: initial build/layout/render at
incorrect constraints (CONFIRMED), a visible wrong-size
first frame before the window reconfigures (CONFIRMED on
native Linux), duplicate startup rasterization and a
discarded first framebuffer (CONFIRMED). Not observed:
duplicate `services()` registration (exactly once,
VERIFIED), lost claimed state (state store persists across
the correction rebuild, VERIFIED). Peak RSS was unchanged
within noise after the fix (final larger buffer dominates);
the eliminated cost is one full build/layout/render pass
and one framebuffer allocation, not peak memory.

## 3. Alternatives evaluated

- **A. Eager initialization with correction (previous).**
  Zero restructuring, but keeps a fabricated first build.
  Rejected as the native contract.
- **B. Native-host-first initialization.** Create the
  window, obtain actual metrics, then construct the
  Runtime. Circularities found: the Linux host needs a
  frame for its XImage and size hints, the title/theme
  come from config, and GPU surface attach needs the
  frame — all resolvable by constructing the Runtime
  *inside* the host after window creation (hints move
  after construction; the background pixel comes from the
  configured theme). Event pumping before the Runtime
  exists must queue non-configure events for replay.
  Selected for Linux (primary acceptance environment).
- **C. Deferred surface initialization.** Build
  dimension-independent Runtime state first and delay
  Frame construction. Rejected: `Frame` is a non-optional
  owned field used throughout Runtime, diagnostics, the
  LayoutBuilder convergence loop and every test fixture;
  deferring it is a large state-machine refactor with no
  additional correctness over B for the native path.
- **D. Explicit initialization modes (selected, with B).**
  Two construction modes share one contract
  (`SurfaceMetrics`): native startup constructs against
  host-reported surface metrics; explicit offscreen
  construction (`Runtime::new`) uses the configured size
  by definition. No competing authority, no new lifecycle
  states, no API breakage.

## 4. Selected architecture

### Surface metrics contract

`SurfaceMetrics { physical_width, physical_height,
density }` is the single typed metrics value. It validates
(positive physical dimensions; finite density in `(0, 8]`)
before any allocation or application lifecycle effect.
Physical dimensions are authoritative for the render
target; logical dimensions derive by
`round(physical / density)` — the exact rule the frame
surface applies — clamped to at least 1. There is no
global viewport state: metrics flow host → constructor or
`Event::Resize` → frame → diagnostics snapshot →
`ctx.viewport()` (unchanged authority chain, KDX-R0 §2).

### Native startup (Linux, host-first)

```text
config (preference) -> window created at requested size
  -> mapped; bounded wait for the WM assignment
     (ConfigureNotify drain; non-configure events queued
     and replayed; XGetGeometry fallback; requested size
     as last resort, still corrected by the first resize)
  -> Runtime::new_with_surface_metrics(actual)
       frame at derived logical size, exact physical size
       applied before the first build
  -> font discovery, theme env, XImage, hints, clipboard
  -> GPU surface attach (no Resize dispatch: metrics are
     already exact) -> first render
  -> main loop (queued early events first)
```

Window-manager note: some managers first echo the
requested size and reconfigure milliseconds later
(observed under niri). An assignment equal to the request
is therefore trusted only after a 100ms quiet grace
window; a differing assignment is trusted once pending
events drain. Total wait is bounded by 1s. Worst-case
added startup latency on non-reconfiguring managers is
the grace window, paid once.

### Windows / macOS adapters

Same config-first host signature and explicit
`SurfaceMetrics` (physical = configured logical size,
density 1.0 — bit-identical frames to the previous
contract). These hosts still do not propagate resize
(DEFERRED to KCP.01B), so the requested size is the
actual surface by construction and no false claim is
made. A future geometry query slots into the same point.

### Android

Unchanged in this milestone (DEFERRED): the host still
constructs at configuration dimensions and corrects via
the content-rect `resize_physical_with_density` path,
which already uses exact physical metrics. Making
Android host-first needs the activity/window lifecycle
sequence and physical-device validation (mobile policy).

### Offscreen startup (unchanged semantics, documented)

`Runtime::new`, `render_app`/`--ppm`, benchmarks and test
fixtures construct at explicit dimensions with density
1.0 (or an explicit density override where a test
requires it). No native window is ever forced. Gallery
headless tests, screenshot and PPM paths are unaffected.

## 5. Configuration semantics (compatibility preserved)

`desktop/window.rc`, the parser fields and `App::size()`
are **not** removed in KCP.01A. Roles are now explicit:

| Field / API | Class | Semantics |
|-------------|-------|-----------|
| `width` / `height` | A preference (native) / D explicit size (offscreen) | Initial window-size request; authoritative only offscreen |
| `scale` | A preference | Requested integer density for desktop hosts until a host reports a measured density (KCP.01C) |
| `title` | A preference | Window title (consumed by hosts before Runtime construction) |
| `theme` / `font` | C rendering configuration | Theme resolution and typography family |
| `backend` | C rendering configuration | Frame backend preference |
| `dimensions()` / `with_dimensions()` / `App::size()` | A/D | Requested size accessors; documented as preferences (see rustdoc) |

Future deprecation of the size preference surface is a
separately approved change with a migration path; it is
not part of this milestone.

## 6. Coordinate contract and limitations

- Physical pixels: surface/render-target extents
  (`pixel_dimensions`), stored exactly, never reconstructed
  from rounded logical sizes during construction.
- Logical units: layout, widgets, `ctx.viewport()`, pointer
  coordinates. `logical = round(physical / density)`.
- Density is applied once per boundary (host dispatch,
  frame rasterization), as before (KDX-R0 §2).
- Representational limit (DEFERRED): `Event::Resize`
  carries logical size + density, so on the *resize* path
  (not construction) an odd physical size at density > 1
  can reconstruct a physical size off by at most
  `density - 1` px (e.g. 1000px @3x → logical 333 →
  physical 999). Exact at density 1. Construction via
  `resize_physical_with_density` is exact before the first
  build. Carrying physical metrics in the resize event is
  a KCP.01C candidate; layout coordinate types were not
  changed here.
- Linux logical derivation changed from `div_ceil` to the
  frame's `round` rule so initial construction and later
  resizes agree (no spurious rebuild); identical at
  scale 1, at most 1 logical px different at scale > 1 on
  some odd sizes.

## 7. Linux density finding (§17) — FIXED

Confirmed in code: the CPU `ConfigureNotify` branch
emitted `density: 1.0` while the native GPU branch
emitted `scale as f32`
(`platforms/linux/mod.rs`, pre-fix lines 479-496). With
`scale > 1` the same resize produced different logical
sizes per backend. Inseparable from the initialization
contract, so fixed here: all branches (initial geometry,
CPU resize, GPU resize) now derive metrics through the
single `linux_surface_metrics` conversion, pinned by unit
tests. This does not implement monitor/DPI discovery
(KCP.01C) and does not remove `scale` from configuration.

## 8. Lifecycle and safety guarantees

- Exactly-once services registration, claimed-state
  initialization and first build on the native path
  (regression-tested with counters).
- Invalid metrics fail before frame allocation, service
  registration or any application effect; zero-size
  (minimized/hidden) surfaces are rejected rather than
  allocated as fallback targets.
- No `BuildContext` is retained across the geometry wait;
  early X events are queued as owned values and replayed
  in order by the main loop (no drops, no duplicates:
  configure events consumed by the pump are not replayed).
- Drop order preserved: the Runtime local is declared
  after the X connection guard, so GPU teardown completes
  while the display is still open (SEC-08/H-09).
- New unsafe surface: `XGetGeometry` FFI declaration and
  the `ptr::read` XEvent duplication in the pump (both
  documented at the site; XEvent is plain-old-data).
  Failure paths (no X11 display, invalid metrics, protocol
  registration failure) return errors without panics.
- Removed now-unused `Frame::background` (its only caller
  was the old Linux startup order).

## 9. Initialization inventory (condensed)

| Path | Config source | Surface source | Density source | First build |
|------|---------------|----------------|----------------|-------------|
| Desktop (shared) | `Application::config()` / `App` | host window | host | at surface (Linux) / requested (Win/Mac today) |
| Linux CPU | same | `ConfigureNotify` pump (host-first) | `scale` via single conversion | actual size, once |
| Linux Vulkan | same | same + Xlib surface attach | same | actual size, once |
| Windows | same | creation size (no `WM_SIZE` yet) | 1.0 (unchanged) | requested = actual |
| macOS | same | creation size (no delegate yet) | 1.0 (unchanged) | requested = actual |
| Android | same | content rect (correction path) | activity density | configured, then corrected (DEFERRED host-first) |
| Headless / tests | explicit config | none (explicit size) | explicit (1.0 default) | explicit size |
| PPM export | config | none | 1.0 | explicit size |
| Widget Gallery | `GalleryApp::config()` 640x900 request | host surface | host | actual (verified native) |
| Runtime tests | literal configs | none | explicit | explicit size |

## 10. Validation (this milestone)

- New contracts: `tests/native_surface.rs` (9 tests:
  requested==actual, requested!=actual single build at
  actual, no-preference startup, explicit offscreen,
  fractional density odd physical sizes, invalid-surface
  rejection without app init, duplicate metrics, resize
  state preservation) + Linux metrics unit tests (2).
  The CPU/Vulkan equivalence test runs under
  `--features vulkan` (executed and passed in this
  environment; it skips loudly when no GPU is available).
- Native evidence (niri/Wayland session, XWayland host):
  harness requested 640x420 → 1 build at tiled 954x1072
  (before: 2 builds); Gallery Responsive lab requested
  640x900 → first frame at 954x1072 with correct metrics
  axes and adaptive grid, resize to 1337x1072 reflows
  (screenshots captured in-session; no physical pointer
  interaction claimed).
- Gates: workspace tests (1342 passed, 0 failed, 24
  ignored), clippy `-D warnings` (default and
  `--features vulkan`), rustfmt, `cargo +1.88 check
  --all-targets`, Windows-gnu cross-check. macOS code is
  inspection-only in this environment (no macOS target
  available); Android host crate is unchanged and not
  recompiled here (no Android target/device in this
  environment).

## 11. Remaining limitations (not KCP.01A scope)

- Windows `WM_SIZE`/`WM_DPICHANGED`, macOS resize
  delegate + `backingScaleFactor` (KCP.01B).
- Linux monitor discovery and fractional density;
  `scale` remains the desktop density source (KCP.01C).
- Physical metrics in `Event::Resize` for exact odd-size
  resizes at density > 1 (KCP.01C candidate).
- Android host-first construction (needs physical-device
  validation under the mobile policy).
- Native Wayland host.
