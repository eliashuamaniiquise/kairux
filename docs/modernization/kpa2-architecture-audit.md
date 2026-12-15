# KPA-II.0 — Integrated Engine Architecture Audit

Evidence-first audit of the current framework (HEAD `bf9524e`).
Scope: source inspection plus focused measurements on existing
fixtures. No production refactoring in this increment. The
9.0–9.5/10 assessment is a planning objective defined by the
capability criteria in §7, not a measured ranking.

## 1. Architecture map (from source)

One Runtime (`lib/src/runtime/`, ~11.5k lines) owns the
`StateStore`, reactive subscriptions, retained regions, event
dispatch, the frame scheduler (`FrameScheduler`), and the task
hub. Applications rebuild `View` trees (`lib/src/core/view.rs`,
2047 lines); the engine (`lib/src/engine/`, ~35.7k lines)
layouts them (`layout.rs`, `layout_cache.rs`), composes them
into a `DisplayList` (`compositor.rs`, 1412 lines), and executes
on the CPU rasterizer (`backend/cpu.rs`, `painter.rs`,
`raster/`, `effects/`) or the own Vulkan backend
(`backend/gpu/mod.rs`, 8972 lines, incl. `vulkan/pipeline.rs`
2356 lines). Typography (`lib/src/typography/`, ~11k lines)
shapes and rasterizes glyphs into the shared glyph cache
consumed by both backends. Widgets (~19k lines) are builders
over `View` content; editing (`lib/src/editing/`) owns text
controllers and the single `ClipboardService`.

Frame flow per executed frame: build (Runtime) → measure/
arrange with layout cache → damage computation over node
bounds by path identity → paint-key check
((layout hash, paint hash, font generation, pressed, scroll
hash)) → composition walk → backend execution (partial when
eligible; full-frame reuse when the key matches and damage is
empty). There is no second visual tree, Runtime or cache
system; the lists above are the whole map.

## 2. Strengths to preserve (verified)

- **Localized damage**: changed-text frames raster in ~38 µs
  (partial plan); identical frames reuse wholesale (0 raster).
- **Regional builds**: M08.2 evidence stands (retained
  animation 0 root + 29 regional builds vs 29 root before).
- **Layout cache**: incremental layout at 1280×720 measures
  0.009 ms cached vs 0.023 ms reference on the bench scene.
- **No DisplayList clone on the hot path**: retention keeps
  only count/byte scalars (KPA-06A); partial execution replays
  from the fresh list.
- **GPU retained layers**: content-keyed
  (`hash + width + height + format`), bounded 32 entries in a
  256 MB target pool, filterless/backdrop-free only.
- **Scratch reuse + SIMD**: blur/shadow scratch pools in the
  CPU backend; AVX2/NEON runtime-detected kernels in
  `effects/blur.rs`/`mask.rs` with scalar parity fallbacks.
- **Glyph cache**: slab + LRU (`typography/cache.rs`); warm
  GPU glyph bench re-renders at 0.016 ms median.
- **R06.2 fast-path consolidation**: integral translations
  share the identity span path pixel-exactly.

## 3. Confirmed problems (evidence-linked)

### P1. Two full-tree hash traversals per frame, unconditional — RESOLVED in KPA-II.1
(fused `fingerprints()` walk; legacy hash values preserved
exactly, verified by golden-value tests. Frame-level reuse
overhead measured −26 % at 100 nodes and −38 % at 1,000 wide
nodes; deep trees are layout-dominated. Remaining cost is
the SipHash paint mixing itself.)
`Frame::render` computes `layout_hash()` and `paint_hash()`
(recursive walks over every node, `core/view.rs:838/1756`)
plus bounds-based damage — three O(n) traversals before the
reuse check can even succeed. The bench's reused-frame cost
(0.037 ms median for a 33-command scene) scales with tree
size, not with change size. Candidate: one combined
traversal, or memoized hashes for retained subtrees.
Impact: every frame. Risk: low (hash values are internal;
must stay collision-equivalent in behavior).

