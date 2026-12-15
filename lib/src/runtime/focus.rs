//! Focus Manager: identity and navigation of focusable destinations.
//!
//! The manager belongs to the `Runtime` (not to the Engine or the host):
//! - **Logical** focus of a component (`WidgetKey`), independent
//!   of the operating system's window focus, the pressed
//!   state and pointer capture.
//! - Registry of destinations from the **last applied build**:
//!   `BuildContext::register_focus` collects them in declarative
//!   order and `finish` replaces them atomically (a failed
//!   build keeps the previous registry).
//! - After each applied build, focus is validated: if the
//!   focused destination no longer exists (removed, unmounted,
//!   outside the built window of a virtual list) or is
//!   disabled, focus is released and the `Runtime` rebuilds
//!   once more so the appearance is correct in the same
//!   frame — it is never transferred to another registration that reuses
//!   position or `ButtonId`.
//! - Suspension retains the logical destination (hosts do not
//!   dispatch input while suspended); termination
//!   releases it and rejects new requests.

use super::{Application, LifecycleState, Runtime};
use crate::ButtonId;
use crate::widgets::WidgetKey;

/// Focusable destination registered during a build.
#[derive(Debug, Clone)]
pub struct FocusDestination {
    pub key: WidgetKey,
    pub enabled: bool,
    /// Associated button: pressing it requests focus (in addition to its
    /// own binding, if it has one).
    pub button_id: Option<ButtonId>,
    /// Overlay focus scope depth at registration (Phase 07D;
    /// 0 = base content). Cycling is trapped at the deepest
    /// scope present.
    pub overlay_depth: usize,
}

/// Command the application can execute to request focus after a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusCommand {
    Request(WidgetKey),
    Next,
    Previous,
    Clear,
}

/// Last applied focus transition (diagnostic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTransition {
    pub from: Option<WidgetKey>,
    pub to: Option<WidgetKey>,
}

/// Error from a focus request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusError {
    /// The key is not registered in the last build.
    NotFound(WidgetKey),
    /// The destination exists but is disabled.
    Disabled(WidgetKey),
    /// The runtime has terminated.
    Terminated,
}

impl std::fmt::Display for FocusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(key) => {
                write!(
                    f,
                    "nonexistent focus destination: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::Disabled(key) => {
                write!(
                    f,
                    "disabled focus destination: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::Terminated => write!(f, "runtime terminated: no focus"),
        }
    }
}

impl std::error::Error for FocusError {}

/// Runtime focus manager.
#[derive(Clone, Debug, Default)]
pub struct FocusManager {
    focused: Option<WidgetKey>,
    destinations: Vec<FocusDestination>,
    last_transition: Option<FocusTransition>,
    /// Base destination to restore when an overlay scope
    /// closes (Phase 07D).
    return_focus: Option<WidgetKey>,
    window_focused: bool,
    /// Window node: focused by default (the host adjusts it).
    initialized: bool,
}

impl FocusManager {
    pub(super) fn new() -> Self {
        Self {
            focused: None,
            destinations: Vec::new(),
            last_transition: None,
            return_focus: None,
            window_focused: true,
            initialized: true,
        }
    }

    pub fn focused(&self) -> Option<&WidgetKey> {
        self.focused.as_ref()
    }

    pub fn is_focused(&self, key: &WidgetKey) -> bool {
        self.focused.as_ref() == Some(key)
    }

    pub fn destinations(&self) -> &[FocusDestination] {
        &self.destinations
    }

    pub fn destination_count(&self) -> usize {
        self.destinations.len()
    }

    pub fn last_transition(&self) -> Option<&FocusTransition> {
        self.last_transition.as_ref()
    }

    /// Operating-system window focus (reported by the
    /// host). It does not alter logical focus.
    pub fn window_focused(&self) -> bool {
        if self.initialized {
            self.window_focused
        } else {
            true
        }
    }

    pub(super) fn set_window_focused(&mut self, focused: bool) {
        self.window_focused = focused;
        self.initialized = true;
    }

    fn set_focused(&mut self, to: Option<WidgetKey>) -> bool {
        if self.focused == to {
            return false;
        }
        let from = self.focused.take();
        self.last_transition = Some(FocusTransition {
            from,
            to: to.clone(),
        });
        self.focused = to;
        true
    }

