# Kairux Framework Audit — Architecture & Subsystems (Phase M00)

Scope: framework repo at HEAD `e9e3f75` (Phase 07H.2), verified by direct
source inspection. Companion documents: `findings.md` (numbered register),
`public-api-inventory.md`, `testing-strategy.md`, and
`../modernization/roadmap.md`. Finding IDs below refer to `findings.md`.

## 1. Headline assessment

Kairux is a working, unusually self-contained framework: hand-written
rasterizer, Vulkan backend, text engine, Android/Linux hosts, reactive
runtime, navigation, animation, semantics — with zero external crates
(`Cargo.toml` `[dependencies]` is empty) and ~618 tests. Its center of
gravity is sound (borrowed `View` tree → measure/arrange → retained
DisplayList → CPU/Vulkan backends), and several invariants are genuinely
well-chosen (identity by explicit keys, staged state GC, damage-keyed frame
plans, `Auto` backend probed once).

The debt is concentrated, not diffuse:

1. **Correctness holes in caching/hashing** (REN-01, REN-02, LAY-11) —
   small fixes, high value.
2. **Error/liveness semantics at the GPU boundary** (REN-03, SEC-07,
   REN-09) — failures are swallowed or estimated, not propagated.
3. **Runtime wake/invalidation edge cases** (RT-01, RT-02, RT-04) —
   lost wakeups and unbounded registries behind an otherwise correct core.
4. **Two monolith files** (`gpu/mod.rs` 8541 lines, `runtime/mod.rs`
   3241) plus duplicated command-scan logic (REN-13, ARQ-01/02).
5. **API ergonomics split in three directions** (functional fns vs builders
   vs ctx-builders; `usize` vs `f32` lengths; diagnostics half-exported) —
   the M01/M02/M03 modernization target.
6. **Platforms beyond Linux/Android are partial** and untested at the host
   loop level (PLA-01, TST-08), with one confirmed P0-class race on Android
   teardown (SEC-01).

No P0 was confirmed *by execution*. No instance was found of
attacker-controlled external data (font bytes, image buffers, config text)
reaching an unchecked copy: the font parser, `RgbImage` constructor and
config parser all validate before use.

## 2. Module map and verdicts

| Module | Role | Size signal | Verdict |
|---|---|---|---|
| `lib/src/core` | View/Content, geometry, color, paint, vector paths | `view.rs` 1218 lines | **Evolve**: keep; break widgets inversion (ARQ-03) |
| `lib/src/widgets` | Builders, state/context, semantics, styles | `state.rs` 1689 lines | **Evolve + consolidate**: trait unification (API-13), modifier dedup (API-19) |
| `lib/src/runtime` | App cycle, focus, scheduler, tasks, services | `mod.rs` 3241 lines | **Split** (ARQ-02); semantics mostly sound (RT findings are edge cases) |
| `lib/src/engine` (layout/compositor/frame) | Measure/arrange, damage, frame plans | `frame.rs` 1653, `layout.rs` 931 | **Evolve**: constraints contract (LAY-01/02), hash fixes (REN-01) |
| `lib/src/engine/backend/cpu.rs` | CPU raster backend | large single file | **Keep**, cap layer depth (REN-16), fix text clip (REN-05) |
| `lib/src/engine/backend/gpu` | Vulkan backend + composition | `mod.rs` 8541 lines | **Split** (ARQ-01); error propagation (REN-03) before any rewrite |
| `lib/src/typography` | Font parser, shaper-less layout, raster, caches | `layout.rs` 1229, `rasterizer.rs` 1286 | **Keep parser/raster** (robust, safe); **add shaping/fallback** (TYP-01/02) |
| `lib/src/editing` | Controller, geometry, unicode | `controller.rs` 782 | **Evolve**: grapheme boundaries (TYP-04), geometry fix (TYP-08) |
| `lib/src/material` | Theme tokens, Scaffold, templates glue | medium | **Keep**; unit consistency (API-23) |
| `lib/src/gallery` | 20-screen demo lab (170 demos) | ~6500 lines | **Keep in-repo** (permanent rule) but exit the public facade (API-33) |
| `lib/src/live_layout` | Hot-reload `.kui` DSL for CLI tooling | small | **Keep, re-tier** to advanced/tools (API-32, ECO-05) |
| `lib/src/motion.rs`, `lib/src/state.rs` | Legacy easing/state wrappers | tiny | **Deprecate** (API-30/31) |
| `platforms/android/host` | NDK activity, JNI, IME, a11y provider | `activity.rs` 818, `jni_bridge.rs` 723 | **Keep + harden** (SEC-01…04, SEC-10) |
| `platforms/linux` | X11/XIM host | `mod.rs` 597, `keyboard.rs` ~534 | **Keep + harden** (SEC-08/09) |
| `platforms/windows`, `platforms/macos` | Partial hosts (render+click) | ~290/~245 lines | **Complete or declare partial** (PLA-01) — decision in M10 |
| `platforms/android/probe` | ABI diagnostic crate | tiny | **Keep** (diagnostic only) |

