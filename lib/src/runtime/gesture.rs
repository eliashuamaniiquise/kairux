//! Gesture arena (M05.1, ADR-014): per-contact arbitration between
//! competing recognizers, owned by the runtime dispatcher. The arena
//! is not a second event system and does not hit-test: participants
//! are registered from the existing `Frame` hit path at contact
//! start, and outcomes route through the existing click/capture/
//! scroll paths in `pointer.rs`.

use super::event::{PointerDevice, PointerId};
use crate::ButtonId;

/// Maximum simultaneous tracked contacts (M05.1 resource bound);
/// excess contacts are ignored by the runtime.
pub(crate) const MAX_ACTIVE_CONTACTS: usize = 16;

/// Default movement threshold in logical pixels separating a tap
/// from a drag/scroll. Carries over the Android host's former
/// constant, expressed density-independently; configurable via
/// `Runtime::set_touch_slop`.
pub(crate) const DEFAULT_TOUCH_SLOP_LOGICAL_PX: f32 = 14.0;

/// Lifecycle state of one recognizer participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GestureState {
    Pending,
    Accepted,
    Rejected,
    Cancelled,
    Completed,
}

/// Recognizer family (diagnostics and arena routing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecognizerKind {
    Tap,
    AxisDrag,
    VerticalScroll,
}

/// Per-move verdict returned by a recognizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveVerdict {
    Pending,
    Claim,
    Reject,
}

/// Immutable per-event view handed to recognizers.
pub(crate) struct SequenceSnapshot {
    pub start: (usize, usize),
    pub current: (usize, usize),
    pub last: (usize, usize),
    pub slop_logical_px: f32,
}

impl SequenceSnapshot {
    /// Signed displacement from the contact start.
    pub(crate) fn displacement(&self) -> (i32, i32) {
        (
            self.current.0 as i32 - self.start.0 as i32,
            self.current.1 as i32 - self.start.1 as i32,
        )
    }

    /// Whether the contact has travelled beyond the slop threshold
    /// on either axis.
    pub(crate) fn beyond_slop(&self) -> bool {
        let (dx, dy) = self.displacement();
        let slop = self.slop_logical_px.max(0.0);
        (dx.unsigned_abs() as f32) > slop || (dy.unsigned_abs() as f32) > slop
    }
}

/// Internal recognizer contract (M05.2 extends the participant set;
/// tap/axis-drag/scroll are the M05.1 representatives).
pub(crate) trait GestureRecognizer: Send {
    fn kind(&self) -> RecognizerKind;
    fn state(&self) -> GestureState;
    fn on_move(&mut self, snapshot: &SequenceSnapshot) -> MoveVerdict;
    /// Tap-style resolution on release: a still-pending tap completes.
    fn on_up(&mut self) {}
    fn reject(&mut self);
    fn on_cancel(&mut self);
}

/// Tap on a plain button: pending through movement inside slop,
/// rejected by any beyond-slop travel, completed on release.
pub(crate) struct TapRecognizer {
    #[allow(dead_code)]
    pub button: ButtonId,
    state: GestureState,
}

impl TapRecognizer {
    pub(crate) fn new(button: ButtonId) -> Self {
        Self {
            button,
            state: GestureState::Pending,
        }
    }
}

impl GestureRecognizer for TapRecognizer {
    fn kind(&self) -> RecognizerKind {
        RecognizerKind::Tap
    }

    fn state(&self) -> GestureState {
        self.state
    }

    fn on_move(&mut self, snapshot: &SequenceSnapshot) -> MoveVerdict {
        if snapshot.beyond_slop() {
            self.state = GestureState::Rejected;
            MoveVerdict::Reject
        } else {
            MoveVerdict::Pending
        }
    }

    fn on_up(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Completed;
        }
    }

    fn reject(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Rejected;
        }
    }

    fn on_cancel(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Cancelled;
        }
    }
}

/// Horizontal axis-locked drag for pointer-binding controls
/// (slider/text capture). Vertical-dominant travel rejects it so
/// the scroll participant can win (GST-08 policy, ADR-012).
pub(crate) struct AxisDragRecognizer {
    #[allow(dead_code)]
    pub button: ButtonId,
    state: GestureState,
}

impl AxisDragRecognizer {
    pub(crate) fn new(button: ButtonId) -> Self {
        Self {
            button,
            state: GestureState::Pending,
        }
    }
}

impl GestureRecognizer for AxisDragRecognizer {
    fn kind(&self) -> RecognizerKind {
        RecognizerKind::AxisDrag
    }

    fn state(&self) -> GestureState {
        self.state
    }

    fn on_move(&mut self, snapshot: &SequenceSnapshot) -> MoveVerdict {
        let (dx, dy) = snapshot.displacement();
        let (adx, ady) = (dx.unsigned_abs() as f32, dy.unsigned_abs() as f32);
        let slop = snapshot.slop_logical_px.max(0.0);
        if ady > slop && ady >= adx {
            self.state = GestureState::Rejected;
            MoveVerdict::Reject
        } else if adx > slop && adx > ady {
            self.state = GestureState::Accepted;
            MoveVerdict::Claim
        } else {
            MoveVerdict::Pending
        }
    }

    fn reject(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Rejected;
        }
    }

    fn on_cancel(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Cancelled;
        }
    }
}

