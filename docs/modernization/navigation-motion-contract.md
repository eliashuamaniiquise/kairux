# Navigation & Motion Contract (M08.0)

Status: architecture planning for M08. This document
classifies what exists today (audited at `0fd3ff1`),
fixes one unified contract on top of the existing
infrastructure, and sequences the minimum implementation
increments. It introduces no code by itself and must not
be read as implemented behavior.

## 1. Navigation inventory

| Capability | State | Evidence |
|---|---|---|
| Typed stack (`Navigator<S, R>`: push/pop/replace/pop_to/pop_to_root, results, history) | Complete (pure value; no Runtime integration) | `widgets/navigation.rs` |
| Route identity & parameters | Complete as Rust enum values (payloads allowed); no `Route` type, names, deep links, guards | `navigation.rs:3-9` documents the intentional absence |
| Transition record (`NavTransition{kind,from,to}`) + `AnimatedSwitcher`/`transition_pair` | Complete but manual wiring | `widgets/animation.rs`; gallery demo wires it by hand |
| Back chain: IME → `bind_back` (reverse) → `on_back` → focus clear; Escape/Android entry points | Complete | `runtime/pointer.rs` dispatch_back; `tests/navigation.rs` |
| Overlay-over-route Back precedence | Requires consolidation (per-app convention, not enforced) | gallery/dashboard re-implement it in handlers |
| `OverlayStack` + barrier/placement/animated host | Complete | `widgets/overlay.rs` |
| Focus trap at deepest scope, single-slot return-focus restore, non-wrapping Tab | Complete for single-level modal; incomplete for nested scopes (ambient depth counter, one restore slot, no auto-first-focus) | `runtime/focus.rs` |
| Per-route state/scroll/focus preservation | Missing/incomplete: one global StateStore with claim-or-GC; preservation today via continuous claiming or App-owned state | `tests/navigation.rs:164` pattern |
| Route lifecycle hooks | Missing (no enter/exit/mount/dispose anywhere) | grep over `lib/src` |
| Retained component boundaries | Complete as rebuild optimization; not a navigation mechanism (focus users fall back to root) | `widgets/state/component.rs` |
| Gallery main navigation | Missing: ad-hoc `State<GalleryScreen>` replace, no history, system Back unhandled | `gallery/mod.rs` |
| Dashboard section navigation | Missing: ad-hoc `Section` field replace, Back ignores sections | `kairux-ejemplos/dashboard` |
| Named routes / deep links / guards / serialization / tab coordinator / nested delegation | Missing | — |
| Spatial focus navigation, semantics `ScrollTo` | Deferred | `docs/phase-06-designs.md`; `runtime/pointer.rs` returns `false` |

Parallel mechanisms to consolidate (M08 scope, not new
subsystems): screen switching exists three ways
(`Navigator` demos, Gallery enum, dashboard field);
overlay ownership three ways (`OverlayStack`,
`Dialog`/`Toast::overlay`, `register_overlay`); Back is
fused manually per app from two layers (`bind_back`,
`on_back`); focus scoping is an ambient depth counter
separate from overlay entry identity.

## 2. Motion inventory

| Capability | State | Evidence |
|---|---|---|
| `AnimationController` (Once/Loop/PingPong/Times; play/pause/resume/seek/reverse/restart/finish), `Curve` (bezier + analytic spring), `AnimationSpec`, `Tween`/`Interpolate` | Complete; no listeners/callbacks, no delays/stagger/sequencing helpers | `widgets/animation.rs` |
| Declarative widgets (`AnimatedContainer/Opacity/Size/Padding/Translation`, `AnimatedSwitcher`) and setter macros (API-19) | Complete setters; build state machines hand-duplicated; no `AnimatedBuilder`; no `Widget`/`CtxWidget` impls; nested stateful children lose context | `widgets/animation.rs` |
| Scheduling: claim-by-key, wholesale registry replacement, monotonic tick, frame-grid pacing, suspend discards the gap, unmount reclamation | Complete | `runtime/scheduler.rs`, `runtime/mod.rs` |
| Reduced motion | Incomplete: three mechanisms (runtime finish-all, theme-token durations, per-widget claim skips); Toast expiry intentionally exempt | `scheduler.rs`, `animation.rs`, `skeleton.rs`, `progress.rs` |
| Transforms/opacity substrate (`Transform`, `View::opacity`) | Complete (M06.2); no `AnimatedScale/Rotation/Transform` widgets (manual via `Transform`+`Tween`) | `widgets/transform.rs`, `core/vector.rs` |
| Overlay animated host errors | `Fade` and `Scale` both map to opacity-only, inconsistent with `transition_wrap` Scale | `widgets/overlay.rs` |
| Four transition concepts (API-07): `motion::Transition`, `SwitchTransition`/`transition_pair`, `NavTransition`, overlay transitions | Duplicate — consolidation is the M08 goal; `motion::Transition` removal is API-30 | `motion.rs`, `widgets/navigation.rs`, findings |
| Parallel motion: scroll physics (`ScrollActivity`), `KeyboardScroll` | Complete separately; consolidation decision deferred (see §4) | `runtime/scroll.rs`, `runtime/keyboard_scroll.rs` |
| Gesture-driven progress | Infrastructure complete (`GestureDetector`, `seek`); binding manual via signals; no scrub helper | `runtime/gesture.rs`, gallery demos |
| Animation benchmarks / KPA scheduling contract | Deferred (M08 exit criteria, RT-22 staging) | roadmap M08 |