### P2. `View` is 672 bytes per node (structural) — REDUCED in KPA-II.7 to 576 B
`Content::TextField` payload (~168 B, sized the whole enum)
is now boxed, and `Content::Box` lengths are packed u32
sentinels (96 -> 24 B): `View` 672 -> 576 B (−14 %) at
identical allocation counts in build probes (live bytes
−14 % on wide trees). Boxing the semantics descriptor was
rejected: +1 allocation per described node outweighs the
inline saving on text-heavy trees. Field reordering was
rejected: rustc already packs the struct (measured waste
<2 %).
Measured `size_of`: `View` 672 B, `Content` 168 B,
`DrawCommand` 144 B. Every root rebuild allocates a fresh
tree of these plus per-node children vectors and strings.
Regional builds bound the damage; root-heavy apps pay the
full churn. Candidate: field-size audit (which inline fields
dominate; semantics/overlay payloads are `Option` boxes in
places already). Impact: allocation/memory on rebuild-heavy
workloads. Risk: medium (core type, wide API surface).

### P3. Paint-key binding invalidates reuse on any geometry change; CPU has no layer-content cache — INTEGRATED in KPA-II.4B (bounded)
Root cause of the shadow discrepancy was the compositor
routing transformed rounded fills through DrawPath while
identity used the span path; KPA-II.4B unifies them under
pure integral translation (R06.2 contract), after which
ablations are pixel-exact. Production scroll reuse: previous
DisplayList retained (moved, budget-gated like paint-key
retention); two-pointer command equivalence under a pure
integral vertical delta with entering/leaving commands
repaired via damage (profitability gate <50 % viewport);
CPU framebuffer memmove + existing partial replay of the
exposed strip. Exactness suite covers repeated/reversing
scrolls, fixed headers (repainted via damage), fractional
and density gating, resize, and custom-paint fallback.
Dashboard harness scroll deltas (1040 px > viewport) are
correctly ineligible: no integrated gain claimed.
Scroll damage is conservative-full by contract; GPU layer
retention doesn't apply to non-layer card content. Fixture
prototype (integer scroll blit + exposed strip): blit+strip
≈0.20 ms vs 2.49 ms full raster, but pixel equivalence fails
strictly on shadow/layer card scenes (7,761 px differ, max
delta 40, edge-concentrated; plain text is exact). Fractional
shifts are ineligible (23,816 px vs 37px blit). A production
blit therefore needs command-class eligibility (no layers/
shadows/backdrop/custom) or an accepted rendering-contract
change — scoped as KPA-II.4B, not integrated here.
R06.1 mechanism, still current: transform/geometry changes
alter the paint key and force conservative damage, so scroll
frames execute fully (dashboard card shift raster 3.18 ms).
GPU retains layer content by hash/size; CPU does not.
Candidate: research spike on narrower execution planning
(content identity + local geometry vs screen position),
gated on subpixel/backdrop correctness analysis. Impact:
high on scroll. Risk: high — do not rush.

### P4. Fast-path eligibility stops at rects/rounded-rects — PARTIALLY RESOLVED in KPA-II.5
Axis-aligned straight strokes (butt/square caps) now route
through the filled-rectangle path (pixel-identical in all
probed cases incl. fractional/translucent/clipped/translated;
linesH raster 2.90 -> 1.92 ms, linesV 4.52 -> 4.02 ms @1000).
Circles/ellipses stay on the general path: an analytic span
route would change antialiasing coverage vs the tessellated
polygon (deliberate visual change, needs owner approval —
not integrated). Timing attribution note (II.4B): backend
`raster_duration` on blit frames measures strip replay only;
the memmove + eligibility + composition live in frame total
(275 µs median vs 2,451 µs full = 8.9x honest frame figure;
the 99x raster-only ratio is not a frame claim).
Circles, strokes and arbitrary paths always tessellate, even
when integral and axis-aligned. Each primitive needs its own
equivalence proof (R06.2 pattern) before widening. Impact:
custom-paint-heavy scenes. Risk: medium per primitive.

### P5. GPU backend is a 8,972-line monolith — PARTIALLY RESOLVED in KPA-II.6
Mechanical extraction (behavior unchanged, checksums identical,
strict GPU suite green): `creation.rs` (frame slots + Vulkan
object factories, 246 lines) and `prepared.rs` (prepared-scene
records, gradient packing, scene classifier, 570 lines) split
from `mod.rs` (now 8,186 lines; orchestration stays central).
Sync audit found no redundant per-frame waits (per-slot fences
only); staging is the shared reusable buffer from KPA-07B.
`backend/gpu/mod.rs` concentrates submission, resources,
glyphs, layers and presentation; `vulkan/pipeline.rs` adds
2,356 more. This is an ownership/comprehension risk, not a
measured perf defect. Candidate: responsibility split with
zero behavior change, only when touching those areas anyway.

