# KCP.01D — Linux Native Display Discovery & Dynamic Scaling

Status: implemented and validated on this machine's
Wayland/XWayland session; native X11 session and
multi-monitor fractional scaling **NOT VERIFIED**
(2026-12-17). Baseline: `6e5cdca` (KCP.01C, pushed).
Tags: CONFIRMED, FIXED, VERIFIED, IMPLEMENTED BUT NOT
NATIVELY VERIFIED, NOT AVAILABLE, NOT VERIFIED, DEFERRED.

## 1. Baseline reconciliation (owner §2)

- KCP.01C landed **6 commits** (`b13d1e8`, `517da1a`,
  `b0b22d8`, `9bea4f1`, `0ed60e9`, `6e5cdca`), not seven;
  the previous final report's "seven" was a miscount.
- Test delta 1349 → 1358 is **+9 executed** on this host
  configuration (native_surface +7, surface clip unit
  +1, Linux pointer unit +1). Two further tests were
  authored for Windows/macOS targets only (compile-
  checked, not executed here), which the report folded
  into "+11 new". Both counts are now stated separately.

## 2. Verified environment

Arch Linux, **Wayland session (niri) with XWayland**
(`XDG_SESSION_TYPE=wayland`, `DISPLAY=:0`). Two outputs
reported through XWayland's RandR: `eDP-1` 1920x1080+0+0
(primary, 340x190mm) and `HDMI-A-1` 1920x1080+1920+0
(530x300mm), compositor scale 1 on both. `libXrandr.so.2`
and `Xrandr.h` present; RandR server ≥1.5 (monitors API
works). `_XSETTINGS_SETTINGS`: **absent**. Resource
database: `Xft.dpi: 96` present. No native-X11 session is
available in this environment.

## 3. Concepts (kept distinct)

Panel resolution ≠ output mode ≠ physical mm ≠ physical
PPI ≠ user-selected UI scale ≠ font DPI ≠ X11 screen
geometry ≠ RandR monitor geometry ≠ XWayland logical
space ≠ window client geometry ≠ drawable surface ≠
logical viewport ≠ work area. The code uses exactly two
of these as authorities: the drawable surface (X11
ConfigureNotify geometry → `SurfaceMetrics`) and the
resolved effective density (§5). Monitor geometry is
selection/diagnostics input only; physical mm/PPI are
not retained (they must never derive UI density).

## 4. APIs selected (official headers inspected)

| API | Source | Version needed | Purpose here |
|---|---|---|---|
| `XRRQueryExtension`, `XRRQueryVersion` | Xrandr.h (libXrandr) | server ≥1.5 for monitors | capability gate |
| `XRRSelectInput` (root, masks 0b111) | randr.h | 1.2+ events | event-driven refresh |
| `XRRGetMonitors` / `XRRFreeMonitors` | Xrandr.h | 1.5 | active monitor snapshot (owned copies) |
| `XGetAtomName` / `XFree` | Xlib.h | — | monitor names |
| `XResourceManagerString` | Xlib.h | — | `Xft.dpi` hint |
| `XGetWindowProperty` (`_XSETTINGS_SETTINGS`) | XSettings spec | — | scaling factor |
| `XTranslateCoordinates` | Xlib.h | — | **not needed**: `XConfigureEvent.x/y` are already root-relative |

EWMH `_NET_WORK_AREA` is intentionally unused: it is a
single global rect, not a verified per-monitor work
area, and nothing in the contract needs it.

**Library loading:** `libXrandr.so.2` is loaded with
`dlopen` at runtime (same pattern as the Vulkan loader);
there is no link-time dependency. Missing library,
missing symbols, missing extension, or server < 1.5 all
degrade to the documented fallbacks — the app always
starts. The handle is never `dlclose`d during the host
lifetime (documented, mirrors the loader policy).

## 5. Monitor selection and density policy

Selection is largest intersection area between the
window's root rect (last `ConfigureNotify` x/y/w/h) and
each active monitor, computed in `i128` (full-range
`i32` geometry cannot overflow). Ties resolve to the
primary monitor, then the lowest index; no intersection
falls back to primary, then first. Deterministic; no
hysteresis (no flapping observed or needed — selection
changes require geometry changes, and identical metrics
deduplicate downstream).

Density precedence (resolved once at startup and on
RandR change events only):

1. **Explicit override** — `AppConfig` scale supplied via
   parser key, `with_scale`, or `App::scale` (new
   explicitness tracking; the implicit default no longer
   masquerades as an override). Provenance
   `ExplicitOverride`.
2. **XSettings `Gdk/WindowScalingFactor`** — the
   compositor's effective UI scale where published.
   Provenance `XSettings`. (Absent in the reference
   environment; parser is synthetic-tested only.)
3. **Xft.dpi hint** — resource-database dpi / 96, sane
   range gated. Provenance `FontDpiHint` — an estimate,
   never labeled detected scale. In the reference
   environment this yields 1.0, matching the compositor.
4. **Fallback 1.0.** Provenance `Fallback`.