Nothing merits removal outright except dead internals (REN-06 retention if
not implemented, REN-13 dead compat paths, `DisplayList::clear/is_empty`)
and the already-flagged legacy public surface (API-30/31). No rewrite is
recommended anywhere; REN-04 (present-mode buffers) is the only item that
might force structural change in the GPU backend, and only if reproduced.

## 3. Coupling and dependency direction

Intended direction: `core → typography`; widgets/material/runtime/engine
depend on core; hosts depend on runtime. Violations found (ARQ-03):
`core/view.rs` references `crate::widgets::{SemanticsDesc, WidgetKey}`;
`engine/layout.rs` takes `crate::widgets::WindowInsets`;
`engine/compositor.rs` emits `crate::widgets::SemanticsNode`. These are
small and stable today, but they make any M01 module reshuffle touch three
layers at once. Moving the three small types (semantics descriptor,
widget key, window insets — or a shared `host` types module) into `core`
removes the cycle risk.

Reverse couplings worth noting: `widgets/state.rs` is imported by runtime
for outcomes (fine); gallery lives inside the library crate (API-33);
`live_layout` reaches into `View` live regions and `Scaffold` (API-32).

## 4. Runtime architecture verdict

The verified core is strong: invalidation ranks, the 07E downgrade fix,
subscribe-before-read in reactive, transactional staged GC, animation
clock discipline, hub enqueue-before-wake on Linux. The defects are at the
seams (RT-01 epoch, RT-02 wake-on-signal, RT-04 leak, RT-06 panic loss,
RT-09 repeat reset, RT-12/13 LayoutBuilder edges). Granular rebuild
(RT-22) is the one large architectural gap; the audit found a feasible
incremental staging (dirty-key capture from `observe()`, retained subtree
factories in `BuildOutcome`, per-key registry slices, context snapshot at
element position) reusing existing identity — detailed in roadmap M04.
Cost drivers today: every rebuild is whole-root plus a whole-tree
reconcile hash walk (RT-11) plus, with LayoutBuilders, a full measure pass
(RT-12). The engine-side caches (layout, damage, retained layers) are what
make this tolerable; they are also where the correctness holes sit
(REN-01/02, LAY-11).

## 5. Layout engine verdict

The measure/arrange split with measured-size snapshots (07H.2) is a good
foundation, and density-correct text measurement is verified. The contract
weaknesses are: minimums exist in types but are never propagated (LAY-01);
the width-0 unbounded sentinel collides with legitimate zeroes (LAY-02);
height bounds are advisory outside Box/SafeArea (LAY-03); arrange "growth"
adoption makes allocated == measured so the overflow inspector goes silent
exactly where users need it (LAY-04); paint re-derives text sizes the
inspector can't see (LAY-15). A `Length`/`Constraints`/`Insets` unification
(API-22/27, ECO-06) is the right M03 direction, with `From<usize>`
ergonomics decided before any signature lands. SafeArea's consumed/unconsumed
contract is sound at the core (LAY-20 lists the remaining host footguns,
notably Scaffold/AppBar options and the overlay barrier exception).

## 6. Graphics engine verdict