    /// Replaces the registry with that of the last applied
    /// build and validates current focus against it. Returns
    /// `true` if focus was released by validation.
    /// Deepest overlay scope present in the registry
    /// (Phase 07G keyboard/semantics scoping).
    pub(crate) fn max_overlay_depth(&self) -> usize {
        Self::max_depth_of(&self.destinations)
    }

    fn max_depth_of(destinations: &[FocusDestination]) -> usize {
        destinations
            .iter()
            .map(|d| d.overlay_depth)
            .max()
            .unwrap_or(0)
    }

    /// Enabled destinations focus cycling may visit: when an
    /// overlay scope is present, only the deepest scope
    /// (the modal trap, Phase 07D).
    fn cycle_keys(&self) -> Vec<&WidgetKey> {
        let deepest = Self::max_depth_of(&self.destinations);
        self.destinations
            .iter()
            .filter(|d| d.enabled && d.overlay_depth == deepest)
            .map(|d| &d.key)
            .collect()
    }

    pub(super) fn apply_registry(&mut self, destinations: Vec<FocusDestination>) -> bool {
        let previous_max = Self::max_depth_of(&self.destinations);
        let new_max = Self::max_depth_of(&destinations);
        // Entering an overlay scope: remember the base
        // destination to restore when it closes.
        if previous_max == 0
            && new_max > 0
            && let Some(focused) = &self.focused
            && self
                .destinations
                .iter()
                .any(|d| &d.key == focused && d.overlay_depth == 0)
        {
            self.return_focus = Some(focused.clone());
        }
        self.destinations = destinations;
        // Leaving every overlay scope: restore the saved
        // base destination when it is registered again.
        // RT-20: the saved destination is consumed only when
        // the restore actually happens — if it is temporarily
        // absent or disabled, it stays saved for a later build
        // instead of being silently dropped.
        if new_max == 0
            && let Some(saved) = self.return_focus.clone()
            && self
                .destinations
                .iter()
                .any(|d| d.key == saved && d.enabled)
        {
            self.return_focus = None;
            return self.set_focused(Some(saved));
        }
        match &self.focused {
            None => false,
            Some(key) => {
                let valid = self.destinations.iter().any(|d| &d.key == key && d.enabled);
                if valid {
                    false
                } else {
                    self.set_focused(None);
                    true
                }
            }
        }
    }

    pub(super) fn request(&mut self, key: &WidgetKey) -> Result<bool, FocusError> {
        match self.destinations.iter().find(|d| &d.key == key) {
            None => Err(FocusError::NotFound(key.clone())),
            Some(destination) if !destination.enabled => Err(FocusError::Disabled(key.clone())),
            Some(destination)
                if destination.overlay_depth < Self::max_depth_of(&self.destinations) =>
            {
                // Outside the active modal trap: refuse
                // without changing focus (Phase 07D).
                Ok(false)
            }
            Some(_) => Ok(self.set_focused(Some(key.clone()))),
        }
    }

    pub(super) fn clear(&mut self) -> bool {
        self.set_focused(None)
    }

    /// Next enabled destination in registration order, without
    /// wrapping: at the last one (or with no destinations) it returns `false`.
    pub(super) fn focus_next(&mut self) -> bool {
        let enabled: Vec<&WidgetKey> = self.cycle_keys();
        if enabled.is_empty() {
            return false;
        }
        let target = match &self.focused {
            None => enabled[0].clone(),
            Some(current) => {
                let Some(index) = enabled.iter().position(|k| *k == current) else {
                    return self.set_focused(Some(enabled[0].clone()));
                };
                if index + 1 >= enabled.len() {
                    return false;
                }
                enabled[index + 1].clone()
            }
        };
        self.set_focused(Some(target))
    }

    /// Previous enabled destination, without wrapping.
    pub(super) fn focus_previous(&mut self) -> bool {
        let enabled: Vec<&WidgetKey> = self.cycle_keys();
        if enabled.is_empty() {
            return false;
        }
        let target = match &self.focused {
            None => enabled[enabled.len() - 1].clone(),
            Some(current) => {
                let Some(index) = enabled.iter().position(|k| *k == current) else {
                    return self.set_focused(Some(enabled[enabled.len() - 1].clone()));
                };
                if index == 0 {
                    return false;
                }
                enabled[index - 1].clone()
            }
        };
        self.set_focused(Some(target))
    }