/// Vertical scroll participant: claims vertical-dominant travel
/// beyond slop (ties go vertical, preserving the pre-arena Android
/// behavior where any vertical drag scrolled).
pub(crate) struct VerticalScrollRecognizer {
    state: GestureState,
}

impl VerticalScrollRecognizer {
    pub(crate) fn new() -> Self {
        Self {
            state: GestureState::Pending,
        }
    }
}

impl GestureRecognizer for VerticalScrollRecognizer {
    fn kind(&self) -> RecognizerKind {
        RecognizerKind::VerticalScroll
    }

    fn state(&self) -> GestureState {
        self.state
    }

    fn on_move(&mut self, snapshot: &SequenceSnapshot) -> MoveVerdict {
        let (dx, dy) = snapshot.displacement();
        let (adx, ady) = (dx.unsigned_abs() as f32, dy.unsigned_abs() as f32);
        let slop = snapshot.slop_logical_px.max(0.0);
        if ady > slop && ady >= adx {
            self.state = GestureState::Accepted;
            MoveVerdict::Claim
        } else if adx > slop && adx > ady {
            self.state = GestureState::Rejected;
            MoveVerdict::Reject
        } else {
            MoveVerdict::Pending
        }
    }

    fn reject(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Rejected;
        }
    }

    fn on_cancel(&mut self) {
        if self.state == GestureState::Pending {
            self.state = GestureState::Cancelled;
        }
    }
}

/// Outcome of one arena move evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArenaMove {
    /// Nobody accepted yet; tap may still complete.
    Pending,
    /// Participant index won (first acceptance this move or earlier).
    Claimed(usize),
    /// Every participant rejected: unnamed drag/scroll won.
    RejectedAll,
}

/// Per-contact arbitration over registered participants, in
/// registration order (innermost control first). First claim wins;
/// all other pending participants are rejected immediately.
pub(crate) struct GestureArena {
    participants: Vec<Box<dyn GestureRecognizer>>,
    winner: Option<usize>,
}

impl GestureArena {
    pub(crate) fn new(participants: Vec<Box<dyn GestureRecognizer>>) -> Self {
        Self {
            participants,
            winner: None,
        }
    }

    pub(crate) fn winner_kind(&self) -> Option<RecognizerKind> {
        self.winner.map(|index| self.participants[index].kind())
    }

    pub(crate) fn kind_at(&self, index: usize) -> RecognizerKind {
        self.participants[index].kind()
    }

    pub(crate) fn has_kind(&self, kind: RecognizerKind) -> bool {
        self.participants.iter().any(|p| p.kind() == kind)
    }

    fn rejected_count(&self) -> usize {
        self.participants
            .iter()
            .filter(|p| p.state() == GestureState::Rejected)
            .count()
    }

    /// Evaluates one move. Returns the outcome and how many
    /// participants newly transitioned to `Rejected` (diagnostics).
    pub(crate) fn on_move(
        &mut self,
        snapshot: &SequenceSnapshot,
    ) -> (ArenaMove, usize) {
        let before = self.rejected_count();
        if let Some(index) = self.winner {
            return (ArenaMove::Claimed(index), 0);
        }
        for index in 0..self.participants.len() {
            if self.participants[index].on_move(snapshot) == MoveVerdict::Claim {
                self.winner = Some(index);
                for (other, participant) in self.participants.iter_mut().enumerate() {
                    if other != index {
                        participant.reject();
                    }
                }
                return (
                    ArenaMove::Claimed(index),
                    self.rejected_count() - before,
                );
            }
        }
        let outcome = if !self.participants.is_empty()
            && self
                .participants
                .iter()
                .all(|p| p.state() == GestureState::Rejected)
        {
            ArenaMove::RejectedAll
        } else {
            ArenaMove::Pending
        };
        (outcome, self.rejected_count() - before)
    }

    /// Resolves release: a still-pending tap completes and its index
    /// is returned. Other recognizers keep their state.
    pub(crate) fn on_up(&mut self) -> Option<usize> {
        for (index, participant) in self.participants.iter_mut().enumerate() {
            if participant.kind() == RecognizerKind::Tap
                && participant.state() == GestureState::Pending
            {
                participant.on_up();
                return Some(index);
            }
        }
        None
    }

    /// Wheel takeover: tap and axis-drag lose immediately.
    pub(crate) fn reject_tap_and_drag(&mut self) -> usize {
        let before = self.rejected_count();
        for participant in &mut self.participants {
            if participant.kind() != RecognizerKind::VerticalScroll {
                participant.reject();
            }
        }
        self.rejected_count() - before
    }

    pub(crate) fn on_cancel(&mut self) {
        for participant in &mut self.participants {
            participant.on_cancel();
        }
    }
}

/// One tracked pointer contact and its arena.
pub(crate) struct PointerSequence {
    /// Map key is authoritative; kept for sequence debugging/state.
    #[allow(dead_code)]
    pub(crate) pointer: PointerId,
    #[allow(dead_code)]
    pub(crate) device: PointerDevice,
    pub(crate) is_primary: bool,
    pub(crate) start: (usize, usize),
    #[allow(dead_code)]
    pub(crate) start_time_us: u64,
    pub(crate) last: (usize, usize),
    pub(crate) arena: GestureArena,
    /// Whether the winner acceptance was already counted.
    pub(crate) winner_counted: bool,
}