Rejected: physical panel DPI from mm sizes (a 163-PPI
panel at UI scale 1 must not become density 1.7), and
treating Xft.dpi as measured compositor scale without
the provenance label. An explicit-but-invalid scale
(>8) falls through the chain rather than being clamped.

Transitions: RandR screen/crtc/output-change
notifications refresh the snapshot (no polling, no
background thread). A density change applies through
`resize_surface` (rebuild once, physical extent kept);
a monitor-identity-only change updates diagnostics for
the next build without rebuilding. Disconnect of the
current monitor re-selects deterministically on the
next event; queries that fail keep the last snapshot.

## 6. macOS pointer observation (owner §6) — CONFIRMED defect, correction deferred to KCP.01F

Source inspection of `platforms/macos/mod.rs`
(`pointer_position`, as changed in KCP.01B): AppKit's
`locationInWindow` reports **points** — the window's
logical coordinate system — and post-01B the frame's
logical size equals points (`physical = points ×
backingScaleFactor`, `logical = physical / density =
points`). Dividing points by the backing density
therefore **double-converts**: on a Retina-class
display (backing 2.0), a click at points (400, 300) in
an 800x600pt window converts to logical (200, 150) and
hit-tests at the quarter position instead of the center.
Pre-01B this was consistent (frame logical was
config-sized and the divisor was the config scale);
01B changed the frame's logical space to points but
kept a division.

- **Violated invariant:** pointer and layout must share
  one logical coordinate contract (KCP.01C §15).
- **Reproduction:** source-level (no macOS execution
  available here): `pointer_position` divides AppKit
  points by `current_density`; the correct conversion
  is points → logical identity (with the existing Y
  flip), i.e. no density division.
- **Status:** recorded for owner review per §6; **not
  fixed in KCP.01D** (Linux-scoped milestone). The
  KCP.01C macOS pointer unit test pins the current
  (defective) conversion and must be corrected with the
  fix in KCP.01F. Cross-compilation is unaffected.

## 7. XWayland correctness

XWayland already applies the compositor's scaling to
X11 surfaces: window geometry, `ConfigureNotify` sizes
and pointer coordinates arrive in the same X11
logical space, so a density of 1.0 in that space is
coherent — Kairux must not scale twice. In this
session (compositor scale 1) RandR exposes both outputs
with real mode sizes in X11 space, no XSettings exists,
and `Xft.dpi=96` yields the coherent 1.0 hint. With a
fractionally-scaled compositor, XWayland hides the
compositor scale from X11 clients: no X11 API in scope
reconstructs it per-monitor. That is a documented
capability gap (fallback/hint), not something discovery
can paper over. Native Wayland (wl_output +
fractional-scale protocols) is the complete answer and
is explicitly out of scope here; no Wayland client was
implemented.

## 8. FFI and ownership invariants

- `MonitorInfoRaw` layout asserted `size_of == 56` at
  compile time (LP64 X11 ABI, verified against the
  system `Xrandr.h`).
- `XRRGetMonitors` array and per-monitor `outputs` are
  released exactly once by `XRRFreeMonitors` after all
  fields are copied; atom-name strings copied then
  `XFree`d once; XSettings property buffer copied into
  a `Vec` then `XFree`d once. No borrowed native pointers
  survive any call.
- `XResourceManagerString` result is connection-owned
  and only read/copied.
- Queries run synchronously at startup (a handful of
  round trips; harness first-build elapsed stayed
  ~9-10ms end-to-end) and on RandR events only. No
  per-frame or idle native queries exist.

## 9. Validation

- New unit tests (9): monitor selection (largest area,
  negative origins, vertical stack, ties/primary,
  extremes without overflow), density precedence and
  fall-through, Xft parsing, XSettings parsing in both
  endians plus garbage safety. (All deterministic and
  synthetic where required; none presented as physical
  multi-monitor proof.)
- Native (this session, XWayland/niri, two real
  outputs): Gallery startup without explicit scale →
  `Density source: FontDpiHint · monitor: eDP-1`,
  surface 954x1072 @1.00; window moved to HDMI-A-1 →
  diagnostics show `monitor: HDMI-A-1` at 1720x1072
  after the next resize rebuild; explicit `scale = 2`
  harness config → single build at logical 477x536,
  density 2. Screenshots captured in-session.
- Gates: workspace tests, clippy `-D warnings` (host
  default + vulkan, windows-gnu, apple-darwin x86_64),
  rustfmt, rustdoc, `cargo +1.88 check --all-targets`
  (host, windows-gnu, apple x86_64 + aarch64), Android
  host crate check. Windows/macOS/Android execution and
  native-X11/multi-monitor-fractional sessions remain
  **NOT VERIFIED**.

## 10. Remaining scope (KCP.01E+)

- Windows per-monitor DPI awareness/policy (01E);
  macOS backing-scale transitions and the §6 pointer
  correction (01F); Android host-first migration (01G);
  `window.rc` generation removal (01H).
- Native X11 session validation; XWayland fractional
  compositor scales (needs Wayland-native host decision);
  physical pointer interaction acceptance.
