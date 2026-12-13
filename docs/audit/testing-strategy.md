# Kairux Testing Strategy — Audit Baseline (Phase M00)

Inventory at HEAD `e9e3f75`, by inspection (no suites were run for this
audit beyond the targeted reproductions noted in `findings.md`).
Counts are `#[test]` occurrences: **324 integration** (`tests/*.rs`, 24
files) + **268 lib unit** (`#[cfg(test)]`, 44 files) + **26 platform unit**
= **618**.

## 1. Inventory by file

| File | # | Purpose | Style | Classification |
|---|---|---|---|---|
| `tests/accessibility.rs` | 10 | 07G semantics tree, actions, modal rules, reduced motion, tooltip | Runtime INT + SEM | Critical contract |
| `tests/animation.rs` | 12 | 07F curves/controllers/retarget/nav transitions | Pure `advance(Duration)` + INT | Critical; deterministic pattern to imitate |
| `tests/components.rs` | 14 | Components vs functional equivalents (densities 1/2/2.75) | Pixel + differential | Visual equivalence (intentional) |
| `tests/composition.rs` | 28 | Nested composition, clip, density, scroll, typography-in-button | Pixel-heavy (21/28) | Critical; most brittle suite |
| `tests/editing.rs` | 21 | Controller UTF-8/16, boundaries, composing, invalid offsets | Pure logic | Critical/edge; invalid-input ≈ security-adjacent |
| `tests/focus.rs` | 10 | FocusManager identity/traversal/trap, slider-capture≠focus | INT + SEM | Critical; named policy regression |
| `tests/gallery.rs` | 7 | Registry inventory exact-match; every category renders+navigates | INT + pixel-diff | Critical contract (inventory) |
| `tests/gpu.rs` | 16 | Backend preference/strictness, GPU≈CPU tolerance, layers, churn | Differential tolerant | Critical/edge; vacuous without Vulkan (TST-09) |
| `tests/identity.rs` | 19 | WidgetKey identity, reorder/remove, duplicate rejection | INT + SEM (0 pixel) | Critical + real regressions |
| `tests/incremental.rs` | 8 | Layout cache ≡ full reference; zero-damage; reuse | Whole-buffer differential | Critical (cache contract) |
| `tests/interaction.rs` | 7 | Hover/cursor/keyboard/shortcuts; **07E dispatcher regression** | INT + SEM (0 pixel) | Critical + named regression |
| `tests/interactive.rs` | 11 | Stateful controls; slider-drag-wins-over-scroll | INT + SEM | Critical |
| `tests/keyboard.rs` | 4 | Runtime keyboard (simulated Linux translation, no X server) | INT + SEM | Critical (Runtime side only) |
| `tests/layout.rs` | 25 | Geometry on real pixels + intrinsics; flex/alignment/scroll | Pixel probes (12 exact) | Critical/visual-equivalence; contains phase regressions |
| `tests/layout_debug.rs` | 16 | 07H.2 SafeArea/overflow/LayoutBuilder/Wrap/Stack | INT + pixel | Critical/edge; profile-sensitive release test |
| `tests/navigation.rs` | 12 | 07D navigator, overlays, focus trap, Back priority | INT + pixel order | Critical |
| `tests/reactive.rs` | 10 | 07E signals/tasks/services | INT, **sleep-based async** | Critical but fragile (TST-F2) |
| `tests/responsive.rs` | 8 | 07C breakpoints/viewport/adaptive preservation | INT + pixel | Critical |
| `tests/runtime.rs` | 33 | Runtime core dispatch/lifecycle/scheduler | INT mixed pixel | Critical + regression; fragile spots F1/F3 |
| `tests/styles.rs` | 14 | 07B style resolution precedence/templates | Unit resolution + INT pixel | Critical/visual |
| `tests/textfield.rs` | 11 | Field geometry/cursor roundtrip; drag captures w/o scrolling | INT + pixel cursor | Critical; key gesture evidence |
| `tests/theming.rs` | 5 | 07A tokens, derived themes, legacy defaults | Unit + exact pixel | Visual equivalence |
| `tests/widgets.rs` | 10 | Builders ≡ functional pixel-identical (1/2/2.75) | Whole-buffer differential | Visual equivalence (intentional) |
| `tests/typography/main.rs` | 0 | Empty stub (`fn main(){}`) | Manual | No-context stub (TST-06) |
| `tests/typography/visual.rs` | 0 | Manual PPM page, timings printed | Manual, zero asserts | Eyeball artefact only (TST-06) |
| `benches/pipeline_bench.rs` | — | Deterministic CPU/GPU scenarios, checksums printed | Print-only | No thresholds (TST-07); CustomPaint ⇒ Full path only |

