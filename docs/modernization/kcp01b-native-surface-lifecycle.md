# KCP.01B — Native Surface Lifecycle & Resize Propagation

Status: implemented; Linux natively verified, Windows and
macOS implemented and cross-compiled but not executed
(2026-12-17). Baseline: `cc7d4f2` (KCP.01A). Tags:
CONFIRMED, FIXED, VERIFIED, IMPLEMENTED BUT NOT NATIVELY
VERIFIED, NOT EXECUTED, DEFERRED, BLOCKED.

## 1. Confirmed defects entering this milestone

- **Windows could not be resized at all (CONFIRMED).**
  `STYLE` lacked `WS_THICKFRAME`/`WS_MAXIMIZEBOX`
  (`platforms/windows/mod.rs`), and no `WM_SIZE` handling
  existed: presentation stayed tied to the initial
  bitmap size forever (violated §9/§10 contracts).
- **macOS window was fixed-size (CONFIRMED).**
  `WINDOW_STYLE` lacked the resizable mask, no resize
  notification existed, and the initial `Size` was
  captured forever by the event-loop closure
  (`platforms/macos/mod.rs`): content metrics beyond the
  requested size were never observed.
- **Logical resize reconstruction (CONFIRMED, KCP.01A
  residual).** `Event::Resize { logical, density }`
  reconstructs physical size as `round(logical*density)`,
  off by up to `density-1` px on odd physical sizes.

## 2. Corrected lifecycle (all hosts)

One canonical application path exists for surface
changes, shared by every host and both backends:

```text
native host (ConfigureNotify / WM_SIZE+GetClientRect /
             contentRect+backingScaleFactor / content rect)
  -> SurfaceMetrics (actual physical size + density)
  -> Runtime::resize_surface
       exact physical resize (resize_physical_with_density)
       duplicate metrics: no rebuild, no render
       changed metrics: exactly one root rebuild (KDX-R0.6)
       suspended: merge rebuild for resume (M06.6)
  -> host presentation recreated at current dimensions
```

Conceptual states map onto existing mechanisms without a
new state machine: *created* (host constructs window),
*available* (valid metrics applied), *resized* (above),
*temporarily unavailable/minimized* (host skips
presentation and never constructs zero-sized targets;
application state, tasks and services untouched),
*restored* (next valid metrics reconcile and re-present),
*destroyed* (host loop exit ends the application; surface
and app lifetimes stay separate), *shutdown* (no native
event is dispatched into a dead Runtime: hosts own the
Runtime locally and callbacks end with the loop).

## 3. Windows implementation

- APIs used: `WS_THICKFRAME|WS_MAXIMIZEBOX` in `STYLE`
  (outer geometry still derived via `AdjustWindowRectEx`),
  `GetClientRect` (authoritative client extent — never
  outer rect, never packed lParam), `WM_SIZE`,
  `WM_DPICHANGED` + `SetWindowPos` (suggested rect),
  `InvalidateRect` repaint flow (unchanged).
- `size_transition(wparam, client_extent, scale)` is the
  pure classification: minimized or zero-client →
  suspend; otherwise apply `SurfaceMetrics` at the
  configured scale density. Unit-tested (5 cases).
- `WM_SIZE` applies via `Runtime::resize_surface`;
  duplicate notifications are discarded by the shared
  finish logic (no rebuild, no bitmap recreation).
- Presentation: `Bitmap` is boxed and recreated **in
  place** on actual change only — the window property
  keeps the same allocation, the old buffer drops with
  the assignment, and `StretchDIBits` always reads a
  bitmap matching the current frame (no stretch of stale
  frames, no out-of-bounds: `Bitmap::new` sizes from the
  resized frame). Allocation failure propagates as an
  error with normal drop-order cleanup (window property
  removed in `Window::drop` before `DestroyWindow`).
- Startup: Runtime is constructed before the window; a
  post-creation `GetClientRect` reconciliation applies
  the assigned client size through the same path, so no
  pending-metrics global state exists.
- `WM_DPICHANGED` minimum plumbing only: apply the
  suggested rectangle and reconcile geometry at unchanged
  density. The process declares no DPI-awareness context
  (pre-existing); per-monitor fractional density and
  pointer parity are KCP.01C. No awareness transition is
  attempted at runtime.
- **Status: IMPLEMENTED BUT NOT NATIVELY VERIFIED.**
  Cross-compiles (`x86_64-pc-windows-gnu`, current and
  1.88, clippy clean); no Windows execution available.

## 4. macOS implementation

- APIs used: resizable style mask bit; `contentRect`
  and `backingScaleFactor` getters; `isMiniaturized`;
  existing `NSBitmapImageRep`/`NSImage` presentation and
  the existing event loop (no delegate class, no new
  runtime abstraction, no polling timer).
- Mechanism (justified §16 alternative): the existing
  event loop now invokes the handler for every event
  (plus null-event iterations); the handler reconciles
  content metrics *before* converting each pointer
  event. A finished live resize (AppKit tracking ends
  inside `sendEvent`) is therefore applied on the next
  handler call through `resize_surface`, followed by
  `present` at the new point size. Minimized →
  presentation suspended, last image kept. Invalid/
  unavailable query → last surface and state kept.