Architecture: borrowed DisplayList per frame → three frame plans
(Full/Reuse/Partial) → CPU raster or Vulkan (offscreen persistent target
or native swapchain). What demonstrably saves work: layout cache, damage
gating of ReusePrevious, GPU retained-layer recording skip, texture/mask/
glyph caches, target pooling. What only *records*: `prev_owned` retention
(REN-06, write-only), `commands_executed` under Partial (REN-07),
aggregate budget comparison (REN-11). The two structural risks are error
opacity (REN-03/09: execution failure and pool exhaustion are invisible)
and present-mode buffer lifetime (REN-04, suspicion). Vector coverage is
compute-based with honest per-job caps but no aggregate bound (REN-08).
Transforms exist only inside Canvas recording; there is deliberately no
view-level render transform, so hit-testing/semantics/damage stay
axis-aligned by construction (GST-11 documents the consequence).

## 7. Typography verdict

Parser and rasterizer are the strongest honestly-verified parts (safe,
bounds-checked, composite glyphs, cmap 4/12, kern + GPOS-pair kerning,
supersampled subpixel raster, bounded LRU glyph cache). The honest
capability claim stops at: LTR, Latin-centric, scalar-based. Missing-glyph
handling is the one P1 (hard error instead of `.notdef`/fallback, TYP-01);
shaping, grapheme cursor, UAX #14 breaks, bidi and multiline TextField are
absent by design and sized in M06/M07. IME geometry (cursor anchor, spot
location, preedit visuals) is the platform-side gap (TYP-10/11/12, M10).

## 8. Gestures & scroll verdict

Single-pointer model is coherent and heavily contract-tested for
click/slider/textfield cases, but the envelope itself is the limitation:
no pointer id, no device on press events, no timestamps (GST-02), hosts
inventing their own adapters (GST-03, GST-10), rectangle-only hit shapes
(GST-11). One clear code defect: nested-scroll remainder loss (GST-04,
doc corrected in this commit). A Gesture Arena integrated into the existing
dispatch (not a parallel event system) is feasible because winners can emit
today's outputs unchanged (click path, pointer bindings, `scroll_vertical_id`)
and timers can ride the existing tick/`frame_wait` mechanism that already
powers tooltips.

## 9. FFI & security verdict

523 `unsafe` mentions / 286 blocks, concentrated in Vulkan FFI (own
loader, ABI-pinned by tests), JNI bridge, Android host, X11. No P0 was
confirmed by execution. One confirmed-by-code-path P0-class race
(SEC-01: Android destroy vs worker wake UAF), two confirmed logic/design
defects (SEC-02 dangling global, SEC-05 safe-API raw pointers), and a
cluster of potential JNI/Vulkan/X11 hardening items (SEC-03/04/06…11).
External-input parsing is exemplary (font parser, image constructor,
config parser all validate; no fuzz suite exists — TST-15/TYP-15).
Full inventory in the audit workpapers summarized in `findings.md` §Security.

## 10. Platform reality table

Classification levels: none < partial < compiles < renders < interaction <
native-validated. "Native-validated" means exercised on real hardware in
this project's sessions (documented in README/commit history), not merely
compiled by this audit (`cargo check` passes for the lib with and without
`vulkan`).

| Platform | State | Evidence |
|---|---|---|
| Linux (X11) | **interaction** | real host: XPutImage present, XIM keyboard, wheel/drag/hover/cursor, resize, wake pipe, optional Vulkan swapchain (`platforms/linux/mod.rs`, `keyboard.rs`); host-loop interaction not visually re-verified in this environment (no WM), translation logic unit-tested |
| Android | **native-validated** | physical Adreno 619 sessions across phases (Vulkan present, IME, a11y provider via uiautomator); SEC-01/02/10 open risks |
| Windows | **partial** (renders + primary click; compiles per docs) | GDI host, mouse down/up only; **no tick/wake/keyboard/wheel/resize** (PLA-01) |
| macOS | **partial** (renders + primary click; cross-compile claim only) | AppKit host, mouse only; same loop gaps (PLA-01), alloc leak (PLA-03) |
| iOS | **none** | no `platforms/ios/`, `run_app` Unsupported branch (`app.rs:75-81`) |

DPI/resize/orientation: Linux scaled/density paths and Android density +
`adjustResize` verified in prior phases; Android physical rotation
validation remains manual-pending per README. IME: Android commit path
real (anchor/preedit gaps TYP-10/11), Linux commit-only (TYP-12).
Cursors: X11 native font cursors + Android hover tool types (07G);
Windows/macOS cursor handling absent with their input gaps.
Lifecycle: Android pause/resume/destroy real (SEC-01 race aside);
Linux focus-out cancel real; Win/macOS lifecycle minimal.
Presentation: CPU mirror always available; Vulkan native present on
Android (validated) and Linux (implemented, SEC-08 ordering caveat);
strict-GPU rejection exists but execution errors are swallowed (REN-03).