Lib unit tests (268) concentrate in typography (128: cache 26, hinting 17,
layout 18, manager 14, rasterizer 14, kerning 11, subpixel 10, gamma 10,
quality 8), engine raster/CPU/GPU internals (~60, incl. FFI ABI size tests
that are critical contracts), core math (~18), runtime internals
(scheduler/history/invalidation/lifecycle, 23). Platform unit tests (26):
Android touch translator (6, critical), Android ABI (6), window (4),
Linux keyboard `classify` (9). **Windows/macOS hosts, X11 loop, Android
activity/JNI: zero tests.**

## 2. Classification summary

- **Critical contracts:** runtime dispatch/invalidation, identity/state GC,
  focus, semantics actions, navigation/overlay, editing offsets, layout
  cache ≡ full, builder ≡ functional (where equivalence *is* the contract).
- **Real regressions (named):** 07E dispatcher double-rebuild
  (`tests/interaction.rs:629`, duplicated at `tests/runtime.rs:668` —
  TST-01), slider-capture≠focus, failed-build retention, gallery width
  audit (07H.2 predecessor), 07B MessageItem flex regression.
- **Visual equivalence (intentional pixel brittleness):** `widgets.rs`,
  `components.rs`, `incremental.rs`, legacy-colour pinning in
  `theming.rs`/`styles.rs`.
- **Fragile / real-time:** TST-F1…F4 below.
- **Trivial/redundant candidates:** TST-03 (defaults cluster, weakest:
  `runtime/lifecycle.rs:36` enum-distinctness), TST-01/TST-02 duplicates,
  TST-04/TST-05 repetitions.
- **Without functional context:** `tests/typography/main.rs` stub (TST-06);
  `visual.rs` manual page (zero asserts).

## 3. Fragile tests (confirmed mechanisms)

- **TST-F1 (P3)** `frame_interval_setter_governs_pacing`
  (`tests/runtime.rs:1109-1141`): synthetic scheduler grid anchors on the
  *real* render instant; assertions hold only if real build+render took
  ≲12 ms. Fails under parallel load (observed repeatedly; passes
  standalone). Fix: capture base after the real render (pattern already
  correct in `tests/textfield.rs:556-565`).
- **TST-F2 (P3)** `tests/reactive.rs`: async contracts sleep-poll real
  threads (2s deadlines, 10–140ms races). Fix: synchronous completion
  injection test double for `TaskHub` + one labelled real-thread smoke.
- **TST-F3 (P4)** synthetic ticks anchored at real `Instant::now()` in
  runtime/accessibility/animation/gallery suites: mostly robust
  (~200ms slack on tooltip), fix opportunistically with F1.
- **TST-F4 (P4)** `tests/gallery.rs:388-395`: real-clock tick loop;
  accumulate synthetic `now` instead.

Good patterns to imitate: `tests/animation.rs` pure `advance(Duration)`,
`scheduler.rs` synthetic-grid units, `tests/textfield.rs` passed-`now`
keyboard-scroll reveal.

## 4. Pixel-brittleness quantification

Of 324 integration tests: ~100 touch pixels, ~54 assert exact colours/
positions, ~38 assert whole-buffer equality/inequality. Appropriate where
equivalence is the contract (widgets/components/incremental/theming).
Geometry-via-pixels in `layout.rs`/`composition.rs` is legitimate but
breaks on any spacing change; convert incidental colour probes to
hit-area/bounds assertions (`Frame::button_at`, intrinsic sizes) during
M03. Fully semantic suites (`identity`, `interaction`, `keyboard`,
`reactive`, `focus`, `editing`) survive any rendering change — the model
for new contract tests.

## 5. Coverage gaps

