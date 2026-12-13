# Pointer Input Contract (Phase M05.1)

Status: **implemented in M05.1** for Linux and Android hosts; Windows
and macOS hosts are updated to the same envelope with their existing
partial capabilities (primary-button only, no synthetic measurements).

## Vocabulary

- **Pointer event**: one normalized occurrence delivered to
  `Runtime::dispatch` (`PointerDown`, `PointerMove`, `PointerUp`,
  `PointerCancel`, `Hover`, `PointerLeave`).
- **Pointer contact**: a sequence from `PointerDown` through movement
  to `PointerUp` or `PointerCancel` for one stable `PointerId`.
- **Pointer routing**: assigning a contact to recognizers and controls
  (hit path, capture, arena) inside the one dispatcher.
- **Hit testing**: mapping a logical point to the topmost registered
  areas of the existing visual tree (`Frame` hit areas). Rectangles
  only (GST-11 model limit, unchanged).
- **Pointer capture**: exclusive delivery of a contact's movement to
  one pointer-binding control until release, rejection or cancel.
- **Gesture/arena**: see `gesture-contract.md`.
- **Scroll offset/physics**: canonical axis-aware state with
  runtime-owned physics (M05.3, `scroll-contract.md` ADR-019).

## ADR-010: Stable pointer identity during a contact sequence

`PointerId(pub u32)` identifies one contact for its whole sequence.
Hosts MUST supply the platform's stable per-contact identifier:
Android's `AMotionEvent` pointer id (never the transient array index),
`0` for the single core pointer on hosts without multi-pointer
reporting (X11 core events, Windows/macOS primary paths in M05.1).
`PointerId::PRIMARY` is `0`, which is also what the legacy
`pointer_down/up/move/cancel(x, y)` runtime methods synthesize.

The runtime tracks one sequence per live `PointerId` (cap: 16 active
contacts; excess contacts are ignored by the runtime and finished as
handled by hosts). Only the primary sequence (the first active
contact) drives the single-press `Frame` state and interactive
controls in M05.1; additional contacts are tracked for arena
independence and diagnostics, and their recognizers never dispatch
tap/click side effects. Multi-contact recognizers are M05.2.

## ADR-011: Native normalization lives in hosts; arbitration lives in the runtime

The normalized envelope carries, per pointer event: stable
`PointerId`, `PointerDevice` (Mouse/Touch/Pen/Unknown as reported by
the host), monotonic `time_us` (microseconds from the host monotonic
clock; `0` when a host genuinely cannot supply one), button state
(`PointerButton`, primary only in M05.1) and `KeyModifiers` snapshots.
Coordinates are logical pixels of the frame buffer (`usize`); hosts
convert from physical/native coordinates with density and content
rects and use the `usize::MAX` sentinel outside the window.

Hosts translate only: no slop decisions, no scroll synthesis, no
capture policy. Android's previous host-side slop→`PointerCancel`+
`Scroll` machine and capture bypass moved into the runtime arena
(M05.1); Linux motion while pressed is `PointerMove`, never `Hover`
(GST-10). Pressure and tilt are not represented: no current host
path measures them reliably, and none are invented.

## ADR-012: Routing uses the sequence's initial hit path; capture is arena-mediated

A contact's participants are registered once at `PointerDown` from
the hit path of the last rendered frame (topmost button, its pointer
binding if any, and every scroll area containing the point,
innermost first). Rebuilds during a contact do not re-register
participants (the sequence keeps its initial path); a participant
whose control disappears is rejected through the existing
capture-session identity check instead of silently transferring the
gesture. Overlay/modal gating happens at hit-test time in `Frame`
(captures use the recorded area rect), so a modal barrier continues
to shield covered controls exactly as before.

Capture ownership: a pointer-binding control (slider, text field)
holds capture provisionally from `Down`. If arena arbitration later
accepts the vertical scroll participant, capture is released and the
binding stops receiving events (GST-08 policy decision, M05.1):
vertical-dominant drags starting on captured controls scroll instead
of monopolizing. Horizontal acceptance keeps capture to the end.

## ADR-013: Public compatibility for the extended envelope (GST-14)

Extending struct variants is source-breaking for literal
construction and field-exhaustive patterns; adding
`#[non_exhaustive]` would also break downstream exhaustive matches
while hiding future variants. M05.1 therefore chooses an explicit,
documented migration over silent breakage:

- `PointerDown/Move/Up` gain `pointer`, `device`, `time_us`,
  `modifiers`; `Hover`/`PointerLeave` gain `pointer` and `time_us`;
  `PointerCancel` becomes struct-carried (`pointer`, `time_us`).
- Associated constructors (`Event::pointer_down(button, x, y)`, …)
  supply legacy defaults (`PRIMARY`, Mouse, `0`, no modifiers) for
  mechanical migration of simple sites.
- Downstream exhaustive matches need the new fields (or `..`);
  downstream construction needs the new fields or the constructors.
  `editor-codigo` (the consumer broken by the 07G variant addition)
  is recorded for migration in `api-migration.md` §3f and is not
  modified in this phase (secondary repository).
- Policy going forward: prefer new carrier structs and constructor
  helpers over adding fields; any further field addition is a
  documented minor-version break with a migration entry.

No other public enum gains variants in M05.1.

## Timestamp domains (M05.2 audit)

Hosts supply monotonic timestamps in their own clock domains:
Android `getEventTime` is uptimeMillis; X11 event `time` is a
32-bit millisecond server timestamp that wraps every ~49.7 days.
The runtime anchors the most recent (host_time, Instant) pair and
unwraps X11-scale wraparound by the half-range rule, so gesture
deadlines compare consistently across hosts and synthetic tests.
Events with `time_us = 0` (legacy constructors) carry no timing
information and never move the anchor. Event order within a contact
is host order; timestamps are never reordered internally.

## ADR-022: One runtime clock for hover and tooltip timing (GST-06, M05.4)

The runtime keeps a single monotonic clock, `now_hint`: the maximum
instant observed through `dispatch` (real `Instant::now()` at entry),
`tick(now)` (host-supplied), and `flush` (the flush instant or real
now). Hover age, tooltip waits and build-context snapshots read only
this clock, so ages never freeze at an unrelated rebuild and never
compare across domains. `frame_wait(now)` tooltip waits are computed
against the same domain; hosts pass instants from the same monotonic
source they pass to `tick` (all in-tree hosts use std `Instant`).
Host event timestamps (`time_us`) remain the separate ADR-016 domain
used solely for gesture deadlines (double-tap windows, long press)
and velocity estimation; they are anchored to runtime instants only
through the pair recorded at observation time and are never compared
with `hover_age`. No timer threads exist: a pending tooltip schedules
exactly one wake via `frame_wait`, announces once at its deadline in
`tick`, and then rests with `frame_wait == None`.