### P6. Layout-cache restore cost is unmeasured — MEASURED in KPA-II.2; entry-cap thrash FIXED in KPA-II.8
II.8 attribution found the real pathology: at ~30k-node trees
the 16,384-entry cap evicts during the very pass that needs
the entries (297k allocs / 29,343 misses on a one-leaf change,
113k reallocs from per-eviction graph walks). Entry cap raised
to 262,144 with the 64 MB byte bound as the binding limit:
localized @10k drops to 30,502 allocs / 4 misses. Restore cost
itself remains mostly necessary rebind+arrange work (II.2).
Fixture `measure_layout_cache` (m082_measure): hit layout
@10k = 3.12 ms median (streamed hash 0.38 ms ≈12 %; the rest
is necessary rebind materialization + arrange); miss-pass
hash phase streamed 0.38 + fill 1.52 ms @10k, and a fused
single-walk prototype measured 1.89 vs 1.94 ms (−3 %, within
noise) with exact value equivalence — mixing and hashmap
inserts dominate, traversal is minor. Retaining the streamed
root hash for `fingerprints()` was also evaluated (≤3 % of
hit-frame total at 10k, new cache↔frame coupling): deferred.
Existing implementation retained per acceptance policy.
Hits/misses are counted (35/51 on the bench scene), but
restore still materializes skeletons (`layout_cache.rs`
detached-skeleton accounting). No bottleneck is claimed;
measure restore cost per hit before proposing changes.

### P7. Typography capability gaps (not perf) — DESIGNED in KPA-II.3
Full inventory, bidi/itemization/GSUB-GPOS/Arabic/Indic
design, glyph-run evolution, font-format and color-glyph
requirements, security and conformance strategy:
`typography-architecture.md`. Baseline measured (warm layout
µs-scale; CJK/Arabic on embedded-only frames render as
`.notdef` = unsupported, explicitly not a shaping result).
GSUB ligature subset only (no GPOS positioning/marks), no
bidi/RTL, no Arabic/Indic shaping, no color glyphs, glyf-only
fonts. These are missing capabilities with their own
increments (§5), not refactoring targets.

### P8. Synchronous clipboard providers on the dispatch thread
Bounded by design (X11 conversion ≤250 ms on paste; Android
JNI hop inline on the main thread in the normal path), but
they are synchronous platform calls inside editing dispatch.
No bottleneck demonstrated (user-initiated, rare); keep the
bounds and revisit only with evidence.

## 4. Workload matrix (existing fixtures only)

| ID | Workload | Existing fixture | KPA-II.0 evidence |
|---|---|---|---|
| W01 | Minimal static | gallery screens, bench scene | bench cold 5.2–10.4 ms by resolution |
| W02 | Retained unchanged frame | pipeline_bench repeats | reuse: 0.037 ms median, raster 0 |
| W03 | Localized reactive update | dashboard localized; R06 E3 | raster 38 µs (partial) |
| W04 | Virtualized scrolling | dashboard integrated harness | scroll P50/P95 below |
| W05 | Transformed CustomPaint | translation fixture (m082_measure) | 5.16 → 0.40 ms raster (R06.2) |
| W06 | Vector editor | examples `editor-vectorial` (not run; untouched) | bench vector scenarios |
| W07 | Text-heavy | typography suites + glyph bench | warm glyphs 0.016 ms (GPU bench) |
| W08 | Animated dashboard | m082_measure harness (M08.2 numbers preserved) | not re-run this increment |
| W09 | Nested overlays | overlays suite | green in regression suites |
| W10 | Resize/density | R06.1 E7/E8 | density raster 2.58 ms; viewport 1.68 ms |
| W11 | GPU resource-heavy | pipeline_bench GPU section | rects A/B readback split |
| W12 | Resource churn | `gpu_sustained_churn_stays_bounded` | green (Vulkan executed) |
| W13 | Professional dashboard | integrated harness | table in §6 |

## 5. Typography and multimedia (separate capabilities)

Typography architecture is sound at its boundaries (discovery
→ parse cache → segmented layout → shaping subset → glyph
cache → backend upload/raster). Missing capabilities are
additive modules behind those boundaries: bidi algorithm,
Arabic/Indic shaping, GPOS/mark positioning, color-glyph
tables, CFF/TTC/variable support. Each needs its own
specification data (Unicode/OpenType) and tests; none is a
refactoring side-effect.

Multimedia (decode/audio/video/streaming) does not exist in
the framework core today. Any future work must first evaluate
native OS codecs per platform vs own demux/decode boundaries;
no external codec dependency is authorized by KPA-II.0, and
applications remain free to use third-party crates (the
zero-dependency rule binds the framework core only).

