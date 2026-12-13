//! Component scopes and callback identities. Only the applied bindings
//! own closures. The allocator retains keys and numbers, never user state.
use super::{BuildContext, ButtonBinding, ClickHandler, StateError, StateStore};
use crate::{ButtonId, Content, View, WidgetKey};
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 4096;
const BASE: u64 = 0xfffe_0000_0000_0000;
const END: u64 = 0xffff_0000_0000_0000;

fn reserved(id: ButtonId) -> bool {
    (BASE..END).contains(&id.0)
}

#[derive(Default)]
pub(crate) struct EventAllocator {
    active: HashMap<WidgetKey, ButtonId>,
    pub(super) issued: u64,
    legacy: Option<ButtonId>,
}

impl StateStore {
    /// Live-layout patches run outside component binding registration.
    /// They cannot install managed IDs or remove their owning regions.
    pub(crate) fn validate_live_patch(old: &View, new: &View) -> Result<(), StateError> {
        let mut mounted = HashSet::new();
        let mut enabled = HashSet::new();
        let mut legacy = None;
        collect(old, &mut mounted, &mut enabled, &mut legacy)?;
        legacy = None;
        collect(new, &mut mounted, &mut enabled, &mut legacy)?;
        if let Some(id) = legacy.or_else(|| mounted.into_iter().next()) {
            return Err(StateError::DuplicateBinding(id));
        }
        Ok(())
    }

    pub(crate) fn commit_events(&mut self, events: EventAllocator) {
        self.events = events;
    }

    pub(crate) fn managed_event(&self, id: ButtonId) -> bool {
        self.events.issued != 0 && reserved(id)
    }
}

impl BuildContext<'_> {
    /// Enters an explicitly named instance. Use domain keys for rows.
    /// Existing absolute widget keys are never rewritten implicitly.
    pub fn with_component<R>(
        &mut self,
        name: impl Into<String>,
        build: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let key = self.local_key(name);
        if !self.components.insert(key.clone()) {
            self.record(StateError::DuplicateKey(key.clone()));
        }
        let previous = self.component.replace(key);
        let result = build(self);
        self.component = previous;
        result
    }

    /// Derives an absolute key for state, focus or a nested component.
    pub fn local_key(&self, name: impl Into<String>) -> WidgetKey {
        match &self.component {
            Some(parent) => parent.child(name),
            None => WidgetKey::root(name),
        }
    }

    pub(crate) fn register_callback(
        &mut self,
        site: &str,
        callback: impl FnMut() + Send + 'static,
    ) -> ButtonId {
        let key = self.local_key(site);
        if let Some(&id) = self.callbacks.get(&key) {
            self.record(StateError::DuplicateBinding(id));
            return id;
        }
        let events = &self.store.events;
        if self.callbacks.len() == LIMIT || events.legacy.is_some() {
            self.record(
                events
                    .legacy
                    .map_or(StateError::EventCapacity, StateError::DuplicateBinding),
            );
            return ButtonId(BASE);
        }
        let id = if let Some(&id) = events.active.get(&key) {
            id
        } else {
            if self.issued == END - BASE {
                self.record(StateError::EventCapacity);
                return ButtonId(BASE);
            }
            let id = ButtonId(BASE + self.issued);
            self.issued += 1;
            id
        };
        self.callbacks.insert(key, id);
        self.bindings.push(ButtonBinding {
            id,
            handler: ClickHandler::Callback(Box::new(callback)),
        });
        id
    }

    pub(super) fn validate_callbacks(&mut self, root: &View) -> Result<EventAllocator, StateError> {
        let mut enabled = HashSet::new();
        let mut mounted = HashSet::new();
        let mut legacy = self.store.events.legacy;
        collect(root, &mut mounted, &mut enabled, &mut legacy)?;
        self.callbacks.retain(|_, id| mounted.remove(id));
        if let Some(id) = mounted.into_iter().next() {
            return Err(StateError::DuplicateBinding(id));
        }
        let explicit = self
            .bindings
            .iter()
            .filter(|b| matches!(b.handler, ClickHandler::State(..)))
            .map(ButtonBinding::id)
            .chain(self.pointer_bindings.iter().map(|b| b.id))
            .chain(self.focus_destinations.iter().filter_map(|d| d.button_id));
        if let Some(id) = explicit.into_iter().find(|&id| reserved(id)) {
            legacy = Some(id);
        }
        if let Some(id) = legacy
            && self.issued != 0
        {
            return Err(StateError::DuplicateBinding(id));
        }
        // A disabled or discarded builder cannot leave a callable binding.
        self.bindings
            .retain(|b| !matches!(b.handler, ClickHandler::Callback(_)) || enabled.remove(&b.id));
        if let Some(id) = enabled.into_iter().next() {
            return Err(StateError::DuplicateBinding(id));
        }
        Ok(EventAllocator {
            active: std::mem::take(&mut self.callbacks),
            issued: self.issued,
            legacy,
        })
    }
}

fn collect(
    view: &View,
    mounted: &mut HashSet<ButtonId>,
    enabled: &mut HashSet<ButtonId>,
    legacy: &mut Option<ButtonId>,
) -> Result<(), StateError> {
    if let Some(id) = view.callback_button {
        if !mounted.insert(id) || view.button.is_some_and(|button| button != id) {
            return Err(StateError::DuplicateBinding(id));
        }
        if view.button.is_some() {
            enabled.insert(id);
        }
    } else if let Some(id) = view.button
        && reserved(id)
    {
        *legacy = Some(id);
    }
    match &view.content {
        Content::Stack(_, children) => {
            for child in children {
                collect(child, mounted, enabled, legacy)?;
            }
        }
        Content::Scroll(_, child)
        | Content::Box { child, .. }
        | Content::Reveal(_, child)
        | Content::SafeArea { child, .. } => collect(child, mounted, enabled, legacy)?,
        _ => {}
    }
    Ok(())
}
