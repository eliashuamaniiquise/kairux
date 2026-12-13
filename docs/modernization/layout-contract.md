# Kairux Layout Contract (Phase M03)

The single layout engine's public contract after M03. ADRs L1–L7 record
decisions and rejected alternatives; finding IDs refer to
`../audit/findings.md`.

## ADR-L1 — `Length`: one dimension vocabulary

```rust
pub enum Length { Auto, Fixed(f32), Fill, Percent(f32) }
```

- `Auto` — intrinsic size (default when no setter is called).
- `Fixed(px)` — fractional logical pixels. Resolved at measure time to
  whole logical px by `f32::round` (half away from zero).
- `Fill` — the reference size (parent's offered max on that axis) when
  bounded, intrinsic otherwise. Inside a flex parent it also weighs as
  tight flex 1 on the main axis (`effective_flex` in the engine).
- `Percent(fraction)` — fraction of the reference size (`1.0` = 100%).
  Unbounded reference ⇒ behaves as `Auto`. Percentages above 1.0 are
  legal; the resulting overflow is reported, never silently clipped.

**Reference** = the offered constraint maximum on that axis at measure
time (parent allotment before the node's own padding is added back —
lengths are *outer* sizes, padding included; see ADR-L7).

**Sanitization (documented, programmatic defense):** negative, `NaN` and
infinite inputs clamp to `0.0` in constructors and `From` conversions
(`usize`/`u32`/`i32`/`f32`/`f64` all convert). This is a safety net for
computed values, not a license to accept invalid literals silently in
macro grammar (see literal policy below).

**Precedence:** explicit desired length → min/max length clamps (min
wins on conflict) → offered minimums from constraints. A parent flex or
stretch allotment at arrange may still override the arranged rect: a
`Length` is the node's *measured desire*, exactly like today's explicit
`SizedBox` sizes inside a stretched column.

**Consumers:** `View::{width,height,size,min_width,max_width,
min_height,max_height}` now take `impl Into<Length>` (source-compatible:
integer literals and `usize` variables keep working);
`Container::{width,height,size}` likewise. `SizedBox` keeps exact
`usize` pixel semantics (it is a pixel-exact spacer, not a desired-size
declaration). `View::constrained(BoxConstraints)` is unchanged.

**Rejected:** string dimensions (no parsing in the engine); a
`Length` newtype per axis (one enum suffices; axis is positional);
percent-of-perceived-size variants beyond the offered max.

### Literal policy for `ui!` (M02 grammar input, decided in M03)

| Sketch | Meaning |
|---|---|
| `120.0` / `120` | `Length::Fixed(120.0)` |
| `Fill` | `Length::Fill` |
| `Auto` | `Length::Auto` |
| `Percent(0.5)` | `Length::Percent(0.5)` |
| `-4.0`, `NaN`, `inf` literals | **compile error** in the macro (rejected by the parser, not sanitized) |

`padding: 16.0` / `spacing: 12.0` in the sketch map to whole-logical-px
padding/gap values (the existing `usize` setters accept the literal's
rounded value — the macro defines the coercion once, in M02; engine
padding remains whole px by design, ADR-L3).

## ADR-L2 — Constraints: bounded vs unbounded, zero is real (LAY-01/02/03)

`BoxConstraints { min_width, max_width: Option<_>, min_height,
max_height: Option<_> }` is the measure-time contract.

- **`None` maximum = unbounded** (intrinsic probe). **`Some(0)` = a real
  zero bound.** The historical width-0 sentinel is gone from the engine
  core; only the compat `Layout::measure(w)` entry still maps `0` to
  unbounded at its boundary (documented there).
- **Minimums propagate**: Box passes its min fields down (deflated by
  padding), SafeArea deflates by its pads, stacks pass 0 (a parent's
  minimum does not force children), and every measured size clamps to
  the offered minimum. Flex distribution respects per-child minimums
  (Box mins + min-lengths) in both measure (shares) and arrange
  (total-advance floor).
- **Offered maximums do not clamp measured sizes.** Exceeding an offered
  max is *overflow*: paint is clipped by ancestors/viewport as before,
  and the debug inspector reports it (ADR-L5). Self-imposed maxima
  (Box `max_*` fields, max-lengths) do clamp — those are the node's own
  contract, not its parent's offer.
- **Incompatible ranges**: normalized at construction (`max = max(max,
  min)`, minimum wins — unchanged since the type's introduction).
- Leaf behavior at bounds: `Image`/`Custom` cap width to the bound
  (`Some(0)` ⇒ 0); single-line `TextField` clamps to inner width when
  the bound exceeds padding, keeps natural width otherwise (historical,
  padding-saturation is not a deliberate zero); wrapped `Text` wraps at
  the bound including per-character at zero; unwrapped `Text` measures
  natural (overflow visible/reported).

## ADR-L3 — Insets: three distinct concepts, one new name

- **Layout padding** — uniform `View::padding` (whole px) and
  `EdgePadding` per-side *minimums* used by `SafeArea`. Whole logical
  pixels by design (padding is structural, not a window metric).
- **System insets** — `WindowInsets` (= alias `Insets`): fractional
  logical px host-reported areas outside the drawable frame.
- **Keyboard occlusion** — separate `ViewportInfo` metric; folded into
  SafeArea's effective bottom inset only at the SafeArea boundary
  (07H.2 contract, unchanged: resized hosts report 0 occlusion, so no
  double shrink; nested SafeAreas consume once per subtree).

No asymmetric-padding engine change in M03: per-side padding would have
to replace uniform-padding math in layout, compositor and damage
simultaneously; `SafeArea` with minimums is the supported per-side
padding mechanism (documented semantics: enabled side pads
`max(remaining_inset, minimum)`).

## ADR-L4 — Flex distribution (LAY-09)

Algorithm (both axes; vertical mirrors horizontal since M03):

1. Measure every child at the full inner bound first.
2. Fixed-size siblings (effective weight 0) keep their measured main
   size. The remaining pool (bound − padding − gaps − fixed) is shared
   by flex children **sequentially**: `share_i = pool_remaining × w_i /
   w_remaining`, integer-floored, residue to the last flex child,
   saturated at zero — then floored at the child's minimum (total
   advance in arrange; share-as-bound in measure re-measure).
3. Flex children are **re-measured at their share** (both axes in
   bounded contexts), so wrapped content heights/widths match the
   distribution. `Fill` length = tight weight 1. `FlexibleFit::Loose`
   keeps the measured size inside the reserved share (start-aligned).
4. Grow-only: flex distributes surplus over measured-at-share sizes; it
   never shrinks a child below its measured size except by clamping to
   the share bound at re-measure. In unbounded main-axis space
   (scroll content, intrinsic probes) flex contributes its intrinsic
   size (extra = 0).
5. `Spacer` is an empty flex-1 box. Main-axis alignment applies only
   when no flex child consumes the free space; cross-axis stretch is
   the `stretch` flag / `CrossAxisAlignment::Stretch`.

## ADR-L5 — Overflow policy and inspector data (LAY-04/05/07)

Engine-preserved data per node: measured size (pre-arrange), allocated
size, offered constraints (`local_constraints`), arranged child offsets.
The debug inspector computes spill per axis as
`max(extent − allocated, extent − offered_max)` against **both**
references, so parent-grown rects no longer hide overflow (root/stretch
false negatives fixed). Exemptions, by design: scrollable content (the
`Scroll` node itself; a degenerate zero-height Scroll with content *is*
reported), overlay layers above a Stack base, subtrees under
`OverflowPolicy::Allow` (inherited). Left/top attribution remains
narrow (aligned single-child boxes; unsigned offsets make far-edge spill
the common case) — documented inspector output, M09 may refine.
`OverflowPolicy::{Visible,Clip,Allow}` semantics unchanged from 07H.2.
The inspector remains debug-only; release carries only the data fields
above (measured sizes, constraints), which layout itself needs.

## ADR-L6 — LayoutBuilder convergence (RT-12/13)

- Contract: the closure receives the allotments recorded for its key by
  the previous measure pass (fallback: viewport-derived bounds on pass 1).
- Passes measure the applied tree on **every** rebuild that claims
  builders (cache makes this ~free when nothing changed), rebuild while
  allotments change, **at most 2 corrections** per rebuild (plus the
  initial build = 3 builds worst case). Non-convergence renders with the
  last measured allotments and warns once per episode (debug build).
- Measure errors keep previous constraints and warn once; they never
  store an empty map silently. Duplicate builder keys are a build error
  (`DuplicateKey`), like duplicate state claims. Keys whose builders
  disappear are pruned from the recorded map on the next applied build.
- Identity/state preservation is the existing transactional claim system.
  M04.3 retained boundaries exist, but any tree containing LayoutBuilders
  keeps the root rebuild path (recorded fallback), so this convergence
  loop is unchanged.

## ADR-L7 — Unit compatibility (LAY-21)

- Engine-internal sizes stay **whole logical px** (`usize`). Fractional
  values exist only at API boundaries resolved once at measure
  (`Length`, text metrics) and in host metrics (`WindowInsets`,
  viewport). Pixel counts (`RgbImage`) are unitless counts, never lengths.
- `View::width/height` (and min/max) are **outer** sizes (padding
  included). `Content::Box` explicit fields (via `SizedBox`/
  `ConstrainedBox`) are **content-box** (padding added on top) —
  pre-existing asymmetry, now documented at both sites; changing it
  would silently resize existing layouts.
- Box precedence: child available = explicit → max → **min raises above
  both**; result size re-applies max then min (min wins).
- Rounding boundaries are per-subsystem and documented at their sites
  (SafeArea pads `ceil`, lengths `round`, overlay anchors `round`,
  viewport fallbacks `ceil`) — unification of rounding is M09 tooling
  work, not a layout-contract change.

## Flex/Stack/Wrap/Positioned contract (LAY-06/09/22)

- `Stack` intrinsic size = base child's size; `Positioned` children do
  not participate (by design). Positioning outside `Stack` is a debug
  assertion. Positioned overflow past the far edges is intentional
  content (exempt from inspector reports against the Stack).
- `Wrap` packs greedily at the measured width, re-packs at the allocated
  width in arrange (identical in bounded contexts), ignores flex
  weights, and is horizontal-only (vertical wrapping is a `Column` of
  rows). A child wider than the inner width gets its own line and
  overflows (reported).
- **Grid: not implemented in M03 (decision).** Justification: no current
  consumer needs track sizing beyond what `Row`/`Column` + flex + `Wrap`
  express; a CSS-Grid-class system is unjustified complexity now.
  Contract sketch if revisited post-M02: fixed/flexible column tracks
  via `Length`, uniform gaps, row-major auto-placement — to be designed
  against a real Gallery/ecosystem need, not speculatively.

## Intrinsic sizes (LAY-10, pinned semantics)

`Frame::intrinsic_size` probes with unbounded constraints (no cache):
`RowOrColumn` prefers the row (fits), `Wrap` packs one natural line,
`Scroll` intrinsic height is 0 (its height comes from allocation),
wrapped text measures one natural line, `SafeArea` intrinsic includes
minimums only (insets are runtime-supplied, not intrinsic). These are
now the documented semantics; `intrinsic_size_at(width)` remains a
possible M09/M06 addition, not M03 scope.

## Transform passthrough (M06.2, ADR-T1)

`Content::Transform` is layout-transparent: measure delegates
to the child with the node's constraints (minus padding
inset) and takes the child's size; arrange propagates the
full allotment (including at the root) so allotment-dependent
children behave as unwrapped. Transform values are excluded
from layout fingerprints (cached measures survive
transform-only changes) and included in paint fingerprints.

## SafeArea & Scroll/VirtualList contracts (LAY-16/20, unchanged core)

SafeArea keeps the 07H.2 contract (consumed/unconsumed threading,
per-side enable + minimums, density/orientation via viewport metrics,
keyboard occlusion only when the host does not resize). Scaffold/AppBar
inset conveniences are M07. Scroll returns its capped width at measure
(LAY-08 fixed); VirtualList height follows ADR-L6's sibling mechanism
in `virtual_list.rs` (explicit → flex allotment → 320 default).
