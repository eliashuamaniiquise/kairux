# Gesture Contract (Phase M05.1)

Status: **foundational arena implemented** with tap, axis-drag and
scroll participants. Public gesture APIs (double tap, long press,
pan, pinch, rotation, fling) are **planned for M05.2/M05.3**, not
implemented here.

## ADR-014: One arena per pointer sequence, inside the one dispatcher

The gesture arena is a runtime-internal arbitration structure owned
by `Runtime` pointer dispatch — not a second event system and not a
replacement for hit testing. Hit testing (existing `Frame` areas)
decides *who may participate*; the arena decides *who wins*.

### Lifecycle

Each participant recognizer has an explicit state:

- `Pending` — registered, no verdict yet.
- `Accepted` — won arbitration; receives the rest of the sequence.
- `Rejected` — lost arbitration; its successful callbacks are
  permanently suppressed for this sequence.
- `Cancelled` — sequence ended by cancel/host loss while pending.
- `Completed` — accepted and finished normally (tap on up, drag to up).

The arena itself is created at `PointerDown`, resolves at most one
winner, and is destroyed at `PointerUp`/`PointerCancel` (or runtime
suspension/termination paths that cancel contacts).

### Deterministic arbitration rules (M05.1)

Registration order at contact start (innermost control first):
axis-drag (pointer-binding controls), vertical scroll (when the
point lies in a scroll area), tap (when a plain button was hit).

On each `PointerMove`, recognizers evaluate the displacement from
the contact start against the slop threshold (default 14 logical px,
`Runtime::set_touch_slop`; the value carries over Android's previous
host constant, expressed in density-independent logical pixels):

1. Below slop: everyone stays `Pending`. Captured controls keep
   receiving provisional movement exactly as before M05.1.
2. Beyond slop, dominant axis wins: horizontal-dominant accepts the
   axis-drag participant; vertical-dominant accepts scroll when a
   scroll participant exists. Equal axes accept nobody this event.
3. Beyond slop with no applicable participant: tap is rejected
   (generic drag wins unnamed) and the pressed visual is cancelled.
4. First acceptance rejects every other participant. The winner
   receives all remaining events of the sequence.
5. On `PointerUp`: a still-pending tap accepts (and the existing
   click path runs only if the existing same-button check also
   passes); an accepted drag completes through the existing captured
   `Up` invoke; an accepted scroll completes silently (no click, no
   binding `Up`).
6. On `PointerCancel` (host loss, suspension, wheel takeover):
   pending participants become `Cancelled`, capture is released, no
   click can result.

Rejected participants never dispatch successful callbacks, and a
rejected tap can never become a click by moving back inside the
button. Multiple contacts own independent arenas; ending one contact
never touches another's participants (non-primary contacts are
tracked but dispatch no control side effects in M05.1).

### Recognizer contract (internal, for M05.2)

Recognizers implement a crate-internal trait: `on_move` may claim,
reject or stay pending per event; `on_up` resolves tap-like
recognizers; `on_cancel` releases state. Deadlines are expressed as
monotonic timestamps evaluated from event times and `tick` — M05.1
registers no timers (tap has no deadline, preserving the unlimited
press duration of the pre-arena click path; tap timeout and
long-press deadlines arrive with their recognizers in M05.2).
Movement thresholds are logical pixels, compared on displacement
from the contact start, not on per-event deltas.

### Scroll integration (minimum, M05.1)

When scroll accepts, the runtime applies vertical deltas from the
contact anchor point through the existing `Frame::scroll_vertical_id`
(innermost-first with remainder chaining, GST-04 preserved),
including the virtual-window repopulation check used by wheel
scrolling. Scroll physics, fling and nested-scroll policy beyond the
existing remainder chaining belong to M05.3.

### Diagnostics

Actual resolutions are counted: accepted/rejected participant
verdicts and cancelled sequences, plus live contacts/arenas
(`DiagnosticsInfo` fields and `Runtime` getters). Raw pointer events
are not counted as gestures.