| Gap | Evidence | Finding |
|---|---|---|
| X11 host loop (pointer/wheel/motion/cursor/resize) | 0 tests beyond `classify()` (9) | TST-08 |
| Windows/macOS hosts | 0 tests; feature-partial hosts | TST-08, PLA-01 |
| Android activity/JNI/Java IME | 0 Rust tests (JNI), no Java suite | TST-08 |
| GPU pipeline internals (`pipeline.rs` 2356 ln, loader, memory) | 0 unit tests; indirect via `tests/gpu.rs` | TST-09 context |
| Runtime internals (`async_task`, `focus`, `keyboard_scroll`, `services`) | 0 in-file units; async only via sleeps | RT-04…08, TST-F2 |
| Compositor/layout cache internals | 0 in-file tests; integration only | — |
| Gesture recognizers | Covered since M05.2 (`gesture_recognizers.rs`); lifecycle/incarnation/physics acceptance in `interaction_acceptance.rs` (M05.4) | GST-01 (closed) |
| Malformed fonts / fuzzing | No fuzz/property harness; parser has 0 tests | TYP-15 |
| TalkBack / AT-SPI | Absent by design/deferred | A11Y-01/02 |
| Performance thresholds | Bench prints only | TST-07 |

## 6. Consolidation proposals (M09; nothing deleted in M00)

1. **TST-01:** keep canonical named dispatcher regression
   (`interaction.rs`); fold runtime variant's unique assertions into its
   dispatch table.
2. **TST-02:** merge theme-restore trio into one parameterized test per
   entry point (token change / `set_theme` / style change).
3. **TST-03:** merge ~8 trivial-default tests into per-module tables; keep
   invalid-input assertions.
4. **TST-04:** table-drive typography cache/manager variant matrices.
5. **TST-05:** one shared builder≡functional equivalence harness
   (densities 1/2/2.75) serving widgets/components/layout/styles.
6. **TST-06:** repurpose `tests/typography/main.rs` as harness entry;
   give `visual.rs` a checksum assertion or move it out of `tests/`.
7. **TST-07:** bench gating at M12 on checksums + scenario budgets, never
   absolute ms; keep print mode for exploration.
8. **TST-09:** GPU suite must *report* skips; strict mode (env) fails when
   Vulkan is unavailable so CI cannot go silently vacuous.

## 7. Per-phase strictness strategy (from M01 onward)

| Moment | Run | Notes |
|---|---|---|
| During implementation | Touched module units + the 1–2 integration suites naming the subsystem | Targeted only; no bench, no device |
| Memory / concurrency / FFI / state-corruption risk touched | **Immediately strict**: full debug `cargo test`, Android host unit tests, Linux keyboard units | Per `AGENTS.md` bring-forward rule; do not wait for phase end |
| Phase end (acceptance) | Full debug suite + `--features vulkan` run; release compile-check where profile matters (07H.2 inspector pattern) | Record whether GPU path actually executed (TST-09) |
| Milestone (M06, M12) | Full suite + `--release` run + bench checksum comparison (concrete need only) + typography visual eyeball | Compare checksums, not absolute times |
| Mobile validation | Physical device only, explicit serial, APK via ADB, `screencap` evidence | Per `AGENTS.md` mobile policy; distinguish cross-compile/link/install from on-device execution |

Acceptance criteria per finding (in `findings.md`) name the exact suite
that must pass; a phase is not done when only targeted tests pass if the
change touched a strictness trigger above.

## 8. M04 acceptance additions (M04.4)

- `tests/acceptance.rs`: runtime-level acceptance contracts with
  deterministic counters and channels (bounded rounds, partial-plan
  coherence, factory drop evidence, structural stability over repeated
  cycles, loopback service, viewport refresh, prompt shutdown).
- `runtime::async_task` unit tests: delivery-queue bound under slow
  drain, explicit overload rejection (never stuck `Loading`),
  shutdown releasing blocked producers, and representative
  100/1,000/10,000 submission workloads reaching terminal states.
- Measurement harnesses stay ignored and are run explicitly:
  `regional_build_measurements` (build timings only).
- Phase-end gates for M04: workspace check + Clippy `-D warnings`
  (default and `--features vulkan`), full default and Vulkan suites,
  physical-device Gallery validation. Vulkan feature runs prove
  compilation and CPU-fallback correctness; GPU execution is reported
  separately and never inferred from the feature flag.