Cost classes that every transition must declare:
**layout-affecting** (`AnimatedSize/Padding`, Slide
spacers: full relayout per frame), **paint-only**
(opacity, container color/radius/elevation: layout cache
reusable, but ticking still forces Rebuild invalidation
today), **transform-only** (`AnimatedTranslation`, Scale:
render transform, layout untouched).

## 3. Unified contract

1. **One stack.** `Navigator<S, R>` remains the only
   navigation stack. No second Navigator, no global
   route registry. Apps own instances (one per tab or
   section where needed); the Runtime stays unaware.
2. **Typed routes.** Route identity and parameters are
   the enum payloads of `S`. String names, deep links
   and guards are out of scope unless a future increment
   proves need through the Gallery/dashboard.
3. **One transition vocabulary.** `SwitchTransition`
   (`Fade|Slide|Scale|None`) rendered by
   `transition_pair`/`AnimatedSwitcher` is the single
   screen-transition vocabulary; the overlay host uses
   the same mapping (its `Scale` must actually scale).
   `NavKind` maps to direction: Push → incoming from the
   end edge, Pop → incoming from the start edge,
   Replace → Fade default. A composition helper binds
   `Navigator` current + `take_transition()` to the
   switcher so apps stop hand-wiring `switch_key`.
4. **Back precedence (enforced by convention helper).**
   IME-active editor → topmost overlay (`bind_back`
   reverse order) → deepest focused `Navigator` with
   `can_pop` → `Application::on_back` → focus clear.
   Nested navigators delegate innermost-first; a
   navigator that cannot pop returns `false` upward.
5. **State preservation (implemented in M08.5).**
   Default remains App-owned state. Opt-in preservation
   via `RoutePreservation`: each navigation entry owns a
   stable id (`Navigator::entry_ids`); widgets built
   with `route_key(entry, key)` claim disjoint state per
   entry, including repeated equal route values. The
   helper snapshots scroll offsets (tracked ids) and
   logical focus on switch-away, restores them on
   return (scroll clamped by the frame, focus validated
   by the registry with the usual safe fallback), and
   registers scope-suffix retention for at most
   `max_preserved` most-recent offstage entries — older
   or removed entries reclaim through the normal
   StateStore GC. Offstage routes build nothing: no hit
   areas, focus destinations, accessibility nodes,
   layout, draw commands, gesture recognition or
   decorative animation claims; functional/app-owned
   tasks are untouched. Offstage reactive updates stay
   stale until the route becomes active again.
6. **Lifecycle.** No global hooks are added in M08.0.
   The transition record plus completion polling is the
   lifecycle surface; explicit enter/exit callbacks are
   a candidate M08.x increment only if a consumer
   (Gallery/dashboard) demonstrates the need.
7. **Focus ownership.** During a transition only the
   incoming screen's destinations are enabled (existing
   `AnimatedSwitcher` behavior). Focus restoration on
   completion returns to the incoming route's last
   focused destination when registered; until then the
   existing single-slot overlay restore governs modals.
8. **Interruption and retargeting.** A new `switch_key`
   mid-transition captures the current incoming view as
   the outgoing snapshot and restarts from current
   progress (existing controller retarget semantics);
   Back during a transition follows rule 4 and retargets
   rather than queueing. Resize during a transition is
   safe: transforms are fractional and layout-affecting
   spacers recompute per frame; no rects are cached
   across frames.
