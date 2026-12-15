//! Typed navigation stack (Phase 07D).
//!
//! [`Navigator`] owns a stack of typed screens (usually an
//! application enum) plus an optional pending result. It is
//! a plain value: applications store it in their `App`
//! struct or in widget state, mutate it from click/back
//! handlers, and read `current()` during builds. There is
//! no global navigation state and no string route names —
//! screens are Rust values.
//!
//! Section navigation is just more instances: an app can
//! keep one `Navigator` per tab/section, each preserving
//! its own history. Returning to a screen preserves it
//! because widget state is keyed (`WidgetKey`), scroll by
//! `ScrollId`, and bindings are re-registered each build;
//! navigation itself never resets those stores.
//!
//! Transitions (Phase 07F): every mutating operation
//! records a [`NavTransition`] (kind, from, to) readable
//! once via `take_transition`. Apps render it with
//! `AnimatedSwitcher`/`transition_pair`: the incoming
//! screen (`current()`) is the live one — its state,
//! bindings and events are active and it is painted (and
//! hit-tested) on top — while the outgoing screen is a
//! snapshot retained only until its transition completes.
//! Consecutive operations simply overwrite the record and
//! retarget the switcher from the current incoming view;
//! Back goes through the same `pop` path.
//!
//! M08.1 composition: [`Navigator::transition_token`]
//! derives the single `SwitchTransition` vocabulary and
//! a monotonic switch token from the last operation
//! (Push → `Slide`, Pop → `SlideBack`, Replace →
//! `Fade`), and [`Navigator::switcher`] wires both into
//! an `AnimatedSwitcher`. [`bind_navigator_back`]
//! registers the navigator's pop in the Runtime Back
//! chain (after IME and topmost-overlay bindings by
//! registration order, before `Application::on_back`).

use std::sync::Mutex;

use super::animation::{AnimatedSwitcher, AnimationSpec, SwitchTransition};
use super::reactive::Signal;
use super::state::BuildContext;
use super::{Widget, WidgetKey};

/// A typed stack of screens with an optional result slot.
///
/// `S` is the screen type (typically an enum), `R` the
/// result type a popped screen hands back (`()` when
/// results are not used).
/// What kind of navigation just happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKind {
    Push,
    Pop,
    Replace,
}

/// A recorded navigation change (Phase 07F): the screen
/// left (`from`), the screen now active (`to`) and how.
#[derive(Clone, Debug, PartialEq)]
pub struct NavTransition<S> {
    pub kind: NavKind,
    pub from: S,
    pub to: S,
}

pub struct Navigator<S, R = ()> {
    stack: Vec<S>,
    result: Mutex<Option<R>>,
    transition: Mutex<Option<NavTransition<S>>>,
    /// Monotonic operations counter backing
    /// `transition_token` (M08.1): every recorded
    /// operation bumps it, so switchers see a fresh
    /// key exactly once per operation.
    transition_seq: Mutex<u64>,
}

impl<S, R> Clone for Navigator<S, R>
where
    S: Clone,
    R: Clone + Send,
{
    fn clone(&self) -> Self {
        Self {
            stack: self.stack.clone(),
            result: Mutex::new(self.lock_result().clone()),
            transition: Mutex::new(self.lock_transition().clone()),
            transition_seq: Mutex::new(*self.lock_seq()),
        }
    }
}

impl<S: Clone + PartialEq, R: Send> Navigator<S, R> {
    /// Creates a navigator rooted at `root` (depth 1).
    pub fn new(root: S) -> Self {
        Self {
            stack: vec![root],
            result: Mutex::new(None),
            transition: Mutex::new(None),
            transition_seq: Mutex::new(0),
        }
    }

    fn record(&self, kind: NavKind, from: S, to: S) {
        *self.lock_transition() = Some(NavTransition { kind, from, to });
        let mut seq = self.lock_seq();
        *seq = seq.wrapping_add(1);
    }

    /// `(switch_key, transition)` for [`AnimatedSwitcher`]
    /// derived from the last recorded operation (M08.1):
    /// Push → `Slide`, Pop → `SlideBack`, Replace →
    /// `Fade`. The token is stable across builds until
    /// the next operation (peek semantics: it does not
    /// consume the record), and `0` with `None` before
    /// the first operation.
    pub fn transition_token(&self) -> (u64, SwitchTransition) {
        let kind = match self.lock_transition().as_ref() {
            None => SwitchTransition::None,
            Some(recorded) => match recorded.kind {
                NavKind::Push => SwitchTransition::Slide,
                NavKind::Pop => SwitchTransition::SlideBack,
                NavKind::Replace => SwitchTransition::Fade,
            },
        };
        (*self.lock_seq(), kind)
    }

    /// A configured [`AnimatedSwitcher`] for the current
    /// screen: token and transition derived by
    /// [`Navigator::transition_token`]; the caller builds
    /// it with `.build(ctx)`. The incoming screen is
    /// live/hit-tested; the outgoing one is a snapshot
    /// until the transition completes.
    pub fn switcher(
        &self,
        key: WidgetKey,
        spec: AnimationSpec,
        child: impl Widget,
    ) -> AnimatedSwitcher {
        let (token, kind) = self.transition_token();
        AnimatedSwitcher::new(key)
            .spec(spec)
            .transition(kind)
            .switch_key(token)
            .child(child)
    }

