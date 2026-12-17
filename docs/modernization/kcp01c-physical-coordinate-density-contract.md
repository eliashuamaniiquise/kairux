# KCP.01C — Physical Coordinate & Density Contract

Status: implemented and validated; Linux native-verified,
Windows/macOS cross-compiled (2026-12-17). Baseline:
`6f324e0` (KCP.01B). Tags: CONFIRMED, FIXED, VERIFIED,
IMPLEMENTED BUT NOT NATIVELY VERIFIED, MITIGATED,
NOT VERIFIED, DEFERRED.

## 1. Canonical equations

```text
logical_width  = physical_width  / density
logical_height = physical_height / density
logical_pos    = physical_pos / density
physical_pos   = logical_pos * density
```

Physical surface dimensions are authoritative for every
physical resource allocation and are stored exactly.
Logical dimensions are derived for layout. Physical
dimensions are never reconstructed from rounded logical
values when the originals are available — native hosts
report `SurfaceMetrics` and apply them through
`Runtime::resize_surface` (KCP.01B); the legacy
`Event::Resize` logical path remains only as a documented
compatibility route (see §5).

## 2. Coordinate inventory (condensed, verified in source)

| Representation | Owner | Type / unit | Origin & axes | Conversion / rounding | Overflow |
|---|---|---|---|---|---|
| Native window coords | each host FFI | OS-native (px or pt) | client origin, host-defined Y | host converts once | OS-bounded |
| Drawable client coords | hosts (`GetClientRect`, `contentRect`, X11 geometry) | physical px (pt on macOS) | client top-left (AppKit: bottom-left points) | → `SurfaceMetrics` | validated positive |
| Physical surface px | `engine::Surface`, backends | `usize`, exact | buffer top-left, +x/+y | allocation authority | `checked_mul` before alloc |
| Logical viewport | frame layout space, `DiagnosticsInfo`, `ViewportInfo` | integer logical px (`f32` field fed from integers) | frame top-left | `round(physical/density)` | logical ≥ 1 enforced by `SurfaceMetrics::validate` |
| Layout coords | `engine::layout`, `BoxConstraints` | integer logical px | parent top-left | allotments from logical viewport | saturating in places, tested |
| Component-local | layout arrange | integer logical px offsets | parent origin | subtraction | — |
| Pointer coords | `Event::Pointer*` | `usize` logical px | frame top-left | hosts: `floor(physical/density)` (see §6) | `usize::MAX` sentinel outside |
| Text/caret | typography layout | f32 logical advances/positions | line origin | measured at density, positions `/density` | size validated ≤4096 |
| Damage bounds | frame damage tracking | logical i32 rects; device rects i32 px | frame origin | filter in logical space both sides; blit strips floor/ceil | clamped to viewport |
| GPU viewport/scissor | Vulkan backend | physical px (`f32` viewport extent) | target top-left | full physical target; geometry pre-scaled | extent clamped to surface caps |
| Spatial viewport | `core::camera::Viewport` | f32 logical rect + u32 physical + f32 density (stored together) | camera convention (KGA.3) | density applied once in mapping fns | non-finite → `None` |
| NDC | projection | f32 in [-1,1] | standard | unchanged (KGA.3) | — |

Duplicated conversions found were all host-side pointer
conversions (now single helpers per host, §6) and the
legacy `Event::Resize` reconstruction (§5). No second
metrics authority exists.

## 3. Confirmed defect: empty scaled clip — FIXED

- **File/symbol:** `lib/src/engine/surface.rs`, `Clip::scaled_f32`.
- **Invariant violated:** a non-empty logical clip must
  never scale to an empty physical clip.
- **Reproduction:** 1px-wide clipped container at x=10,
  density 0.75: endpoint rounding scaled [10,11) to
  [8,8) and the content vanished (`clipped_sliver_survives_sub_unit_density`
  failed before the fix).
- **Correction:** endpoint rounding retained, plus the
  non-empty coverage guarantee — a collapsed axis expands
  from `floor(min × density)` to cover the origin+size
  fill extent of the same bounds.
- **Rejected alternative (evidence):** full floor/ceil
  clip expansion broke `scroll_blit` pixel identity
  (`resize_and_density_gate_blit`: blitted frame must be
  pixel-identical to a full render). The guarantee
  changes pixels only in the previously-invisible case
  and keeps that contract intact.
- **Regression evidence:** integration repro test + unit
  tests for axis scaling; `scroll_blit` suite green.

## 4. Logical representation decision (Option A)

Integer logical viewport dimensions are preserved, with
exact physical dimensions stored independently
(alternatives B/C/D evaluated). Rationale: layout,
hit testing, damage and diagnostics already share the
integer logical contract coherently (pointer and layout
observe identical coordinates); fractional viewport
values would diverge from integer layout allotments for
no correctness gain in allocation (physical is already
exact on native paths). Floating-point logical
coordinates remain where they already exist and are
needed: text advances/positions, transforms, spatial
math. No layout type migration was performed.

**Error bounds.** Representation error of the integer
logical size is ≤ 0.5 logical px per axis
(`|round(p/d) − p/d| ≤ 0.5`). The legacy logical resize
path reconstructs physical size with error
`|round(round(p/d)·d) − p| ≤ d/2 + 0.5` physical px
(e.g. ≤1px at d=1... exact at d=1; 1px observed at
1273px/d=2; ≤4.5px bound at d=8). Native paths
(`resize_surface`, construction, Android direct physical
resize) have **zero** physical error by construction.

## 5. Resize equality and legacy path