9. **Sequential/parallel.** Parallel motion is multiple
   claimed controllers in one build (existing).
   Sequential motion today is completion polling in app
   code; a controller completion callback is the
   candidate M08.x addition if proven necessary.
10. **Gesture-driven progress (implemented in M08.4).**
    `swipe_back_detector` binds an axis-locked drag
    recognizer to a claimed `AnimationController`:
    scrubbing pauses the controller and seeks it from
    displacement normalized by the logical viewport
    width (starting from the progress captured at grab
    time, so interrupting a settle is continuous);
    progress is published through a `Signal` so builds
    invalidate exactly their observing owner. Release
    commits at progress >= 0.5, or >= 0.15 with release
    velocity >= 500 px/s along the axis; otherwise the
    controller reverses to rest. The preview renders
    `transition_pair` from the outgoing snapshot toward
    the previous screen without touching history; the
    pop lands exactly once when the build consumes the
    commit decision. Arbitration policy: attach the
    detector to the navigated surface only when a pop
    is available; inner controls keep priority (a modal
    barrier above blocks the gesture entirely), and the
    axis lock leaves vertical scrolls to their owners.
    Under reduced motion, scrubbing stays direct
    manipulation while the settle finish lands
    immediately (functional timers unaffected).
11. **Reduced motion: one source.** The Runtime's
    reduced-motion predicate (host override, else theme
    token) is the only authority, exposed to builds as
    `BuildContext::reduced_motion()`. It is applied when
    controllers advance: decorative animations land on
    their final state immediately, while functional
    timers (`AnimationSpec::functional`, e.g. Toast
    expiry) advance by real elapsed time unaffected.
    Theme-token durations never collapse on their own
    (an explicit override wins in both directions), and
    per-widget claim skips (Skeleton, CircularProgress)
    consult the same predicate for their static forms.
    Scroll programmatic jumps already used it.
12. **Resource reclamation.** Controllers are owned by
    the Runtime registry (wholesale replacement per
    build); external `Arc` clones are observers.
    Unmount drops claims from the registry and the
    StateStore; no dispose hook exists or is promised.
13. **Legacy removal.** `motion::Transition` (API-30)
    is removed only after its two consumers
    (keyboard-scroll reveal, gallery legacy demo) move
    to `AnimationController`-based equivalents, with
    gallery evidence. Scroll physics (`ScrollActivity`)
    is not folded into `AnimationController` by default:
    it is evaluated on measured behavior first.

Dependency record (shared with WIN-01): keyboard focus
(Win32 `WM_SETFOCUS`/`WM_KILLFOCUS` → Runtime
window-focus) gates text dispatch; Back precedence
consumes focus state before overlays; route transitions
must not strand focus in the outgoing screen; the
navigation helper registers its Back binding at the
owner's depth so regional rebuilds swap it atomically.

## 4. Canonical M08 sequence

Minimum functional increments, in order. Each keeps the
existing suites green and uses the Gallery and dashboard
as acceptance references; none begins automatically.

- **M08.1 — Vocabulary unification + Navigator wiring.**
  Fix overlay-host `Scale`; add the
  Navigator→switcher composition helper with NavKind
  direction mapping and the Back-precedence helper;
  migrate Gallery main navigation and dashboard section
  switching onto `Navigator` (history + system Back).
- **M08.2 — Reduced-motion consolidation + paint-only
  invalidation.** Single predicate; paint-only ticks
  stop forcing Rebuild (measured against RT-22 staging
  and animation frame counts before/after).
- **M08.3 — `motion::Transition` removal (API-30). Done:**
  migrate keyboard-scroll reveal and the gallery legacy
  demo; delete the legacy implementation. A `Copy`
  compatibility adapter over `Curve` remains in
  `widgets::animation` only for published examples that
  store the type by value (removal conditioned on their
  authorized migration).
- **M08.4 — Gesture-driven transitions. Done:**
  scrub helper (`swipe_back_detector`) demonstrated as
  interactive swipe-back in the Gallery. Manual
  composition (`transition_pair` + `Transform`/`Tween`)
  proved sufficient; no `AnimatedBuilder`/new animated
  widgets were introduced.
- **M08.5 — Preservation evaluation. Done:**
  route-keyed scoped claims + bounded suffix retention
  + scroll/focus snapshots, demonstrated in the Gallery
  (text, check, scroll list, focus) with measured
  reclamation. Dashboard adoption remains a future,
  separately authorized examples increment.

Exit (unchanged from roadmap): no public `Transition`
from `motion`; animation frame counts from benchmarks
before/after; navigation/overlay suites green.

