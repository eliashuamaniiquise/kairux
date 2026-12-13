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

## M05.2 recognizers and public API

Status: **implemented** for tap, double tap, long press, axis drag,
pan, pinch scale and rotation through `GestureDetector` (below).
Scroll physics, fling and subtree transforms remain M05.3/M06.

### ADR-015: Double tap defers a configured single tap

A detector with `on_double_tap` (and optionally `on_tap`) parks its
first tap as a pending record (target detector, position, deferred
event) instead of firing `on_tap` immediately. Resolution:

- Second tap on the same detector within the interval (runtime
  setting, default 300 ms) and spatial tolerance (twice the touch
  slop from the first tap): `on_double_tap` fires once; the deferred
  single tap is discarded.
- Second tap outside tolerance or on another target: the deferred
  single tap fires first, then the new tap becomes pending.
- Second sequence cancels/rejects (drag, scroll win, cancel): the
  deferred single tap fires at that moment.
- Deadline expiry (scheduler `tick` via `frame_wait`): the deferred
  single tap fires.

Detectors without `on_double_tap` never defer: their `on_tap` and
plain `Button` clicks fire on release with zero added latency.

### ADR-016: Long press and gesture deadlines share host-clock anchoring

Long-press (default 500 ms, per-detector override) and double-tap
expiry are deadlines evaluated in `tick` and advertised through
`frame_wait` — no threads, no polling while idle. Event timestamps
are host-monotonic (`time_us`); the runtime anchors the host clock
to its own `Instant` clock on every timestamped event and converts
deadlines through that anchor. X11's 32-bit millisecond clock is
unwrapped at the anchor (half-range rule); synthetic clocks in tests
follow the same anchor path. A long press fires once when its
deadline passes with the contact still down, displacement within
slop, and the detector still registered; acceptance then rejects
tap/drag/scroll participants for that contact.

### ADR-017: Collective transform recognition (scale + rotation cooperate)

When a second contact goes down while a first is pending (no winner
yet) and both hit paths share a detector configured for scale
and/or rotation, a collective gesture forms for that detector:
individual tap/drag participants of both contacts are rejected and
a secondary contact can never produce a click. Scale
(`current_span / initial_span`) and rotation (accumulated radians,
wrapped increments) then fire **simultaneously** from contact
geometry — the exclusive-winner arena does not apply inside a
collective. Degenerate zero spans rebase the initial geometry
instead of dividing by zero. When a member contact leaves, the
collective ends (end callbacks fire once if started); the remaining
contact stays inert until its own up. At most one collective exists
at a time; a third contact is tracked independently and never merged.
No rendering is modified: callbacks receive typed values only.

### ADR-018: GestureDetector identity and callback ownership

`GestureDetector` is a layout-transparent wrapper: it returns its
child view stamped with marker keys, and the compositor registers
detector hit areas from those markers (existing hit-testing tree,
no parallel areas). Identity is `key:` when given, otherwise the
ambient component scope's `local_key("gesture-detector")`; duplicates
in one pass reject the build. Registration (kinds + callbacks)
commits atomically with the build outcome, tagged with the innermost
retained-boundary owner, so regional rebuilds replace only their own
detector bindings. Firing looks bindings up by detector key at event
time: a detector removed mid-gesture suppresses its remaining
callbacks, and a same-key replacement receives subsequent events —
gestures never transfer to unrelated components. Callback panics
propagate like click callbacks (M04.2 policy); handlers run outside
registry locks (taken out, invoked, restored).

### Velocity estimation (M05.2)

Each contact keeps a bounded sample history (20 samples, rolling
100 ms window, logical px). Velocity is a least-squares slope over
the window — not a last-two-samples difference — so irregular
intervals and jitter stay stable. Duplicate timestamps collapse
into one sample; non-finite positions are dropped; fewer than two
distinct times reads `(0, 0)`. The estimator feeds drag/pan event
data now and is the input contract M05.3 fling physics will consume;
no inertial simulation exists yet.

### Provisional delivery before arbitration (M05.2 audit)

Pointer-binding controls (slider/text field) receive `Down` — and
`Move` while the arena is still pending — exactly as before the
arena existed; slider tap-to-position on `Down` is established
behavior pinned by interaction tests. Arena acceptance of a
competing recognizer (scroll over slider, ADR-012) stops *further*
delivery; it cannot retroactively undo the `Down` invocation.
Applications must therefore treat binding `Down` as provisional,
not committed. Rejected drag/pan/tap recognizers emit no
update/end callbacks; a committed drag/pan cancelled mid-flight
fires `on_cancel` instead of its end callback.

### ADR-023: Arena-loss cancellation and deferred provisional commits (M05.4)

When a competing recognizer takes the interaction from a captured
pointer-binding control — scroll claim, total rejection, collective
formation, or wheel takeover — the runtime delivers the new
`PointerPhase::Cancel` to that binding (matched by captured button
and key; a replacement binding is never notified) before clearing
capture. Host cancellation (`Event::PointerCancel`, suspension,
termination) does **not** deliver `Cancel`: the last provisionally
committed value stands (pinned by the slider cancel test).

Framework controls defer committed mutations accordingly: `Slider`
records the pre-press value on `Down` without committing, commits on
`Move`/`Up`, clears the restore point on `Up`, and restores the
pre-press value on `Cancel`; `TextField` captures the pre-press
selection on `Down` and restores it on `Cancel` (focus, applied
separately at press, is retained). Provisional `Move` delivery
inside slop can therefore nudge a control by at most the slop extent
before a claim, and arena loss undoes exactly that nudge. A release
with no arena winner now delivers `Up` to a captured binding, so
tap-to-commit controls keep working without committing on `Down`;
this was previously masked because the slider committed at `Down`.

`PointerPhase::Cancel` is an additive public variant (documented
source break in the GST-14/ADR-013 migration policy; see
`api-migration.md`). Custom `bind_pointer` handlers that match
`PointerPhase` exhaustively must add a `Cancel` arm; handlers may
treat arena-loss `Cancel` as "restore pre-press provisional state".

### Transformed hit testing (M06.2, ADR-T5)

Hit areas registered under a render transform store the
layout-space clip plus the device→layout inverse; queries
inverse-map the point and test the layout rect exactly
(AABB broad-phase only). Gesture/detector/scroll/text areas
share the mechanism. Singular accumulations register nothing.
Public `GestureEvent` coordinates stay in untransformed
logical space; arena arbitration, capture and incarnation
rules are unchanged. See `transformation-contract.md`.