## 6. Reproducible baseline (this machine, HEAD `bf9524e`)

Hardware: AMD Ryzen 5 7520U, Linux x86_64, release profile.
Toolchain: default rustc 1.100.1 (both baseline runs below);
MSRV 1.88 is a correctness gate, not the measurement tool.

pipeline_bench (CPU): checksums PASS (gate). Cold first
renders 5.24/6.69/9.06/10.40 ms at 640×420…2560×1440;
reused-frame median ≈0.037 ms at all resolutions;
incremental layout 0.009 ms cached vs 0.023 ms reference.

Dashboard `integrated_metrics_10k` (single run, isolated
copy of the unmodified examples source): construction
25.1 ms, warm 1.73 ms, scroll P50 8.42 ms / P95 9.00 ms,
localized 8.10 ms, search 5.99 ms, sorting 15.2 ms,
idle 1.45 ms, RSS 31.4 MB, materialized 5 (1 after search).
Historical M09.5 medians remain the comparison dataset;
single-run variance on this machine is ±20 % class, so no
improvement/regression is claimed from one run.

GPU (offscreen bench, preserved from M10.1): 1000 rects
@1280×720 — 1.04 ms without readback vs 4.58 ms with;
never summed with asynchronous GPU execution timestamps.

## 7. Capability criteria for the 9.0–9.5 objective

Measurable definitions (no percentages without these):

| Area | Criterion examples |
|---|---|
| Runtime | Localized update cost independent of tree size (regional raster < 0.1 ms on reference fixture); identical-frame reuse cost O(1)-ish after P1 |
| Layout | Cached-measure median ≤ 25 % of reference on bench scene; restore cost measured per hit |
| Graphics CPU | Primitive fast-path coverage list with pixel-equivalence tests per primitive; scroll-shift raster of the reference card < 1.0 ms (aspirational, from 3.18 ms) |
| Graphics GPU | Offscreen no-readback frame ≤ CPU wall on reference scenes; retained-layer hit rate reported on scroll workloads |
| Typography | UAX #29 + line-break suites green; bidi/RTL shaping per Unicode conformance samples (future capability) |
| Design system | Component contract suites green (existing) |
| Navigation/animation | M08 contracts green; transform-only frames execute partial plans |
| Developer tools | Inspector/profiler/runtime snapshot non-interference tests green (existing) |
| Platforms | Physical acceptance matrix rows green per OS (M10 track) |
| Accessibility | A11Y-01/02/03 closed with device/bridge evidence |
| Multimedia | Explicit absent-or-present declaration per capability; no silent gaps |

Advanced aspirational dashboard targets (research objectives,
not gates): construction 15 ms, warm 1.2 ms, scroll P95
5.0 ms, localized 2.0 ms, search 3.5 ms, sorting 10.0 ms,
idle 0.8 ms. Application-owned data processing is measured
and optimized separately; framework targets never disguise
application cost.

## 8. Ranked refactoring candidates

1. **Single-pass frame fingerprint** (P1): merge layout+paint
   hash traversals; measurable on reuse-heavy workloads;
   low risk. → KPA-II.1 first slice.
2. **Layout-cache restore measurement** (P6): evidence only,
   then decide. → KPA-II.2 opener.
3. **Per-primitive fast-path widening** (P4): circles first
   (span-fill equivalence like R06.2), each with golden
   equivalence. → KPA-II.5 slices.
4. **Execution-planning research** (P3): content-identity
   reuse below frame granularity; spike with correctness
   analysis (subpixel, backdrop, clips). → KPA-II.4 research.
5. **`View` size audit** (P2): field-by-field; only with
   allocation measurements on rebuild-heavy fixtures.
   → KPA-II.7.
6. **GPU monolith split** (P5): mechanical, only when areas
   are touched. → KPA-II.6 hygiene.

## 9. Recommended KPA-II sequence

KPA-II.0 audit (this document) → II.1 runtime/invalidation
(P1 first) → II.2 layout (restore measurement) → II.3
typography architecture (capability design doc, no
implementation bundle) → II.4 DisplayList/compositor
(P3 spike) → II.5 CPU graphics (P4 slices) → II.6 Vulkan
(P5 split + sync audit) → II.7 memory/resources (P2) →
II.8 integrated execution (animation/damage interplay) →
II.9 integrated acceptance (dashboard A/B + workload matrix
re-run). Typography capabilities (bidi, shaping, color
fonts) and multimedia remain separate capability tracks
after their engine boundaries exist; M10 platform work
continues independently.