    /// Takes the last recorded transition, if any (read
    /// once; consecutive operations overwrite it).
    pub fn take_transition(&self) -> Option<NavTransition<S>> {
        self.lock_transition().take()
    }

    /// Peeks at the last recorded transition.
    pub fn peek_transition(&self) -> Option<NavTransition<S>> {
        self.lock_transition().clone()
    }

    /// The active (top) screen.
    pub fn current(&self) -> &S {
        self.stack
            .last()
            .expect("navigator stack is never empty (root cannot be popped)")
    }

    /// Full history, root first, active last.
    pub fn history(&self) -> &[S] {
        &self.stack
    }

    /// Stack depth including the root.
    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// True when `pop` would leave the root.
    pub fn can_pop(&self) -> bool {
        self.stack.len() > 1
    }

    /// Pushes a screen on top.
    pub fn push(&mut self, screen: S) {
        let from = self.current().clone();
        self.record(NavKind::Push, from, screen.clone());
        self.stack.push(screen);
    }

    /// Replaces the active screen without changing depth.
    pub fn replace(&mut self, screen: S) {
        if let Some(from) = self.stack.last().cloned() {
            self.record(NavKind::Replace, from, screen.clone());
            if let Some(top) = self.stack.last_mut() {
                *top = screen;
            }
        } else {
            self.stack.push(screen);
        }
    }

    /// Pops the active screen, returning it. At the root
    /// this is a no-op returning `None` (the root is never
    /// popped; hosts may exit when they see `None`).
    pub fn pop(&mut self) -> Option<S> {
        if self.can_pop() {
            let popped = self.stack.pop().expect("can_pop checked");
            self.record(NavKind::Pop, popped.clone(), self.current().clone());
            Some(popped)
        } else {
            None
        }
    }

    /// Alias for `pop` (system Back semantics).
    pub fn back(&mut self) -> Option<S> {
        self.pop()
    }

    /// Pops the active screen and stores `result` for the
    /// screen underneath to consume with `take_result`.
    /// At the root nothing is popped or stored.
    pub fn pop_with_result(&mut self, result: R) -> Option<S> {
        let popped = self.pop()?;
        *self.lock_result() = Some(result);
        Some(popped)
    }

    /// Pops until `target` is active. Returns `false`
    /// (without changing anything) when `target` is not in
    /// the history. Already-active targets are a no-op
    /// returning `true`.
    pub fn pop_to(&mut self, target: &S) -> bool {
        let Some(index) = self.stack.iter().position(|screen| screen == target) else {
            return false;
        };
        if index + 1 < self.stack.len() {
            let from = self.current().clone();
            self.record(NavKind::Pop, from, self.stack[index].clone());
        }
        self.stack.truncate(index + 1);
        true
    }

    /// Pops everything above the root; returns how many
    /// screens were popped.
    pub fn pop_to_root(&mut self) -> usize {
        let popped = self.stack.len().saturating_sub(1);
        if popped > 0 {
            let from = self.current().clone();
            self.record(NavKind::Pop, from, self.stack[0].clone());
        }
        self.stack.truncate(1);
        popped
    }

    /// Takes the pending result, if any. Callable from
    /// `build` (`&self`) through the interior lock; the
    /// value is delivered exactly once.
    pub fn take_result(&self) -> Option<R> {
        self.lock_result().take()
    }

    /// Drops any pending result without consuming it.
    pub fn clear_result(&self) {
        *self.lock_result() = None;
    }
}

