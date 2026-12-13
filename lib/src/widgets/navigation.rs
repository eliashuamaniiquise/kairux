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

use std::sync::Mutex;

/// A typed stack of screens with an optional result slot.
///
/// `S` is the screen type (typically an enum), `R` the
/// result type a popped screen hands back (`()` when
/// results are not used).
pub struct Navigator<S, R = ()> {
    stack: Vec<S>,
    result: Mutex<Option<R>>,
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
        }
    }
}

impl<S: Clone + PartialEq, R: Send> Navigator<S, R> {
    /// Creates a navigator rooted at `root` (depth 1).
    pub fn new(root: S) -> Self {
        Self {
            stack: vec![root],
            result: Mutex::new(None),
        }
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
        self.stack.push(screen);
    }

    /// Replaces the active screen without changing depth.
    pub fn replace(&mut self, screen: S) {
        if let Some(top) = self.stack.last_mut() {
            *top = screen;
        } else {
            self.stack.push(screen);
        }
    }

    /// Pops the active screen, returning it. At the root
    /// this is a no-op returning `None` (the root is never
    /// popped; hosts may exit when they see `None`).
    pub fn pop(&mut self) -> Option<S> {
        if self.can_pop() {
            self.stack.pop()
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
        self.stack.truncate(index + 1);
        true
    }

    /// Pops everything above the root; returns how many
    /// screens were popped.
    pub fn pop_to_root(&mut self) -> usize {
        let popped = self.stack.len().saturating_sub(1);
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