- `resize_surface` deduplicates on the full triple
  (logical, physical, density): physical-only changes
  with identical rounded logical size rebuild (tested:
  1273x801@2 → 1274x802@2, same logical 637x401);
  density-only changes rebuild; identical metrics are
  no-ops (2000 duplicates measured at ~50ns each).
- `Event::Resize` is now documented (enum + variant) as
  the legacy logical compatibility path that cannot
  recover unknown original physical dimensions. No
  native host dispatches it anymore (verified by grep:
  Linux/Windows/macOS use `resize_surface`; Android uses
  exact `resize_physical_with_density` directly).
- Android migration to `resize_surface` was evaluated
  and **deferred to KCP.01G**: its resize flow interleaves
  keyboard/inset reconciliation before its timed rebuild,
  so swapping the call would rebuild with stale insets —
  not a minimal, safely-verifiable adapter here. Its
  current path is already physical-exact.

## 6. Rounding policy (operation-specific)

| Operation | Rule |
|---|---|
| Logical size derivation | `round(physical / density)` (halves away from zero), ≥1 via validation |
| Physical allocation from logical (legacy/offscreen) | `round(logical × density)` |
| Fill geometry endpoints/sizes | `round(value × density)` per endpoint/size (shared edges) |
| Clip scaling | endpoint rounding + non-empty coverage guarantee (§3) |
| Damage filter | logical-space both sides; blit strips already floor/ceil |
| Pointer conversion | `floor(physical / density)` at the host boundary, once (Linux helper, Windows scale division, macOS points/density, Android `physical_to_logical` floor) |
| Classification | integer logical viewport + integer container allotments (KDX-R0, unchanged) |
| Text positioning | f32 advances measured at density, positions divided back — no integer truncation |

## 7. Host pointer contracts

- **Linux:** single `logical_pointer` helper (extracted
  in this milestone) shared by button and motion paths;
  density is the same `scale` the surface metrics carry.
  Tested native at scale=2 (954x1072 tile → logical
  477x536, one build). Physical pointer *interaction*
  remains **NOT VERIFIED** (no injection in this env);
  conversion is unit-tested.
- **Windows:** `pointer_position` divides packed client
  coords by the configured scale — identical to the
  surface density by construction (WM_DPICHANGED keeps
  density unchanged). Unit tests added (Windows-only
  execution). Client coords may be DPI-virtualized while
  no awareness context is declared — pre-existing,
  KCP.01E owns the policy.
- **macOS:** AppKit points are logical at density 1;
  conversion divides points by the current backing
  density once, with the AppKit Y-flip preserved.
  Unit tests added; execution pending.
  **Superseded by KCP.01D §6:** that division is a
  confirmed double conversion — post-KCP.01B the frame
  logical space *is* points, so dividing by backing
  scale misplaces hits by that factor. Correction owned
  by KCP.01F; see `kcp01d-linux-display-discovery.md`.
- **Android:** MotionEvent physical coords minus content
  offset, divided by fractional activity density with
  floor — single conversion site set, unchanged.

No host divides by density twice; no host treats AppKit
points as physical pixels.

## 8. Cache and backend coherence

- Layout cache keys already include `density.to_bits()`
  (verified) — no cross-density reuse.
- `Frame::after_resize` invalidates incremental caches
  and hit/detector/scroll/text areas on any
  (logical, physical, density) change.
- Glyph cache keys carry the raster size (logical size
  scaled by density at call sites); density changes
  select different raster sizes except indistinguishable
  sub-pixel sizes at tiny font sizes. Typography
  behavior otherwise unchanged; logical font size does
  not vary with density.
- Vulkan: swapchain extent passes through
  `clamp_extent` against surface capabilities (never
  assumes the requested extent); viewport is the full
  physical target; geometry uses the same `scaled_*`
  helpers as CPU. CPU/GPU metric equivalence test
  passes under `--features vulkan`.
- Spatial `Viewport` already stores (logical rect,
  physical size, density) together; no double density
  application found; no changes made.

## 9. Validation

- New regression coverage (11 tests): clip sliver at
  0.75, physical-only dedup, density/size preservation
  matrix (11 densities × representative sizes incl.
  1273x1071, 1919x1079, 3840x2160 spot checks), overflow
  rejection without allocation, tiny density 0.1,
  suspended resize reconciles on resume, adjacent-button
  hit testing after fractional resize, clip axis units,
  Linux/Windows/macOS pointer units.
- Native: Gallery Responsive lab shows the physical
  surface line (`954×1072 physical @ 1.00`); harness at
  scale=2 built once at logical 477x536 over a 954x1072
  tile; resize bench: 2000 duplicates ≈103µs total,
  200 alternating physical-only resizes = 200 rebuilds.
- Gates: workspace 1358 passed / 0 failed / 24 ignored;
  clippy `-D warnings` clean on host (default + vulkan),
  windows-gnu, apple-darwin x86_64; rustfmt clean;
  `cargo +1.88 check --all-targets` clean on host,
  windows-gnu, apple x86_64 + aarch64; Android host
  crate check clean. Windows/macOS/Android execution
  **NOT EXECUTED** in this environment.

## 10. Remaining scope (KCP.01D)

- Linux monitor/density discovery (XRandR/Wayland host
  decision) and monitor transitions (01D); Windows
  per-monitor DPI awareness (01E); macOS backing-scale
  transitions/monitor policy (01F); Android host-first
  migration (01G); `window.rc` generation removal (01H).
- Physical pointer interaction acceptance on a host
  with injection; Windows/macOS native execution.