## KPA-II.9 — consolidated acceptance (final)

Campaign comparison basis: pre-KPA-II production baseline
`bf9524e` vs final candidate HEAD (post-II.9H). Distribution
pin `ea7d4db` remains untouched pending a separate owner
decision; the candidate is ahead of it by design.

### Integrated dashboard (identical source, isolated copies)
Medians of 2 runs each (480×800, density 1, release):
construction 27.5 → 26.4 ms, warm 1.83 → 1.95 ms, scroll
P50 8.79 → 8.96 ms, scroll P95 9.62 → 11.18 ms, localized
8.41 → 9.56 ms, search 6.51 → 7.45 ms, sorting 17.4 →
18.6 ms, idle 1.33 → 1.43 ms, RSS 31.3 → 31.4 MB. All
within run-to-run variance at these sample sizes: **no
integrated improvement or regression is claimed**. Small
displacement protocols (16–240 px) remain 0-blit in the
dashboard (virtualized stream misalignment + profitability,
documented in II.8). Advanced targets (construction 15,
warm 1.2, scroll P95 5.0, localized 2.0, search 3.5,
sorting 10.0, idle 0.8 ms) are **not achieved** by either
revision on this workload; isolated fixture gains
(fingerprint, scroll-blit, strokes, allocation counts)
are real but do not compound into dashboard totals because
application-owned processing and full-frame raster dominate.

### Capability assessment (evidence-based)

| Area | Demonstrated | Partial | Planned / unsupported |
|---|---|---|---|
| Graphics | CPU/Vulkan parity suites, span fast paths, retained GPU layers, scroll reuse (CPU) | Analytic circles (AA decision pending) | Vulkan scroll-copy, horizontal blit |
| Runtime | Unified fingerprints, regional invalidation, scheduler, task hub counters | Virtualized command matching | Stable render identity (research) |
| Layout | Incremental cache, inspector, eviction fix (II.8) | Restore materialization retained by evidence | — |
| Design system | 180 registered gallery demos, themes, responsive | — | — |
| Navigation/animation | Stack, transitions, swipe-back, preservation | Predictive Back (Android) deferred | — |
| Developer tools | Widget/Layout/Runtime/Memory inspectors, profiler, Engine Labs | — | Remote/standalone DevTools deferred by design |
| Typography | Latin/accents/combining, UAX #29, GSUB liga, GPOS kern | Line breaking UAX #14 subset | Bidi, Arabic, Indic, color, CFF/variable (KTE.1–10) |
| Native platforms | Linux X11 (native Vulkan verified), Android partial physical | Windows implemented, physical pending; macOS minimal | Wayland host, MSVC verification |
| Accessibility | Semantics tree + Android provider | TalkBack spoken validation pending | AT-SPI, UIA, AX bridges; live regions |
| Multimedia | — | — | No decode/audio/video in core (applications may use own crates) |
| Production readiness | 0.0.x with full gates (tests/clippy/fmt/GPU/checksums) | Distribution pin lags candidate | Pin update + CLI sync are owner decisions |

No competitive ranking is claimed; the 9.0–9.5 objective
remains a planning goal measured against the criteria in
§7 of the II.0 audit, point by point, in future increments.

### Distribution readiness
Candidate HEAD is ahead of the distributed pin `ea7d4db`
by the full M09.3→II.9H range. A pin update requires:
(1) owner authorization, (2) `release.toml`
`framework_revision` bump, (3) CLI `SDK_REV` bump and
template verification (manifest/theme parity already
synced at `ea7d4db` era; re-verify at bump time),
(4) examples need no change (relative path deps), (5) web
capability copy refresh (ECO-01). No release artifacts are
produced by this increment.

## Distribution readiness (II.9H preparation, no publication)

Candidate: final stabilized HEAD (see git log; `release.toml`
still records the distributed pin `ea7d4db…`, 63 commits
behind at the time of writing). Exact coordinated sequence
for a future authorized publication:

1. **Framework**: choose the candidate code commit `C`
   (tree-identical to publication HEAD except metadata).
   Land a metadata-only commit on `main` setting
   `release.toml` `framework_revision = C` — per the
   contract's own rule, a commit cannot contain its own
   hash, so the bump commit necessarily differs from `C`
   and consumers pin `C`'s tree. Verify CI green (workspace
   tests, clippy default+Vulkan, rustdoc, blocking rustfmt,
   bench-checksum gate, strict GPU where available).