### Dashboard migration requirements (future, examples repo)

The dashboard is the integrated acceptance reference for
a later increment (not modified by M08.1 without separate
owner authorization). Migration requirements when that
authorization exists:

- Replace the `App.section` field with
  `Navigator<Section>` rooted at Overview; sidebar/rail/
  bottom-nav activation uses `replace` (depth-1 tab
  semantics) so no synthetic history accumulates, while
  detail screens later push normally.
- Render the section body through `Navigator::switcher`
  (derived Slide/SlideBack/Fade + token) instead of the
  match on `self.section`.
- Keep dialog dismissal first in Back precedence: the
  existing dialog `bind_back` registers after
  `bind_navigator_back`, per §3 rule 4; at the root both
  return `false` and the host fallback applies.
- Preserve current selection guards (Edit/Delete enabled
  states) — navigation changes must not alter the
  UiState sync design validated in M07.5.
- Acceptance: existing pilot test suite green, plus a
  Back-sequence test (dialog → section root → exit) and
  the five responsive fixtures unchanged.

## 5. M08.1 scope (implemented)

Vocabulary unification plus Navigator wiring (§4) landed in M08.1:
overlay Scale fix, composition + Back helpers, and the
Gallery/dashboard migrations as acceptance evidence.
Estimated surface: `widgets/overlay.rs`,
`widgets/navigation.rs` (helper only),
`widgets/animation.rs` (mapping only), gallery and
dashboard call sites, `tests/navigation.rs` /
`tests/animation.rs` additions. No Runtime scheduler,
StateStore, or layout changes.


## 6. M08.2 delivered — classification and measured baseline

Invalidation classification (verified against the
diagnostics counters, release, CPU headless, 480x800,
density 1.0, 30 ticks of 33 ms over a 1000 ms spec):

| Workload | Class | Root builds (before) | Root builds (after) | Regional (after) | Layout misses |
|---|---|---|---|---|---|
| Opacity 1/10/100 (root-owned) | paint-only | 29 | 29 | 0 | 0 |
| Color 1/10/100 (root-owned) | paint-only | 29 | 29 | 0 | 0 |
| Translation/Scale/Rotation (root-owned) | transform-only | 29 | 29 | 0 | 0 |
| Same modes (retained-owned) | paint/transform | 29 | 0 | 29 | 0 |
| Size (layout-affecting) | layout | 29 | 29 root / 0 retained | 0 / 29 retained | 87 |
| Navigation Slide (retained) | transform | 29 | 0 | 29 | 4 |
| Overlay Scale (root-owned) | transform+opacity | 29 | 29 | 0 | 10 |

Findings: layout measurement was already cached for
paint/transform workloads (0 misses); the demonstrated
unnecessary work was whole-root rebuilds for animations
claimed inside retained boundaries. The tick now maps
changed controller keys to their owning regions
(`RetainedRegion.animation_keys`) and queues them for
the existing regional planner (identical per-target
safety checks); any root-owned controller or blocker
keeps the conservative root path. Frame times for
subtree-dominated fixtures are within noise before/after
(the animated subtree itself dominates); the saving is
eliminating the root build function outside the region,
which grows with root size. Harness:
`tests/m082_measure.rs` (ignored; `--release
--ignored --nocapture`).


## 9. M08 final acceptance (M08.0-M08.5)

- M08.0: inventories and this contract (planning).
- M08.1: unified `SwitchTransition` vocabulary (+
  `SlideBack`), overlay Scale fixed, Navigator
  composition (`transition_token`/`switcher`) and formal
  Back precedence; Gallery migrated.
- M08.2: single reduced-motion authority with functional
  exemption; selective regional animation invalidation
  measured (retained workloads 29 root -> 0 root + 29
  regional per 30 ticks).
- M08.3: legacy `motion::Transition` implementation
  removed (API-30); internal consumers migrated; a
  `Copy` compatibility adapter remains solely for two
  published examples pending authorized migration.
- M08.4: gesture-driven swipe-back (`swipe_back_detector`,
  progress/velocity settle policy, exactly-once commit),
  demonstrated in the Gallery.
- M08.5: opt-in route-state preservation with stable
  per-entry identity, bounded retention, scroll/focus
  restoration and reclamation (this section's policy).

Partially resolved: API-30 (adapter retained, above).
Deferred platform work: physical Windows input
acceptance, physical Android M07.5/M08 acceptance,
MSVC verification, advanced IME composition and
predictive back, dashboard Navigator migration
(authorization-gated examples work).