    /// Destination associated with a button (for pointer requests).
    /// RT-20: a duplicated `button_id` across destinations is
    /// an app ambiguity; resolution prefers the deepest
    /// overlay scope (modal trap consistency), then the first
    /// registration at that depth.
    pub(super) fn destination_for_button(&self, id: ButtonId) -> Option<&FocusDestination> {
        self.destinations
            .iter()
            .filter(|destination| destination.button_id == Some(id) && destination.enabled)
            .fold(None, |best, candidate| match best {
                None => Some(candidate),
                Some(current) if candidate.overlay_depth > current.overlay_depth => Some(candidate),
                Some(current) => Some(current),
            })
    }

    pub(super) fn clear_focus(&mut self) {
        let _ = self.set_focused(None);
    }
}

/// Runtime focus facade (ARQ-02 extraction): logical
/// focus requests delegating to the `FocusManager`.
impl<A: Application> Runtime<A> {
    // --- Focus Manager (see runtime::focus) ---

    /// Currently focused destination, if any.
    pub fn focused_widget(&self) -> Option<&WidgetKey> {
        self.focus.focused()
    }

    pub fn is_focused(&self, key: &WidgetKey) -> bool {
        self.focus.is_focused(key)
    }

    /// Destinations registered in the last applied build.
    pub fn focus_destination_count(&self) -> usize {
        self.focus.destination_count()
    }

    pub fn last_focus_transition(&self) -> Option<&FocusTransition> {
        self.focus.last_transition()
    }

    /// Window focus reported by the host (does not alter logical focus).
    pub fn window_focused(&self) -> bool {
        self.focus.window_focused()
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        self.focus.set_window_focused(focused);
    }

    /// Retrieves (and clears) the error from the last focus command
    /// executed after a click via `pointer_up`.
    pub fn take_focus_error(&mut self) -> Option<FocusError> {
        self.last_focus_error.take()
    }

    /// Requests focus for a registered destination. Suspended:
    /// a no-op returning `false` (the identity is retained and
    /// can be requested again on resume). With no effective change it
    /// does not invalidate.
    pub fn request_focus(&mut self, key: &WidgetKey) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.request(key)?;
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    pub fn clear_focus(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.clear();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    /// Next enabled destination (without wrapping).
    pub fn focus_next(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.focus_next();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }

    /// Previous enabled destination (without wrapping).
    pub fn focus_previous(&mut self) -> Result<bool, FocusError> {
        if self.lifecycle == LifecycleState::Terminated {
            return Err(FocusError::Terminated);
        }
        if self.lifecycle == LifecycleState::Suspended {
            return Ok(false);
        }
        let changed = self.focus.focus_previous();
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn destination(name: &str, depth: usize, button: Option<ButtonId>) -> FocusDestination {
        FocusDestination {
            key: WidgetKey::new("focus-test", name),
            enabled: true,
            button_id: button,
            overlay_depth: depth,
        }
    }

    #[test]
    fn return_focus_survives_builds_where_saved_destination_is_absent() {
        let base = destination("base", 0, None);
        let overlay = destination("overlay", 1, None);
        let mut manager = FocusManager::new();
        manager.apply_registry(vec![base.clone()]);
        assert!(manager.request(&base.key).unwrap());
        // Entering the overlay saves the base destination.
        manager.apply_registry(vec![base.clone(), overlay.clone()]);
        // Overlay builds without the base destination: the
        // saved return target must not be consumed here.
        manager.apply_registry(vec![overlay]);
        manager.apply_registry(vec![]);
        // When the base destination reappears, focus returns.
        manager.apply_registry(vec![base.clone()]);
        assert_eq!(manager.focused(), Some(&base.key));
    }

    #[test]
    fn duplicate_button_prefers_deepest_then_first() {
        let button = ButtonId(9);
        let mut manager = FocusManager::new();
        manager.apply_registry(vec![
            destination("base", 0, Some(button)),
            destination("sheet-a", 1, Some(button)),
            destination("sheet-b", 1, Some(button)),
        ]);
        let found = manager
            .destination_for_button(button)
            .expect("destination for button");
        assert_eq!(found.key, WidgetKey::new("focus-test", "sheet-a"));

        manager.apply_registry(vec![
            destination("first", 0, Some(button)),
            destination("second", 0, Some(button)),
        ]);
        let found = manager
            .destination_for_button(button)
            .expect("destination for button");
        assert_eq!(found.key, WidgetKey::new("focus-test", "first"));
    }
}