impl<S, R: Send> Navigator<S, R> {
    fn lock_transition(&self) -> std::sync::MutexGuard<'_, Option<NavTransition<S>>> {
        self.transition
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_seq(&self) -> std::sync::MutexGuard<'_, u64> {
        self.transition_seq
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_result(&self) -> std::sync::MutexGuard<'_, Option<R>> {
        self.result
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl<S: Clone + PartialEq + Default, R: Send> Default for Navigator<S, R> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

impl<S: Clone, R: Clone + Send> Navigator<S, R> {
    /// Clones the pending result without consuming it.
    pub fn peek_result(&self) -> Option<R> {
        self.lock_result().clone()
    }
}

/// Registers this navigator's `pop` in the Runtime Back
/// chain for the state claimed under `key` (M08.1):
/// the handler runs in reverse registration order among
/// `bind_back` bindings, so register overlays after it
/// to let them take precedence (the canonical order is
/// IME → topmost overlay → deepest navigator →
/// `Application::on_back`). Consumed at most once per
/// Back press: returns `true` exactly when a screen was
/// popped.
pub fn bind_navigator_back<S, R, State>(
    ctx: &mut BuildContext,
    key: WidgetKey,
    mut extract: impl FnMut(&mut State) -> &mut Navigator<S, R> + Send + 'static,
) where
    S: Clone + PartialEq,
    R: Send,
    State: 'static,
{
    ctx.bind_back(key, move |state: &mut State| extract(state).pop().is_some());
}

/// Progress fraction at or above which releasing a
/// swipe-back gesture commits the pop (M08.4 policy).
pub const SWIPE_COMMIT_PROGRESS: f32 = 0.5;
/// Release speed (logical px/s along the gesture axis)
/// that commits even below [`SWIPE_COMMIT_PROGRESS`],
/// provided progress reached [`SWIPE_COMMIT_MIN_PROGRESS`].
pub const SWIPE_COMMIT_VELOCITY: f32 = 500.0;
/// Minimum progress for the velocity-based commit.
pub const SWIPE_COMMIT_MIN_PROGRESS: f32 = 0.15;

struct SwipeInner {
    progress: Signal<f32>,
    decision: Mutex<Option<bool>>,
    active: std::sync::atomic::AtomicBool,
    start_x: Mutex<f32>,
    start_progress: Mutex<f32>,
}

/// Shared state for an interactive swipe-back gesture
/// (M08.4): scrub callbacks write progress through the
/// signal (builds observe it, so updates invalidate
/// exactly the observing owner — root or its retained
/// region), while the release decision is consumed
/// exactly once by the build that commits or cancels
/// the pop. Navigation history is untouched until a
/// commit decision is consumed.
#[derive(Clone)]
pub struct SwipeBackHandle {
    inner: std::sync::Arc<SwipeInner>,
}

impl Default for SwipeBackHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl SwipeBackHandle {
    pub fn new() -> Self {
        Self {
            inner: std::sync::Arc::new(SwipeInner {
                progress: Signal::new(0.0),
                decision: Mutex::new(None),
                active: std::sync::atomic::AtomicBool::new(false),
                start_x: Mutex::new(0.0),
                start_progress: Mutex::new(0.0),
            }),
        }
    }

    /// The progress signal builds should observe.
    pub fn progress_signal(&self) -> &Signal<f32> {
        &self.inner.progress
    }

    /// Whether a scrub gesture is currently driving.
    pub fn is_active(&self) -> bool {
        self.inner
            .active
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Takes the release decision (`true` = commit the
    /// pop), clearing it so it is consumed exactly once.
    pub fn take_decision(&self) -> Option<bool> {
        self.inner
            .decision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    fn set_active(&self, active: bool) {
        self.inner
            .active
            .store(active, std::sync::atomic::Ordering::SeqCst);
    }

    fn set_decision(&self, commit: bool) {
        *self
            .inner
            .decision
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(commit);
    }
}

/// Builds the swipe-back detector around `child`:
/// horizontal drags scrub `controller` (paused while
/// driving; on release it plays forward to commit or
/// reverses back to cancel), normalized by the logical
/// viewport `width`. Attach it to the navigated surface
/// only when a pop is available. Inner controls keep
/// gesture priority: the detector only receives
/// contacts not already claimed inside its subtree (a
/// modal barrier above it blocks it entirely), and the
/// axis-locked drag recognizer leaves vertical scrolls
/// to their owners.
pub fn swipe_back_detector(
    key: WidgetKey,
    controller: super::animation::AnimationController,
    width: f32,
    handle: SwipeBackHandle,
    child: impl Widget,
) -> super::gesture_detector::GestureDetector {
    let width = width.max(1.0);
    let start_controller = controller.clone();
    let start_handle = handle.clone();
    let update_controller = controller.clone();
    let update_handle = handle.clone();
    let end_controller = controller.clone();
    let end_handle = handle.clone();
    let cancel_controller = controller.clone();
    let cancel_handle = handle.clone();
    super::gesture_detector::GestureDetector::new()
        .key(key)
        .on_drag_start(move |event| {
            *start_handle
                .inner
                .start_x
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = event.position.0;
            *start_handle
                .inner
                .start_progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                start_controller.progress();
            if start_controller.direction() < 0 {
                start_controller.reverse();
            }
            start_controller.pause();
            start_handle.set_active(true);
            *start_handle
                .inner
                .decision
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        })
        .on_drag_update(move |event| {
            let start_x = *update_handle
                .inner
                .start_x
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let start_progress = *update_handle
                .inner
                .start_progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let progress =
                (start_progress + (event.position.0 - start_x) / width).clamp(0.0, 1.0);
            update_controller.seek(progress);
            update_controller.pause();
            update_handle.inner.progress.set(progress);
        })
        .on_drag_end(move |event| {
            let progress = end_controller.progress();
            let signed_velocity = event.velocity.0;
            let commit = progress >= SWIPE_COMMIT_PROGRESS
                || (progress >= SWIPE_COMMIT_MIN_PROGRESS
                    && signed_velocity >= SWIPE_COMMIT_VELOCITY);
            end_handle.set_active(false);
            end_handle.set_decision(commit);
            if commit {
                end_controller.play();
            } else {
                end_controller.reverse();
            }
        })
        .on_cancel(move |_event| {
            cancel_handle.set_active(false);
            cancel_handle.set_decision(false);
            cancel_controller.reverse();
        })
        .child(child)
}
