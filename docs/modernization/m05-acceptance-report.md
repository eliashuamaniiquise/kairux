# M05 Acceptance Report — Interaction Subsystem (M05.1–M05.4)

Status: **M05 accepted** at the M05.4 close (baseline `b7c3c23`).
This report consolidates contracts, verified behavior, corrected
defects, measurements and remaining limitations for the whole
interaction subsystem. It does not rewrite earlier phase reports;
where earlier counts were superseded (M05.2 Vulkan total), the
reconciliation is recorded in `docs/audit/findings.md`.

## Final architecture (one of each)

- One normalized pointer envelope (`PointerId`, device, `time_us`,
  modifiers) translated only by hosts (ADR-010/011).
- One gesture arena per contact inside the one dispatcher
  (ADR-014): binding-drag, tap, detector participants, scroll —
  first claim wins, vertical tie-break; collectives for two-contact
  scale/rotation (ADR-017); deadlines on the anchored host clock
  (ADR-016) and the single runtime clock for hover/tooltip
  (ADR-022, GST-06 closed).
- One canonical scroll state per container in the frame
  (ADR-019): logical position plus visual-only overscroll,
  per-axis innermost-first consumption with remainder chaining;
  runtime-owned ballistic/spring/programmatic activities by
  elapsed time.
- One `ScrollController` ownership model (ADR-020): bounded queue,
  drain at tick/flush, host wake on enqueue, change-only metrics.
- Fixed-extent virtualization with window-only construction and
  structural anchoring (ADR-021); variable extents deferred.
- Detector mounting incarnations (M05.3 §20) enforced at fire
  time; arena-loss `Cancel` delivery with provisional-commit
  deferral in framework controls (ADR-023).

## Defects confirmed and corrected in M05.4

1. **Ballistic flings died after one step** (`a0e56f1`). Float
   cancellation noise (`-3.8e-6`) in the consumption remainder was
   read as a bound hit by an exact `!= 0.0` branch. A 2500 px/s
   release traveled ~40 px instead of the analytic 618.75 px.
   Residuals < 0.001 px now snap to zero in `scroll_area_by`.
2. **Provisional `Down` leaked committed state** (`f0e0e6e`,
   ADR-023). `PointerPhase::Cancel` did not exist; slider value
   jumps and text-field cursor/selection moves made at `Down`
   survived losing the arena to scroll. Fixed by delivery +
   deferral + restore (see gesture contract). Tap-to-commit on
   release and pinned host-cancel semantics preserved.
3. **Wheel fought residual momentum** (`e760838`). Wheel deltas
   during a fling now interrupt activities on the containers they
   actually move.
4. **Hover age froze on idle flushes (GST-06)** (`e760838`,
   ADR-022). One runtime clock now advances in `flush` as well.
5. **`ScrollFirst` matched only vertical fling targets**
   (`f0e0e6e`). The claimed axis is carried through.

## Acceptance results (deterministic probes)

`tests/interaction_acceptance.rs` (16 tests) plus the M05.1–M05.3
suites (`gesture_arena`, `gesture_recognizers`, `scroll_engine`,
`interactive`, `textfield`, `accessibility`, `virtual`):

- Lifecycle: down/move/up/cancel complete or cancel sequences
  release contacts, capture and arenas; rejected recognizers emit
  no end callbacks; accepted gestures terminate exactly once;
  removal/reinsertion never transfers an in-flight or deferred
  gesture across incarnations (mid-gesture removal, deferred
  single tap replacement cases tested).
- Provisional controls: slider vertical drag inside scroll
  restores the pre-press value while the container scrolls; tap
  commits on release; text-field vertical drag restores the
  pre-press selection and keeps focus/text.