2. **CLI** (separate repo/authorization): bump `SDK_REV`
   to `C`, re-verify generated templates against the
   framework tree at `C` (Android manifest theme/insets
   contract, no-title-bar, data-extraction rules), update
   the workflow's framework-contract checkout semantics if
   the contract schema changed (it has not: schema 2), and
   run the CLI matrix (fmt/clippy/test/install/new+check).
   Workflow hardening recommended from the II.9H review:
   pin action SHAs, add `permissions: contents: read`,
   pin the toolchain explicitly (match 1.100.1).
3. **Examples** (separate repo): no code changes required
   (relative path dependencies); verify dashboard and
   widget-gallery build and the pilot suite against `C`.
4. **Web**: refresh capability copy against the candidate
   (ECO-01): current features (Engine Labs, clipboard
   providers, scroll reuse, compact View), honest platform
   matrix from `platform-architecture.md`, supported
   typography scope (no bidi/Indic/Arabic claims).

Compatibility assessment: no public API breaks are known
between `ea7d4db` and the candidate (additive diagnostics
fields, internal representation changes only; the one
rendering-output change is the documented AA unification
for transformed fills/strokes in II.4B/II.5, reflected in
one regenerated bench checksum). Version stays `0.0.2`
until the owner chooses a release strategy; no tags are
created by this plan.

## Distribution consolidation acceptance (final)

Validated code revision: HEAD at consolidation time (see git
log; all gates below run on that tree). Baseline for the
repeat comparison: `bf9524e`. Dashboard source identical
(isolated copies, path deps redirected), release profile,
480x800 density 1, 10k workload.

### Five interleaved runs per revision (A/B/A/B...)

Medians [min,max] across the 5 protocol runs:

| Metric | bf9524e | candidate | delta |
|---|---|---|---|
| construction | 26.33 [25.43,28.04] | 26.43 [25.58,26.98] ms | +0.4% |
| warm | 1.90 [1.62,1.98] | 1.83 [1.79,2.15] ms | -3.6% |
| scroll p50 | 8.86 [8.70,9.17] | 9.03 [8.50,9.84] ms | +1.9% |
| scroll p95 | 9.73 [9.49,12.29] | 9.79 [9.67,12.76] ms | +0.7% |
| localized | 8.59 [8.28,9.23] | 8.50 [8.35,9.21] ms | -1.0% |
| search | 6.79 [6.34,7.11] | 6.76 [6.34,7.02] ms | -0.5% |
| sorting | 16.78 [16.58,17.53] | 16.99 [16.56,17.65] ms | +1.3% |
| idle | 1.42 [1.41,1.58] | 1.50 [1.39,1.56] ms | +5.7% |
| RSS | 30.57 MB | 30.70 MB | +0.4% |

Ranges overlap broadly on every metric; medians move both
directions. No reproducible integrated regression or
improvement is claimed. An earlier corroborating batch of
5 interleaved runs gave the same picture (localized-update
candidate runs there were higher but inside the same
overlapping spread family; the protocol batch above is the
recorded distribution evidence).

### Native presentation evidence (Linux/X11, RADV)

Gallery launched natively (widget-gallery, `--features
kairux/vulkan`). Overview lab reports backend "Vulkan (AMD
Radeon 610M (RADV RAPHAEL_MENDOCINO))". Presentation mode
was distinguished from the renderer label by counting
host mirror blits with an LD_PRELOAD XPutImage counter: 1
call at startup (first frame), **0 additional calls during a
forced resize repaint**, while the X-server window pixmap
(captured via XGetImage, 700x800, fully non-black) updated.
Steady-state presentation is therefore the Vulkan swapchain
(`presents_natively`), not the CPU mirror. The same binary
without the vulkan feature reports "software propio (CPU)"
and presents via mirror — both modes verified natively.

### Gates on the validated candidate

- Rust 1.88 workspace: 49 suites, 1,036 passed / 0 failed
  (live X11 clipboard executes only in its dedicated
  serialized gate; see below).
- Pinned toolchain 1.100.1: clippy `-D warnings` clean
  (default + vulkan), rustdoc `-D warnings` clean, rustfmt
  check clean.
- Bench checksum gate: PASS (23 CPU entries).
- Strict GPU (`KAIRUX_STRICT_GPU=1`): gpu 20/20, transforms
  19/19, incremental 9/9 executed on RADV.
- Live X11 clipboard: dedicated gate runs it isolated
  (`KAIRUX_LIVE_X11=1`, own Xvfb display in CI); passes
  locally against the developer display. It no longer runs
  inside the parallel workspace suites.