## 11. Accessibility reality

- **Internal semantics tree: real and tested.** Roles/labels/values/bounds/
  checked/selected/expanded/actions collected in paint order with stable
  ids; `Runtime::perform_semantics_action` executes through the same
  click/focus/setter paths as pointer input; disabled/stale/modal rules
  enforced (`tests/accessibility.rs`, 10 tests).
- **Android: provider-functional, speech-unvalidated.** Framework
  `AccessibilityNodeProvider` virtual nodes verified end-to-end with
  `uiautomator dump` in 07G. TalkBack itself was never exercised (service
  not installed on the test ROM; enabling it is a device-settings change
  requiring authorization) — A11Y-01.
- **Linux: no AT-SPI.** The internal tree is the documented contract; no
  bridge exists, no references in code — A11Y-02.
- **Hierarchy/events:** flat under root, no structural-change events,
  `ScrollTo` reported unsupported (A11Y-03). Focus management underneath
  is real (trap/restore, RT-20 polish items only). Reduced motion: real
  (theme tokens + host pref; Android reads `ANIMATOR_DURATION_SCALE`
  read-only).

## 12. `ui!` viability (summary; detail in public-api-inventory §6)

Viable, but blocked by API conventions, not by macro technology:
(1) trait unification for ctx threading (UI-04/API-13) must land first;
(2) identity policy must be decided — explicit keys required for stateful
nodes, synthesis only for stateless (UI-05); (3) callback ownership must be
defined — const-id routing works today, synthesized state claims are the
honest closure form (UI-01/02/03); (4) property types need the M03
Length decision or explicit literal coercion rules (API-22/UI-06);
(5) implementation must be std-only `proc_macro` (hand-written TokenStream
parser, coarse spans) or a `macro_rules!` design accepting runtime errors —
the in-tree `live_view!` precedent shows the latter's cost. No interpreted
runtime language is involved in either path; expansion targets existing
builders/`View` only.

## 13. Test-suite reality (summary; detail in testing-strategy.md)

618 tests (324 integration + 268 lib unit + 26 platform unit). Strong
contract/regression coverage in runtime, semantics, editing, focus,
identity; intentional pixel-equivalence in layout/composition/widgets.
Known fragilities: TST-F1 (pacing anchor), TST-F2 (async sleeps),
TST-F4 (real-clock loop). Structural gaps: zero host-loop tests
(TST-08), GPU suite vacuous without Vulkan (TST-09), bench without gates
(TST-07), empty typography integration stub (TST-06).

## 14. Modules/files reviewed vs not verified

Reviewed by inspection (this audit): all of `lib/src/**` (core, widgets,
runtime, engine incl. GPU backend structure, typography, editing,
material, gallery, live_layout), `platforms/linux`, `platforms/windows`,
`platforms/macos`, `platforms/android/host` (Rust + Java), `tests/**`,
`benches/pipeline_bench.rs`, and read-only passes over
`kairux-cli`, `kairux-web`, `kairux-ejemplos`.

Not verified (require execution/devices, explicitly out of scope here):
any test-suite execution beyond the audit's own prior phase evidence;
GPU present-mode behaviour on hardware (REN-04); TalkBack speech (A11Y-01);
X11 visual interaction (no WM in this environment); Windows/macOS
compilation (cross-targets not invoked); sibling-repo builds (cli,
ejemplos, web incl. its preview renderer — ECO §7 lists these precisely);
shader correctness beyond structural inspection; Vulkan validation-layer
output (no validation run performed).

## 15. Cross-cutting ownership/clone notes

Ownership is generally disciplined (by-value builders, borrowed layout
tree, Arc-shared cross-thread surfaces). The recurring costs are
structural: whole-tree hashing per pass (LAY-17/RT-11), per-frame string/
family clones into the borrowed DisplayList (LAY-18), write-only retained
command cloning (REN-06), and whole-layout cache clones in typography
(TYP-17). None are correctness issues; together they dominate small-tree
frame cost and are the M03/M04/M06 optimization backlog with acceptance
via allocation/bench scenarios, per the methodology in `AGENTS.md`.
