# Scroll Contract (Phase M05.3)

Status: **implemented** for vertical and horizontal scrolling with
clamping/bouncing physics, fling, nested chaining and controllers.
Variable-extent virtualization and advanced anchoring are specified
separately in `virtualization-contract.md`.

## ADR-019: Axis-aware canonical scroll state

One representation owns every scroll container's geometry:

- `Content::Scroll { id, direction, physics, child }` in the view
  tree (axis and physics travel with the view, like other layout
  inputs).
- `Frame` owns the authoritative runtime geometry per `ScrollId`:
  logical `position: (f32, f32)` (always clamped per physics rules
  at consumption time), visual `overscroll: (f32, f32)`, and the
  last rendered `ScrollArea { axis, physics, clip, viewport extent,
  content extent, max offset }` used by paint, hit testing and
  metrics. Widgets never keep parallel offsets; `BuildContext`
  receives a vertical-projection snapshot for legacy consumers
  (VirtualList windows, keyboard reveal).
- Units are logical pixels throughout. Positions may be fractional
  internally (physics integrates in f32); paint and hit testing
  consume `position + overscroll` as the effective translation, so
  hit areas always match what is drawn, including while overscrolled.
- The compositor writes back the clamped logical position each
  render: shrinking content permanently reduces the offset (GST-13
  lossy policy, unchanged and documented here). Zero-size viewports
  and empty content clamp to offset 0 with `max_offset == 0`.

`scroll_by_at(x, y, dx, dy)` is the single consumption entry point:
components are consumed independently, innermost area first per
axis, each area clamping what it can on its own axis and passing the
remainder outward (GST-04 chaining, now cross-axis: a horizontal
inner container never eats vertical delta). After chaining, any
remaining per-axis delta becomes overscroll on the innermost
bouncing container of that axis (resistance 0.5, cap 120 logical px);
with no bouncing container the remainder is discarded. Sum of
consumed + remaining is always coherent — a delta is never applied
twice.

## Physics and activities (ADR-019 continued)

`ScrollPhysics::{Clamping, Bouncing, Never}` per container:

- **Clamping** (default, historical behavior): logical position
  clamps to `[0, max]`; remainders chain outward.
- **Bouncing**: beyond-bound drag converts to visual overscroll
  (position stays clamped); release springs overscroll to zero.
- **Never**: user drags/wheel do not move the container (deltas
  chain outward untouched); programmatic commands still apply.

Runtime activities per scroll id (`Idle` when absent):
`Dragging` (arena scroll accepted), `Ballistic` (fling decay),
`SpringBack` (overscroll settlement), `Programmatic` (controller
animation). Physics integrates with elapsed monotonic time, never
frame counts: fling velocity decays exponentially
(`v *= exp(-dt/τ)`, τ = 250 ms, displacement integrated
analytically), springs decay overscroll exponentially (τ = 90 ms,
settle below 0.5 px), programmatic animations use ease-out cubic
over their duration. Reduced-motion preferences collapse programmatic
animations to jumps (existing `reduced_motion` resolution).

### Fling (ADR-019 continued)

On release of an accepted scroll gesture, the contact's bounded
velocity estimate (M05.2) becomes ballistic velocity in offset
space if it exceeds 50 px/s on the container axis (clamped to
8000 px/s). Ballistic residual hitting a bound transfers **once**
to the next outer container of the same axis containing the anchor,
with the decayed velocity — energy never ping-pongs indefinitely,
and every transfer is counted in diagnostics. A new contact on the
area, a programmatic command, suspension or termination interrupts
the activity; a wheel delta applied through the shared application
path interrupts activities on exactly the containers it moves
(M05.4), so user wheel input never fights residual momentum.
Activities request frames only via `frame_wait`
deadlines derived from their own progress; settled activities
return the runtime to idle.

## ADR-020: ScrollController ownership

`ScrollController` is a clonable handle (`Arc` inside) holding a
stable `ScrollId`, a bounded command queue (64; newest dropped when
full) and metrics observers. It is linked to a container when a
`ScrollView` built with `.controller(...)` registers it during a
build; the runtime registry maps `ScrollId -> controller inner` and
is replaced atomically per applied build (owner-tagged for regional
replacement). Commands issued from callbacks queue and wake the
runtime; they drain at tick/flush boundaries. Commands for an
absent/replaced container are dropped at drain (the registry points
at the current container's controller, never a stale one), and a
re-registered same controller keeps receiving commands because apps
hold the same handle in component state. `jump_to`/`scroll_by` apply
immediately at drain (clamped per physics; `Never` does not block
programmatic movement); `animate_to` runs a `Programmatic` activity;
`stop` cancels the current activity in place; `scroll_to_start/end`
jump to the resolved bounds; `ensure_visible` performs the minimal
programmatic adjustment bringing a content range into view.
Metrics observers fire only when the published metrics actually
change (offset, extents or activity), so observer callbacks that
set signals cannot loop rebuilds.

## Wheel normalization

`Event::Scroll` carries `delta` (vertical) and `horizontal_delta`
(both logical px; positive vertical lowers the offset like before,
positive horizontal moves right). X11 button 4/5 = vertical wheel
steps (±18 logical px, unchanged), buttons 6/7 = horizontal steps,
Shift-held wheel swaps axes at the host boundary. Android mouse
wheel (`ACTION_SCROLL` axis values) maps the same way. Discrete
hosts keep discrete steps — no trackpad precision is invented, and
wheel input never triggers fling (no double inertia).

## Nesting and modal rules

Chaining is per-axis innermost-first as above. Modal barriers are
hit-testing facts: a wheel/drag whose anchor lies under a modal
barrier never reaches covered areas because those areas are not
registered under the barrier clip. Captured controls (slider/text)
keep the M05.1/M05.2 policy: vertical-dominant drags can be taken
by scroll; horizontal drags stay captured. Virtualized children
participate through their window: scrolls that leave the built
window trigger the existing window-repopulation rebuild, others
only repaint (M05.1 behavior, preserved).

## Scrollbar

`ScrollBar` renders thumb position/extent from the metrics snapshot
installed into each build (no duplicate state) and drags the thumb
through its controller. It is a plain widget: no scrolling state of
its own. Styling beyond metrics-driven geometry is M07.