- ABI (`contentRect` returns 32-byte `NSRect`): x86_64
  macOS uses the SysV sret form, arm64 returns in
  registers; each arch calls `objc_msgSend` with exactly
  that signature (documented at the site). Both arches
  cross-compile; the ABI path is **NOT EXECUTED** here.
- Pointer conversion now divides by the current
  effective density (backing scale), not the configured
  integer scale. `present` guards zero sizes.
- Backing-scale preparation (§19): density reported is
  the actual `backingScaleFactor` (fallback: configured
  scale when unusable); a scale change alone changes
  physical metrics and rebuilds. Complete monitor
  transition policy remains later KCP work; the loop
  reconciles on the next event (no timer).
- **Status: IMPLEMENTED BUT NOT NATIVELY VERIFIED.**
  Cross-compiles (`x86_64`/`aarch64-apple-darwin`,
  current and 1.88, clippy clean on x86_64); not executed.

## 5. Linux regression (reference host)

Host-first startup, 100ms grace + bounded fallback,
event replay, shared `linux_surface_metrics` conversion
and SEC-08/H-09 drop order are unchanged. The
`ConfigureNotify` branches now apply exact physical
metrics through `resize_surface` (same logical results
at scale 1; exact at scale > 1). Measured under niri
(release harness, requested 640x420): startup 1 build at
954x1072; width resize → build 2 (1145x1072); identical
repeat → no build; height resize → build 3 (1145x534);
width restore → build 4 (1912x534); VmHWM 6.0MB.
Gallery Responsive lab verified at 954x1072 (startup),
914x480 short/wide (H Medium, Landscape 1.90, no
clipping/stretch), restored 1912x1072. Niri in this
environment has no minimize action: minimize/restore
visual acceptance on Linux is **NOT VERIFIED** (Runtime
suspension semantics are test-covered).

## 6. Android compatibility

Unchanged by design (KCP.01G owns host-first migration):
content-rectangle updates with fractional activity
density keep flowing through `resize_physical_with_density`.
The shared Runtime API change is additive
(`resize_surface`); the standalone host crate recompiles
against it (`aarch64-linux-android` check clean).
No device execution in this environment (**NOT EXECUTED**,
mobile policy).

## 7. Tests and validation

- Runtime contracts (`tests/native_surface.rs`, +7):
  grow/shrink exact, width-only, height-only, duplicate
  skip, density-change same-physical, exact odd physical
  vs documented `Event::Resize` reconstruction,
  repeated cycles with state/services exactly once,
  sub-logical surface rejection.
- Host translation units: Windows `size_transition`
  (5 tests, Windows-only execution), macOS
  `metrics_from_content` (5 tests), Linux metrics (2,
  existing).
- Gates: workspace tests 1349 passed / 0 failed / 24
  ignored; clippy `-D warnings` clean on host (default
  and `--features vulkan`), `x86_64-pc-windows-gnu`, and
  `x86_64-apple-darwin`; rustfmt clean; `cargo +1.88
  check --all-targets` clean on host, windows-gnu and
  both apple-darwin arches. Windows/macOS unit tests are
  compiled for their targets but **NOT EXECUTED** here.

## 8. Platform acceptance matrix

| Capability | Linux | Windows | macOS | Android |
|---|---|---|---|---|
| Native startup metrics | VERIFIED | NOT EXECUTED | NOT EXECUTED | DEFERRED (existing correction) |
| Native resize implementation | VERIFIED | IMPLEMENTED, NOT EXECUTED | IMPLEMENTED, NOT EXECUTED | existing, unchanged |
| Resize event propagation | VERIFIED (niri) | NOT EXECUTED | NOT EXECUTED | existing, unchanged |
| Surface suspension | logic VERIFIED (tests); minimize visual NOT VERIFIED | IMPLEMENTED, NOT EXECUTED | IMPLEMENTED, NOT EXECUTED | existing |
| Surface restoration | VERIFIED (resize back) | NOT EXECUTED | NOT EXECUTED | existing |
| Presentation resource resize | VERIFIED | IMPLEMENTED, NOT EXECUTED | IMPLEMENTED, NOT EXECUTED | existing |
| State preservation | VERIFIED | shared-path tests only | shared-path tests only | unchanged |
| Density event plumbing | scale unified VERIFIED; discovery DEFERRED | geometry plumbing IMPLEMENTED; policy DEFERRED | backing scale queried IMPLEMENTED; policy DEFERRED | fractional existing |
| Compile validation | VERIFIED | VERIFIED (cross, 1.88 too) | VERIFIED (cross x2 arches, 1.88 too) | host crate VERIFIED (compile) |
| Native runtime validation | VERIFIED | NOT EXECUTED | NOT EXECUTED | NOT EXECUTED |
| Native visual acceptance | VERIFIED (Gallery) | NOT EXECUTED | NOT EXECUTED | NOT EXECUTED |

## 9. Remaining scope for KCP.01C

- Exact physical dimensions across `Event::Resize`
  (carry physical metrics in the event or retire the
  logical path for native hosts).
- Fractional density policy: Linux monitor/DPI
  discovery, Windows DPI-awareness context (per-monitor
  v2) and `GetDpiForWindow` density, macOS
  monitor-transition policy.
- Pointer coordinate parity with fractional density on
  Windows/macOS.
- Rounding contract unification (logical derivation).
- Native Windows/macOS execution and visual acceptance.
