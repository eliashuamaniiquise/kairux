# Changelog

All notable changes to the framework are recorded here.
The format follows Keep a Changelog; versions are
pre-1.0 (`0.0.x`) and the distributed revision is pinned
in `release.toml`.

## [0.0.3] — local candidate (not yet distributed)

Prepared for the coordinated 0.0.3 milestone. The public
distribution pin remains `31c1440` (version 0.0.2) until
this candidate is published and the canonical metadata
commit is updated; do not depend on 0.0.3 contents from
the public SDK yet.

Highlights since 0.0.2:

- Spatial foundations: `core::spatial` vectors/matrices/
  quaternions, `Affine3D`, projection/view, robust
  orientation predicates (KMF.9/KMF.10A).
- Mesh resources, flat `SpatialScene`, prepared packets
  with conservative bounds and frustum classification
  (KGA.1); generational handles with content revisions
  and fail-closed exhaustion (KGA.2).
- Camera + viewport mapping, picking rays, resource-
  backed picking with watertight narrow phase and
  budgets (KGA.3); production indexed Vulkan rendering
  with depth, face policy, and a Gallery readback
  bridge (KGA.4, experimental).
- Adaptive tessellation (sagitta arcs), covector-correct
  affine gradients, spatial GPU coverage banding.
- Typography: canonical normalization, itemization,
  GSUB/GPOS, full UAX #9 bidi (conformance suites).

Source-breaking changes requiring migration:

- `OpacityMask::Gradient` gained a `Transform2D` field
  (bind both fields in exhaustive matches).
- `LayoutConfig` gained `paragraph_direction`
  (use `..Default::default()` in literals).
- `TextAlign::Start/End` are logical in RTL paragraphs
  (previously rendered in the wrong order).
- `Mat3::inverse` corrected for non-symmetric matrices
  (adjugate transpose); results for shear/sheared
  linears change (now correct).
- `PreparedInstance` gained `mesh_revision`;
  `PreparedScene` gained `store_id`.
- `PickBudgets` gained `max_t`; use the camera-derived
  per-ray range for far-plane consistency.

## [Unreleased]

Work since the distributed revision
(`31c1440c10a6d43626f122920443e26a5c7390d2`, SDK 0.0.2).
This section is not a release; do not depend on its
contents until the distribution pin is advanced.

### KPA-II.9H — external audit remediation
- Toolchain pinning (`rust-toolchain.toml`, CI explicit
  versions, non-blocking rolling-stable job).
- Frame test-module layout fixed for clippy; font
  discovery traversal bounded against symlink cycles.
- Adversarial font-parser tests (truncation/mutation
  sweeps, composite-glyph self-reference).
- Rustfmt gate is now blocking (tree formatted with the
  pinned toolchain; generated Unicode tables excluded).
- README capability statements reconciled; new SECURITY,
  CONTRIBUTING and CHANGELOG documents.

### KPA-II.8 — integrated execution
- Layout-cache entry limit raised (16,384 → 262,144;
  64 MB byte budget unchanged): localized-update
  allocations at ~30k nodes drop ~297k → ~30k per render.
- Scroll-blit profitability now uses exact union area;
  matcher generalized to effective (layout+transform)
  positions and group layers.

### KPA-II.7 — compact View representation
- `View` 672 → 576 bytes: boxed `TextField` payload and
  u32-packed `Content::Box` lengths (−14 % live bytes on
  wide-tree builds at identical allocation counts).

### KPA-II.6 — Vulkan decomposition
- `creation.rs` / `prepared.rs` extracted from the Vulkan
  backend monolith (behavior unchanged, checksums identical).

### KPA-II.5 — CPU primitive fast paths
- Axis-aligned straight strokes (butt/square caps) route
  through filled rectangles, pixel-identical (horizontal
  raster 2.90 → 1.92 ms @1000 in fixture).

### KPA-II.4B — exact scroll reuse
- Compositor rounded fills take the span path under pure
  integral translations (root-caused a 7,761 px / Δ40
  discrepancy); CPU scroll-blit with command-equivalence
  verification and damage repair (fixture total
  2,451 → 275 µs, pixel-exact).

### KPA-II.4 — content/position research
- Prototype evidence and eligibility analysis for scroll
  reuse (see `docs/modernization/kpa2-architecture-audit.md`).

### KPA-II.3 — typography architecture
- Capability inventory, bidi/itemization/shaping designs
  and the KTE.1–KTE.10 sequence
  (`docs/modernization/typography-architecture.md`).

### KPA-II.2 — layout restoration measurement
- Existing restoration retained on evidence; permanent
  measurement fixture added.

### KPA-II.1 — unified fingerprint
- Single-pass layout+paint fingerprint traversal with
  independent identities and exact legacy hash values.

### KPA-II.0 — architecture audit
- Engine map, confirmed problems P1–P8 with evidence,
  workload matrix and reproduced baseline
  (`docs/modernization/kpa2-architecture-audit.md`).

### Widget Gallery Engine Labs
- Eight interactive diagnostics laboratories over live
  FrameStats/DiagnosticsInfo/RuntimeSnapshot data
  (performance, scroll reuse, CPU graphics, Vulkan,
  runtime, layout, typography, memory).

### M10.2 — native clipboard providers
- Android ClipboardManager provider and X11 CLIPBOARD
  selection provider behind the existing
  `ClipboardService` (bounded, no polling, no logging).

### M10.1 — Windows acceptance preparation
- Validation procedure and blockers recorded; GNU/gnullvm
  compile checks and pure translation tests green
  (physical Windows/MSVC acceptance still pending).

### R06.2 — integer translation fast path
- Canvas fills under pure integral translations take the
  span path (translated-canvas raster 5.16 → 0.40 ms in
  fixture), pixel-identical to identity rendering.