- Physics (elapsed-time, simulated 60/90/120 Hz sampling):
  ballistic displacement is step-size independent within 4 px
  tolerance; a 2500 px/s release settles from offset 80 to
  698.77 (analytic 698.75) and returns `frame_wait` to idle;
  one 60 s tick settles without overshoot beyond bounds;
  suspension freezes physics and resume continues it;
  reduced-motion collapses programmatic animation to a jump;
  nested fling residual transfers once to the outer container
  (bounded, counted) and settles. Wheel interrupts a fling and
  no residual movement follows. Content-bounds clamping holds
  during motion (GST-13 lossy policy by design).
- Controller lifecycle: stale-controller commands never drain
  into a replacement container reusing the `ScrollId`;
  commands queued before attachment apply once the same
  controller mounts before a drain; stop/jump/animate/ensure-
  visible covered in `scroll_engine.rs`; notifications dedupe.
- ScrollBar: thumb size/position derive from metrics snapshots;
  drag drives the controller (covered in `scroll_engine.rs`);
  no independent offset exists. Styling polish remains M07.
- Virtualization: 12 constructions initially, +14 per middle
  jump, identical at 1,000/10,000/100,000 items (400 px viewport,
  40 px rows, overscan 2; debug profile); one root build per
  jump (~0.4–0.6 ms build in that configuration). Plain
  drag+fling executes zero root builds (geometry-only updates).
  Retention follows the documented policies (`KeepVisited`
  default is unbounded by design; `Bounded`/`VisibleOnly` bound
  it — see `virtualization-contract.md`); anchoring verified in
  both directions.

## GST classification at M05 close

| ID | Status |
|---|---|
| GST-01 | Fixed (M05.2 recognizers; M05.3 fling) |
| GST-02 | Fixed (M05.1 envelope) |
| GST-03 | Fixed (M05.1 arena; M05.3 horizontal wheel) |
| GST-04 | Fixed (M00.1 chaining) |
| GST-05 | Fixed (M05.1 wheel takeover; M05.4 Cancel delivery) |
| GST-06 | **Resolved (M05.4, ADR-022)** |
| GST-07 | By design (slider press does not focus; historical) |
| GST-08 | Decided (losable to scroll; M05.4 provisional deferral) |
| GST-09 | Confirmed limitation (hover device fidelity) |
| GST-10 | Fixed (M05.1) |
| GST-11 | Confirmed limitation (rectangular hit shapes only) |
| GST-12 | Partial (logical-px units + `horizontal_delta`; per-notch magnitude host-defined) |
| GST-13 | Retained documented policy (lossy shrink clamp) |
| GST-14 | Policy defined; applied M05.1 and M05.4 (`PointerPhase::Cancel`) |

## Native validation (physical device only)

the authorized physical POCO device (Android, Gallery host): vertical and
horizontal drags, page fling settling to identical frames,
contact interruption of a fling, deferred tap, stationary long
press, controller Jump/Animate with the horizontal tail painted,
virtualized Lists scrolling, and the new removal demonstration
(tap counts normally; the sub-300 ms remove/restore sequence
cannot be completed through sequential ADB taps — round-trip
latency exceeds the window — so incarnation isolation rests on
the deterministic synthetic proof). Simultaneous physical
multi-touch remains unverified. Desktop hosts were not exercised
in M05.4 and are not claimed beyond their existing evidence.

## M06 handoff (recorded in findings.md)

- Android HOME + hot relaunch wedges the presentation queue
  (blank surface; `BufferQueueProducer` dequeue stuck). Runtime
  suspend/resume is contract-verified; presentation recovery is
  M06 acceptance work.
- Subtree transforms for collective scale/rotation are not
  rendered (values only).
- Scroll damage/composition limits unchanged (REN-14);
  fractional-offset paint/hit agreement is the standing check.

## Validation counts

At the M05.4 close: **817 default / 860 Vulkan** executed
(zero failed, four ignored), i.e. the reconciled M05.3 baseline
(801/844) plus the 16 acceptance probes. `cargo check
--workspace --all-targets`, Clippy `-D warnings` (default and
`--features vulkan`), release-profile check, and full CPU +
Vulkan-feature regressions pass. Vulkan-feature results are
compilation/execution of the test suite, not GPU-execution
claims.
