//! Pointer, keyboard, IME and hover dispatch (ARQ-02
//! extraction from `runtime/mod.rs`): the `Runtime` impl
//! parts that turn host input into binding invocations,
//! focus requests and coalesced rebuilds.

use super::gesture;
use super::*;

impl<A: Application> Runtime<A> {
    fn execute_focus_command(&mut self, command: FocusCommand) -> Result<bool, FocusError> {
        match command {
            FocusCommand::Request(key) => self.request_focus(&key),
            FocusCommand::Next => self.focus_next(),
            FocusCommand::Previous => self.focus_previous(),
            FocusCommand::Clear => self.clear_focus(),
        }
    }

    /// Fires a pointer Enter/Leave phase (Phase 07G) to the
    /// pointer binding registered for `id`, if any. Returns
    /// whether the handler changed state.
    fn invoke_hover_phase(&mut self, id: ButtonId, phase: PointerPhase) -> bool {
        let Some(position) = self.pointer_bindings.iter().position(|b| b.id() == id) else {
            return false;
        };
        let Some(rect) = self.frame.area_for_button(id) else {
            return false;
        };
        let sample = PointerSample {
            phase,
            x: self.hover_pos.0,
            y: self.hover_pos.1,
            rect,
            text_offset: None,
        };
        self.pointer_bindings[position].invoke(&mut self.store, &sample)
    }

    /// Moves the hover target (Phase 07G), firing Leave on
    /// the old and Enter on the new control. A rebuild runs
    /// only on an actual target change — steady movement
    /// inside one control never invalidates.
    pub(super) fn set_hover_target(&mut self, target: Option<ButtonId>) -> io::Result<EventOutcome> {
        if target == self.hovered_button {
            return Ok(EventOutcome::default());
        }
        let old = self.hovered_button.take();
        self.hovered_button = target;
        self.hover_since = target.map(|_| self.now_hint);
        self.hover_tooltip_announced = None;
        if let Some(old_id) = old {
            self.invoke_hover_phase(old_id, PointerPhase::Leave);
        }
        if let Some(new_id) = target {
            self.invoke_hover_phase(new_id, PointerPhase::Enter);
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Hover movement (Phase 07G): only hover-capable
    /// devices (mouse/pen) move the target; hit-testing is
    /// the shared `Frame` path (overlap order, clipping,
    /// scroll offsets and overlay stack all apply).
    pub(super) fn dispatch_hover(
        &mut self,
        x: usize,
        y: usize,
        device: PointerDevice,
    ) -> io::Result<EventOutcome> {
        if matches!(device, PointerDevice::Touch | PointerDevice::Unknown) {
            return Ok(EventOutcome::default());
        }
        // GST-10: motion while a contact is active is never hover.
        if !self.sequences.is_empty() {
            return Ok(EventOutcome::default());
        }
        self.hover_pos = (x, y);
        let target = self.frame.button_at(x, y);
        self.set_hover_target(target)
    }

    /// Queued tooltip reveal waiting on hover age (07G).
    pub(super) fn tooltip_pending(&self) -> bool {
        matches!(
            (self.hovered_button, self.hover_since),
            (Some(id), Some(_))
                if self.hover_tooltip_announced != Some(id)
                    && self.tooltip_anchors.iter().any(|(anchor, _)| *anchor == id)
        )
    }

    pub(super) fn tooltip_wait(&self, now: Instant) -> Option<Duration> {
        if !self.tooltip_pending() {
            return None;
        }
        self.hover_since
            .map(|since| (since + crate::widgets::TOOLTIP_DELAY).saturating_duration_since(now))
    }

    fn invoke_click(&mut self, id: ButtonId) -> (bool, bool) {
        if let Some(binding) = self.bindings.iter_mut().find(|b| b.id() == id) {
            return (binding.invoke(&mut self.store), false);
        }
        if self.store.managed_event(id) {
            return (false, false);
        }
        self.application.on_click(id);
        (true, true)
    }

    /// Activates a button through the exact click path
    /// (Phase 07G keyboard/semantics entry): widget binding
    /// when present, else `Application::on_click`, plus the
    /// app focus-command follow-up — identical restrictions
    /// and rebuild semantics to a pointer click.
    fn activate_button(&mut self, id: ButtonId) -> io::Result<EventOutcome> {
        let (changed, routed_to_app) = self.invoke_click(id);
        if routed_to_app
            && let Some(command) = self.application.take_focus_command()
        {
            match self.execute_focus_command(command) {
                Ok(true) => {
                    let rebuilt = self.rebuild_after_click();
                    if let Some(error) = self.last_build_error.take() {
                        return Err(state_io(error));
                    }
                    return Ok(EventOutcome::new(true, rebuilt));
                }
                Ok(false) => {}
                Err(error) => self.last_focus_error = Some(error),
            }
        }
        if !changed {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Typed key resolution (Phase 07G), in order:
    /// focused-control keys, scoped shortcuts (plain chars
    /// never preempt a focused text field), Tab/Escape
    /// structure, text editing for the focused editor, and
    /// finally Enter/Space activation of the focused
    /// destination's button.
    pub(super) fn dispatch_key(&mut self, chord: KeyChord) -> io::Result<EventOutcome> {
        use crate::editing::EditCommand;
        let focused_key = self.focus.focused().cloned();
        let text_focused = focused_key
            .as_ref()
            .is_some_and(|key| self.text_bindings.iter().any(|b| b.key() == key));

        if let Some(focused) = &focused_key {
            let position = self.key_bindings.iter().position(|binding| {
                binding.requires_focus
                    && &binding.key == focused
                    && chord_matches(binding.chord, chord)
            });
            if let Some(position) = position
                && self.key_bindings[position].invoke(&mut self.store)
            {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }

        if !(text_focused && chord.is_plain_char()) {
            let max_depth = self.focus.max_overlay_depth();
            let position = self.key_bindings.iter().position(|binding| {
                !binding.requires_focus
                    && binding.overlay_depth == max_depth
                    && chord_matches(binding.chord, chord)
            });
            if let Some(position) = position
                && self.key_bindings[position].invoke(&mut self.store)
            {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }

        match chord.code {
            KeyCode::Tab => {
                return self.dispatch_focus(if chord.modifiers.shift {
                    FocusCommand::Previous
                } else {
                    FocusCommand::Next
                });
            }
            KeyCode::Escape => return self.dispatch_back(),
            _ => {}
        }

        if text_focused {
            let shift = chord.modifiers.shift;
            let command = match chord.code {
                KeyCode::Backspace => Some(EditCommand::Backspace),
                KeyCode::Delete => Some(EditCommand::Delete),
                KeyCode::Enter => Some(EditCommand::InsertNewline),
                KeyCode::ArrowLeft => Some(if shift {
                    EditCommand::ExtendSelectionLeft
                } else {
                    EditCommand::MoveLeft
                }),
                KeyCode::ArrowRight => Some(if shift {
                    EditCommand::ExtendSelectionRight
                } else {
                    EditCommand::MoveRight
                }),
                KeyCode::ArrowUp => Some(if shift {
                    EditCommand::ExtendSelectionUp
                } else {
                    EditCommand::MoveUp
                }),
                KeyCode::ArrowDown => Some(if shift {
                    EditCommand::ExtendSelectionDown
                } else {
                    EditCommand::MoveDown
                }),
                KeyCode::Home => Some(if shift {
                    EditCommand::ExtendSelectionStart
                } else {
                    EditCommand::MoveStart
                }),
                KeyCode::End => Some(if shift {
                    EditCommand::ExtendSelectionEnd
                } else {
                    EditCommand::MoveEnd
                }),
                KeyCode::Char('a' | 'A')
                    if chord.modifiers.control
                        && !chord.modifiers.alt
                        && !chord.modifiers.meta
                        && !chord.modifiers.alt_gr =>
                {
                    Some(EditCommand::SelectAll)
                }
                _ => None,
            };
            if let Some(command) = command {
                return self.dispatch_edit(crate::editing::EditEvent::Command(command));
            }
            return match chord.code {
                // AltGr chords are composing-layout text,
                // not commands, even when the host state
                // also carries Ctrl/Alt bits (X11 Mod5).
                KeyCode::Char(ch)
                    if chord.modifiers.alt_gr || !chord.modifiers.has_command_modifier() =>
                {
                    self.dispatch_edit(crate::editing::EditEvent::Text(ch.to_string()))
                }
                KeyCode::Space if !chord.modifiers.has_command_modifier() => {
                    self.dispatch_edit(crate::editing::EditEvent::Text(" ".to_string()))
                }
                _ => Ok(EventOutcome::default()),
            };
        }

        if (matches!(chord.code, KeyCode::Enter | KeyCode::Space)
            || chord.code == KeyCode::Char(' '))
            && !chord.modifiers.has_command_modifier()
        {
            let button_id = focused_key.as_ref().and_then(|key| {
                self.focus
                    .destinations()
                    .iter()
                    .find(|d| &d.key == key && d.enabled)
                    .and_then(|d| d.button_id)
            });
            if let Some(id) = button_id {
                return self.activate_button(id);
            }
        }
        Ok(EventOutcome::default())
    }

    /// Semantics tree collected by the last render in visual traversal order.
    pub fn semantics_tree(&self) -> &[crate::widgets::SemanticsNode] {
        self.frame.semantics_nodes()
    }

    /// Performs an accessibility action (Phase 07G)
    /// through the same interaction paths as pointer and
    /// keyboard input: Activate/Toggle press the node's
    /// button at its bounds center (hit-testing, modal
    /// barriers, clipping and enabled state all apply as
    /// for a real click), Focus goes through the modal-
    /// aware focus manager, and value actions invoke the
    /// widget's registered setter. Disabled nodes, stale
    /// ids (removed since the last render) and actions a
    /// node does not declare are refused (`false`).
    /// `ScrollTo` is reported unsupported for now.
    pub fn perform_semantics_action(
        &mut self,
        id: crate::widgets::SemanticsId,
        action: crate::widgets::SemanticsAction,
    ) -> bool {
        if !self.is_active() {
            return false;
        }
        let Some(node) = self
            .frame
            .semantics_nodes()
            .iter()
            .find(|node| node.id == id)
            .cloned()
        else {
            return false;
        };
        if !node.enabled || !node.actions.contains(action.flag()) {
            return false;
        }
        use crate::widgets::SemanticsAction;
        match action {
            SemanticsAction::Activate | SemanticsAction::Toggle => {
                let Some(button_id) = node.button_id else {
                    return false;
                };
                if self.store.managed_event(button_id)
                    && !self.bindings.iter().any(|binding| binding.id() == button_id)
                {
                    return false;
                }
                let (x, y, w, h) = node.bounds;
                let cx = (x + w / 2.0).max(0.0) as usize;
                let cy = (y + h / 2.0).max(0.0) as usize;
                self.pointer_down_inner(cx, cy);
                if self.frame.pressed_button() != Some(button_id) {
                    self.pointer_cancel();
                    return false;
                }
                self.pointer_up_inner(cx, cy).0
            }
            SemanticsAction::Focus => {
                let key = match (&node.widget_key, node.button_id) {
                    (Some(key), _) => Some(key.clone()),
                    (None, Some(button_id)) => self
                        .focus
                        .destination_for_button(button_id)
                        .map(|d| d.key.clone()),
                    (None, None) => None,
                };
                let Some(key) = key else {
                    return false;
                };
                match self.execute_focus_command(FocusCommand::Request(key)) {
                    Ok(true) => {
                        self.rebuild_after_click();
                        true
                    }
                    _ => false,
                }
            }
            SemanticsAction::SetValue(value) => self
                .perform_value_action(&node, crate::widgets::SemanticsActionCall::SetValue(value)),
            SemanticsAction::Increment => {
                self.perform_value_action(&node, crate::widgets::SemanticsActionCall::Increment)
            }
            SemanticsAction::Decrement => {
                self.perform_value_action(&node, crate::widgets::SemanticsActionCall::Decrement)
            }
            SemanticsAction::ScrollTo => false,
        }
    }

    fn perform_value_action(
        &mut self,
        node: &crate::widgets::SemanticsNode,
        call: crate::widgets::SemanticsActionCall,
    ) -> bool {
        let Some(key) = &node.widget_key else {
            return false;
        };
        let max_depth = self.focus.max_overlay_depth();
        if max_depth > 0 {
            match self.focus.destinations().iter().find(|d| &d.key == key) {
                Some(destination) if destination.overlay_depth == max_depth => {}
                _ => return false,
            }
        }
        let Some(position) = self
            .value_bindings
            .iter()
            .position(|binding| &binding.key == key)
        else {
            return false;
        };
        if !self.value_bindings[position].invoke(&mut self.store, call) {
            return false;
        }
        self.rebuild_after_click();
        true
    }

    pub(super) fn dispatch_back(&mut self) -> io::Result<EventOutcome> {
        if self.keyboard_visible && self.has_active_text_editor() {
            return self.dispatch_focus(FocusCommand::Clear);
        }
        for binding in self.back_bindings.iter_mut().rev() {
            if binding.invoke(&mut self.store) {
                let rebuilt = self.rebuild_after_click();
                if let Some(error) = self.last_build_error.take() {
                    return Err(state_io(error));
                }
                return Ok(EventOutcome::new(true, rebuilt));
            }
        }
        if self.application.on_back() {
            let rebuilt = self.rebuild_after_click();
            if let Some(error) = self.last_build_error.take() {
                return Err(state_io(error));
            }
            return Ok(EventOutcome::new(true, rebuilt));
        }
        if self.focus.focused().is_some() {
            return self.dispatch_focus(FocusCommand::Clear);
        }
        Ok(EventOutcome::default())
    }

    pub(super) fn dispatch_focus(&mut self, command: FocusCommand) -> io::Result<EventOutcome> {
        let changed = self
            .execute_focus_command(command)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
        if !changed {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Routes edits to the focused text destination in an active runtime with
    /// window focus. Missing targets or bindings produce the default outcome.
    pub(super) fn dispatch_edit(&mut self, event: crate::editing::EditEvent) -> io::Result<EventOutcome> {
        if !self.focus.window_focused() {
            return Ok(EventOutcome::default());
        }
        let Some(key) = self.focus.focused().cloned() else {
            return Ok(EventOutcome::default());
        };
        let Some(position) = self
            .text_bindings
            .iter()
            .position(|binding| binding.key() == &key)
        else {
            return Ok(EventOutcome::default());
        };
        if !self.text_bindings[position].invoke(&mut self.store, &event) {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    fn ime_target_valid(&self, session: u64, target_generation: u64) -> bool {
        session == self.ime_session && target_generation == self.ime_target_generation
    }

    fn sync_ime_target(&mut self) {
        let focused = self.focus.focused().cloned();
        let has_binding = focused
            .as_ref()
            .and_then(|k| self.text_bindings.iter().find(|b| b.key() == k))
            .is_some();
        let next = if has_binding { focused } else { None };
        if next != self.ime_last_editor {
            self.ime_last_editor = next;
            self.ime_target_generation = self.ime_target_generation.wrapping_add(1);
        }
    }

    /// Immutable active editor snapshot for IME queries (glue thread or JNI):
    /// session, generation, text, selection and composing ranges in UTF-16.
    pub fn ime_snapshot(&mut self) -> (u64, u64, String, usize, usize, Option<(usize, usize)>) {
        self.sync_ime_target();
        let key = self.ime_last_editor.clone();
        let mut text = String::new();
        let mut ss = 0usize;
        let mut se = 0usize;
        let mut comp = None;
        if let Some(key) = key {
            let snap = self
                .text_bindings
                .iter_mut()
                .find(|b| b.key() == &key)
                .and_then(|binding| {
                    let state = self.store.get_any(&key)?;
                    binding.snapshot(state)
                });
            if let Some(snap) = snap {
                text = snap.text;
                ss = snap.selection_utf16.0;
                se = snap.selection_utf16.1;
                comp = snap.composing_utf16;
            } else if let Some(state) = self.store.get_ref::<crate::widgets::TextFieldState>(&key) {
                let c = state.controller();
                text = c.text().to_string();
                let (a, f) = c.selection_utf16();
                let (s0, e0) = if a <= f { (a, f) } else { (f, a) };
                ss = s0;
                se = e0;
                comp = c.composing_range().and_then(|r| {
                    let s = crate::editing::utf8_offset_to_utf16(c.text(), r.start).ok()?;
                    let e = crate::editing::utf8_offset_to_utf16(c.text(), r.end).ok()?;
                    Some((s, e))
                });
            }
        }
        (
            self.ime_session,
            self.ime_target_generation,
            text,
            ss,
            se,
            comp,
        )
    }

    pub fn ime_session(&self) -> u64 {
        self.ime_session
    }
    pub fn ime_target_generation(&self) -> u64 {
        self.ime_target_generation
    }

    pub fn has_active_text_editor(&self) -> bool {
        if !self.focus.window_focused() {
            return false;
        }
        let Some(key) = self.focus.focused() else {
            return false;
        };
        if !self.text_bindings.iter().any(|b| b.key() == key) {
            return false;
        }
        if let Some(state) = self.store.get_ref::<crate::widgets::TextFieldState>(key) {
            return state.is_enabled() && !state.is_readonly();
        }
        true
    }

    pub(super) fn dispatch_ime_event(
        &mut self,
        session: u64,
        target_generation: u64,
        event: crate::editing::EditEvent,
    ) -> io::Result<EventOutcome> {
        if !self.focus.window_focused() {
            return Ok(EventOutcome::default());
        }
        self.sync_ime_target();
        if !self.ime_target_valid(session, target_generation) {
            return Ok(EventOutcome::default());
        }
        let Some(key) = self.ime_last_editor.clone() else {
            return Ok(EventOutcome::default());
        };
        let Some(position) = self
            .text_bindings
            .iter()
            .position(|binding| binding.key() == &key)
        else {
            return Ok(EventOutcome::default());
        };
        if !self.text_bindings[position].invoke(&mut self.store, &event) {
            return Ok(EventOutcome::default());
        }
        let rebuilt = self.rebuild_after_click();
        if let Some(error) = self.last_build_error.take() {
            return Err(state_io(error));
        }
        Ok(EventOutcome::new(true, rebuilt))
    }

    /// Downgrades a pending `Rebuild` to `Paint` in place.
    /// This is the one deliberate exception to merge
    /// semantics: an immediate rebuild has just satisfied
    /// the pending rebuild, so only the render remains.
    /// (Merging `Paint` would keep `Rebuild` — merge takes
    /// the higher rank — which is how the 07E shared-slot
    /// refactor silently turned this into a no-op.)
    fn downgrade_rebuild_to_paint(&self, epoch: u64) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .downgrade_if_epoch(epoch);
    }

    /// Rebuild after an accepted click (app or widget): on
    /// a state error it keeps the previous root, records it
    /// in `last_build_error` and returns `false`.
    pub(super) fn rebuild_after_click(&mut self) -> bool {
        let epoch = self.pending_epoch();
        match self.rebuild_root() {
            Ok(()) => {
                self.downgrade_rebuild_to_paint(epoch);
                true
            }
            Err(error) => {
                self.last_build_error = Some(error);
                false
            }
        }
    }

    /// Local state if the key and type match.
    pub fn widget_state<S: 'static>(&self, key: &WidgetKey) -> Option<&S> {
        self.store.get_ref(key)
    }

    /// Number of retained local state entries.
    pub fn local_state_len(&self) -> usize {
        self.store.len()
    }

    /// Takes the last rebuild error from the boolean `pointer_up` API.
    pub fn take_build_error(&mut self) -> Option<StateError> {
        self.last_build_error.take()
    }

    /// Whether the pressed control captures the pointer. Hosts then send pointer
    /// motion rather than scrolling or cancelling.
    pub fn pointer_capture_active(&self) -> bool {
        match self.frame.pressed_button() {
            Some(id) => self
                .pointer_bindings
                .iter()
                .any(|binding| binding.id() == id),
            None => false,
        }
    }

    fn invoke_pointer_with_rect(
        &mut self,
        index: usize,
        phase: PointerPhase,
        x: usize,
        y: usize,
        rect: (usize, usize, usize, usize),
    ) -> bool {
        let text_offset = self
            .frame
            .text_hit_offset(self.pointer_bindings[index].id(), x, y);
        let sample = PointerSample {
            phase,
            x,
            y,
            rect,
            text_offset,
        };
        self.pointer_bindings[index].invoke(&mut self.store, &sample)
    }

    fn invoke_pointer(&mut self, index: usize, phase: PointerPhase, x: usize, y: usize) -> bool {
        match self.frame.pressed_area() {
            Some((_, rect)) => self.invoke_pointer_with_rect(index, phase, x, y, rect),
            None => false,
        }
    }

    /// Registers the press; returns whether the pressed
    /// button changed or a captured control changed value.
    /// Legacy entry point (primary pointer, mouse, no timestamp):
    /// delegates to the normalized envelope path (M05.1).
    pub fn pointer_down(&mut self, x: usize, y: usize) -> bool {
        self.pointer_down_envelope(
            x,
            y,
            PointerId::PRIMARY,
            PointerDevice::Mouse,
            0,
            KeyModifiers::default(),
        )
        .0
    }

    pub(super) fn pointer_down_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        self.pointer_down_envelope(
            x,
            y,
            PointerId::PRIMARY,
            PointerDevice::Mouse,
            0,
            KeyModifiers::default(),
        )
    }

    /// Normalized contact start (M05.1): registers the sequence and
    /// its arena participants from the initial hit path, then runs
    /// the primary-contact press path. Non-primary contacts are
    /// tracked only (single-press Frame limitation, ADR-010).
    pub(super) fn pointer_down_envelope(
        &mut self,
        x: usize,
        y: usize,
        pointer: PointerId,
        device: PointerDevice,
        time_us: u64,
        _modifiers: KeyModifiers,
    ) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        // A duplicate down for a live id restarts that contact
        // (legacy press-at-point callers rely on re-pressing):
        // drop the stale sequence without touching Frame state.
        self.sequences.remove(&pointer);
        if self.sequences.len() >= gesture::MAX_ACTIVE_CONTACTS {
            return (false, false);
        }
        let is_primary = !self.sequences.values().any(|sequence| sequence.is_primary);
        let pressed_button = self.frame.button_at(x, y);
        let has_binding = pressed_button.is_some_and(|id| {
            self.pointer_bindings
                .iter()
                .any(|binding| binding.id() == id)
        });
        let has_scroll = !self.frame.scroll_areas_at(x, y).is_empty();
        let mut participants: Vec<Box<dyn gesture::GestureRecognizer>> = Vec::new();
        if let Some(id) = pressed_button
            && has_binding
        {
            participants.push(Box::new(gesture::AxisDragRecognizer::new(id)));
        }
        if has_scroll {
            participants.push(Box::new(gesture::VerticalScrollRecognizer::new()));
        }
        if let Some(id) = pressed_button
            && !has_binding
        {
            participants.push(Box::new(gesture::TapRecognizer::new(id)));
        }
        self.sequences.insert(
            pointer,
            gesture::PointerSequence {
                pointer,
                device,
                is_primary,
                start: (x, y),
                start_time_us: time_us,
                last: (x, y),
                arena: gesture::GestureArena::new(participants),
                winner_counted: false,
            },
        );
        if !is_primary {
            return (false, false);
        }
        self.pointer_down_primary(x, y)
    }

    fn pointer_down_primary(&mut self, x: usize, y: usize) -> (bool, bool) {
        let changed = self.frame.pointer_down(x, y);
        // Hover snapshot follows the press silently
        // (Phase 07G): no Enter/Leave events fire for a
        // press, but ctx state and the cursor see the
        // pressed control as hovered.
        let pressed_target = self.frame.pressed_button();
        if pressed_target != self.hovered_button {
            self.hovered_button = pressed_target;
            self.hover_since = pressed_target.map(|_| self.now_hint);
            self.hover_tooltip_announced = None;
        }
        self.hover_pos = (x, y);
        let mut render_needed = changed;
        let mut rebuilt = false;
        if let Some(id) = self.frame.pressed_button() {
            // RT-10: coalesce into at most one rebuild per
            // PointerDown. The pointer binding and the
            // pointer→focus association both run first (the
            // association reads the registry of the last
            // applied build, which is where the pressed button
            // came from); a single rebuild afterwards observes
            // both changes.
            let mut needs_rebuild = false;
            if let Some(position) = self
                .pointer_bindings
                .iter()
                .position(|binding| binding.id() == id)
            {
                // Bind capture to the button and key. A key change cancels the
                // gesture instead of transferring it.
                self.capture_session = Some((id, self.pointer_bindings[position].key().clone()));
                if self.invoke_pointer(position, PointerPhase::Down, x, y) {
                    needs_rebuild = true;
                }
            } else {
                self.capture_session = None;
            }
            // Focus the associated destination without consuming its click on
            // release. Run after pointer bindings so a text field can focus and
            // position its cursor together.
            if let Some(destination) = self.focus.destination_for_button(id).cloned()
                && !self.focus.is_focused(&destination.key)
                && let Ok(true) = self.request_focus(&destination.key)
            {
                needs_rebuild = true;
            }
            if needs_rebuild {
                rebuilt = self.rebuild_after_click();
                render_needed = true;
            }
        }
        (render_needed, rebuilt)
    }

    /// Moves a captured control and reports whether the value changed and
    /// required a rebuild.
    pub fn pointer_move(&mut self, x: usize, y: usize) -> bool {
        self.pointer_move_envelope(
            x,
            y,
            PointerId::PRIMARY,
            PointerDevice::Mouse,
            0,
            KeyModifiers::default(),
        )
        .0
    }

    /// Normalized contact movement (M05.1): the sequence arena
    /// arbitrates before any control sees the move. Scroll
    /// acceptance releases capture and applies deltas at the
    /// contact anchor; drag acceptance keeps the captured path.
    pub(super) fn pointer_move_envelope(
        &mut self,
        x: usize,
        y: usize,
        pointer: PointerId,
        _device: PointerDevice,
        _time_us: u64,
        _modifiers: KeyModifiers,
    ) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        enum Action {
            ScrollFirst,
            ScrollDelta(i64),
            Drag,
            ProvisionalDrag,
            RejectAll,
            Ignore,
        }
        let action = {
            let Some(sequence) = self.sequences.get_mut(&pointer) else {
                return if pointer == PointerId::PRIMARY {
                    self.pointer_move_captured(x, y)
                } else {
                    (false, false)
                };
            };
            let snapshot = gesture::SequenceSnapshot {
                start: sequence.start,
                current: (x, y),
                last: sequence.last,
                slop_logical_px: self.touch_slop_logical_px,
            };
            let dy = y as i64 - snapshot.last.1 as i64;
            let (outcome, newly_rejected) = sequence.arena.on_move(&snapshot);
            sequence.last = (x, y);
            self.rejected_gestures += newly_rejected as u64;
            match outcome {
                gesture::ArenaMove::Claimed(index) => {
                    let first = !sequence.winner_counted;
                    sequence.winner_counted = true;
                    if first {
                        self.accepted_gestures += 1;
                    }
                    match sequence.arena.kind_at(index) {
                        gesture::RecognizerKind::VerticalScroll => {
                            if first {
                                Action::ScrollFirst
                            } else {
                                Action::ScrollDelta(dy)
                            }
                        }
                        gesture::RecognizerKind::AxisDrag => Action::Drag,
                        gesture::RecognizerKind::Tap => Action::Ignore,
                    }
                }
                gesture::ArenaMove::RejectedAll => Action::RejectAll,
                gesture::ArenaMove::Pending => {
                    if sequence.arena.has_kind(gesture::RecognizerKind::AxisDrag) {
                        Action::ProvisionalDrag
                    } else {
                        Action::Ignore
                    }
                }
            }
        };
        let is_primary = self
            .sequences
            .get(&pointer)
            .is_some_and(|sequence| sequence.is_primary);
        match action {
            Action::ScrollFirst => {
                if !is_primary {
                    return (false, false);
                }
                self.capture_session = None;
                (self.frame.pointer_cancel(), false)
            }
            Action::ScrollDelta(dy) => {
                if !is_primary || dy == 0 {
                    return (false, false);
                }
                let anchor = self.sequences[&pointer].start;
                // Finger-follow sign: dragging up (dy < 0) increases
                // the offset, exactly like the pre-arena Android
                // translator's negated delta.
                self.apply_scroll_at(anchor.0, anchor.1, dy.saturating_neg() as isize)
            }
            Action::Drag | Action::ProvisionalDrag => {
                if is_primary {
                    self.pointer_move_captured(x, y)
                } else {
                    (false, false)
                }
            }
            Action::RejectAll => {
                if is_primary {
                    self.capture_session = None;
                    (self.frame.pointer_cancel(), false)
                } else {
                    (false, false)
                }
            }
            Action::Ignore => (false, false),
        }
    }

    /// Captured-control movement path (pre-arena body): only a
    /// pointer-binding control under capture receives the move.
    fn pointer_move_captured(&mut self, x: usize, y: usize) -> (bool, bool) {
        let Some(id) = self.frame.pressed_button() else {
            return (false, false);
        };
        let Some(position) = self
            .pointer_bindings
            .iter()
            .position(|binding| binding.id() == id)
        else {
            self.capture_session = None;
            return (false, false);
        };
        if let Some((session_id, session_key)) = &self.capture_session
            && *session_id == id
            && self.pointer_bindings[position].key() != session_key
        {
            // The row changed identity during capture. Cancel without calling the
            // replacement binding.
            self.frame.pointer_cancel();
            self.capture_session = None;
            return (true, false);
        }
        if self.invoke_pointer(position, PointerPhase::Move, x, y) {
            let rebuilt = self.rebuild_after_click();
            (true, rebuilt)
        } else {
            (false, false)
        }
    }

    /// Completes the press at `(x, y)`. If the button matches
    /// a local-state binding, mutates that state (without going
    /// through `Application::on_click`); otherwise applies
    /// `Application::on_click`. On an effective change it
    /// rebuilds the root without rendering it. Returns whether
    /// a press was active (the host must repaint). A build
    /// error is kept for `take_build_error` (this API returns
    /// only `bool`).
    pub fn pointer_up(&mut self, x: usize, y: usize) -> bool {
        self.pointer_up_envelope(
            x,
            y,
            PointerId::PRIMARY,
            PointerDevice::Mouse,
            0,
            KeyModifiers::default(),
        )
        .0
    }

    pub(super) fn pointer_up_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        self.pointer_up_envelope(
            x,
            y,
            PointerId::PRIMARY,
            PointerDevice::Mouse,
            0,
            KeyModifiers::default(),
        )
    }

    /// Normalized contact completion (M05.1): the arena verdict
    /// decides between the tap click path, the captured-control
    /// `Up` path, and silent completion (scroll won). Rejected
    /// participants never dispatch.
    pub(super) fn pointer_up_envelope(
        &mut self,
        x: usize,
        y: usize,
        pointer: PointerId,
        _device: PointerDevice,
        _time_us: u64,
        _modifiers: KeyModifiers,
    ) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        let Some(sequence) = self.sequences.remove(&pointer) else {
            return if pointer == PointerId::PRIMARY {
                self.pointer_up_legacy(x, y)
            } else {
                (false, false)
            };
        };
        if !sequence.is_primary {
            return (false, false);
        }
        let mut sequence = sequence;
        if sequence.arena.on_up().is_some() {
            self.accepted_gestures += 1;
            return self.pointer_up_legacy(x, y);
        }
        match sequence.arena.winner_kind() {
            Some(gesture::RecognizerKind::AxisDrag) => self.pointer_up_captured(x, y),
            _ => {
                self.capture_session = None;
                let was_pressed = self.frame.pressed_button().is_some();
                self.frame.pointer_up(x, y);
                (was_pressed, false)
            }
        }
    }

    /// Captured-control release path: delivers `Up` to the binding
    /// when the capture session still matches, never a click.
    fn pointer_up_captured(&mut self, x: usize, y: usize) -> (bool, bool) {
        let was_pressed = self.frame.pressed_button().is_some();
        let pressed_before = self.frame.pressed_button();
        let rect_before = self.frame.pressed_area().map(|(_, rect)| rect);
        let _ = self.frame.pointer_up(x, y);
        let Some(pid) = pressed_before else {
            return (was_pressed, false);
        };
        let Some(position) = self
            .pointer_bindings
            .iter()
            .position(|binding| binding.id() == pid)
        else {
            self.capture_session = None;
            return (was_pressed, false);
        };
        let session_matches = match &self.capture_session {
            Some((session_id, session_key)) => {
                *session_id == pid && self.pointer_bindings[position].key() == session_key
            }
            None => true,
        };
        self.capture_session = None;
        if !session_matches {
            return (was_pressed, false);
        }
        let changed = match rect_before {
            Some(rect) => self.invoke_pointer_with_rect(position, PointerPhase::Up, x, y, rect),
            None => false,
        };
        let rebuilt = if changed {
            self.rebuild_after_click()
        } else {
            false
        };
        (was_pressed, rebuilt)
    }

    /// Pre-arena release body, retained for tap acceptance and
    /// sequence-less legacy releases: captured bindings receive
    /// `Up`, otherwise the same-button click path runs.
    fn pointer_up_legacy(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
        let was_pressed = self.frame.pressed_button().is_some();
        let pressed_before = self.frame.pressed_button();
        let rect_before = self.frame.pressed_area().map(|(_, rect)| rect);
        let clicked = self.frame.pointer_up(x, y);
        if let Some(pid) = pressed_before
            && let Some(position) = self
                .pointer_bindings
                .iter()
                .position(|binding| binding.id() == pid)
        {
            let session_matches = match &self.capture_session {
                Some((session_id, session_key)) => {
                    *session_id == pid && self.pointer_bindings[position].key() == session_key
                }
                None => true,
            };
            self.capture_session = None;
            if !session_matches {
                return (was_pressed, false);
            }
            let changed = match rect_before {
                Some(rect) => self.invoke_pointer_with_rect(position, PointerPhase::Up, x, y, rect),
                None => false,
            };
            let rebuilt = if changed {
                self.rebuild_after_click()
            } else {
                false
            };
            return (was_pressed, rebuilt);
        }
        let mut rebuilt = false;
        if let Some(id) = clicked {
            let (widget_changed, routed_to_app) = self.invoke_click(id);
            if routed_to_app
                && let Some(command) = self.application.take_focus_command()
            {
                match self.execute_focus_command(command) {
                    Ok(changed) if changed => {
                        rebuilt = self.rebuild_after_click();
                        return (was_pressed, rebuilt);
                    }
                    Ok(_) => {}
                    Err(error) => self.last_focus_error = Some(error),
                }
            }
            if widget_changed {
                // Immediate rebuilding satisfies the pending rebuild; only paint
                // remains for flush.
                rebuilt = self.rebuild_after_click();
            }
        }
        (was_pressed, rebuilt)
    }

    /// Cancels one contact's sequence (M05.1): pending participants
    /// become `Cancelled`, capture is released for the primary
    /// contact, and no click can result. Returns whether the
    /// primary pressed visual was cleared.
    pub(super) fn pointer_cancel_envelope(&mut self, pointer: PointerId) -> bool {
        let Some(mut sequence) = self.sequences.remove(&pointer) else {
            return if pointer == PointerId::PRIMARY {
                self.capture_session = None;
                self.frame.pointer_cancel()
            } else {
                false
            };
        };
        sequence.arena.on_cancel();
        self.cancelled_pointer_sequences += 1;
        if sequence.is_primary {
            self.capture_session = None;
            self.frame.pointer_cancel()
        } else {
            false
        }
    }

    /// Cancels every tracked contact (suspension/termination/host
    /// loss): participants resolve as cancelled, capture released.
    pub(super) fn cancel_all_sequences(&mut self) {
        let pointers: Vec<PointerId> = self.sequences.keys().copied().collect();
        for pointer in pointers {
            self.pointer_cancel_envelope(pointer);
        }
    }
}

impl<A: Application> Runtime<A> {
    /// Applies one vertical scroll delta at a logical point through
    /// the existing innermost-first consumption (GST-04 remainder
    /// chaining) plus the virtual-window repopulation check.
    /// Shared by wheel events and arena scroll acceptance (M05.1).
    /// Build errors stay in `last_build_error` for the caller.
    pub(super) fn apply_scroll_at(
        &mut self,
        x: usize,
        y: usize,
        delta: isize,
    ) -> (bool, bool) {
        let scrolled_id = self.frame.scroll_vertical_id(x, y, delta);
        if let Some(id) = scrolled_id {
            self.keyboard_scroll.cancel_motion(id);
        }
        let changed = scrolled_id.is_some();
        let mut rebuilt = false;
        if let Some(scroll_id) = scrolled_id
            && self.root.contains_virtual_scroll(scroll_id)
        {
            // Repopulate virtual rows only when scrolling outside the
            // built window. Inside the window the compositor translates
            // content during repaint.
            let new_offset = self
                .frame
                .scroll_offsets_snapshot()
                .get(&scroll_id)
                .copied()
                .unwrap_or(0);
            let window_unchanged = self.virtual_windows.get(&scroll_id).is_some_and(|window| {
                visible_range(
                    new_offset,
                    window.row_height,
                    window.viewport_height,
                    window.overscan,
                    window.item_count,
                ) == (window.first, window.end)
            });
            if !window_unchanged {
                rebuilt = self.rebuild_after_click();
            }
        }
        (changed, rebuilt)
    }

    /// Current tap/drag movement threshold in logical pixels (M05.1).
    pub fn touch_slop(&self) -> f32 {
        self.touch_slop_logical_px
    }

    /// Sets the tap-versus-drag movement threshold (logical px,
    /// finite and non-negative; invalid values are ignored).
    pub fn set_touch_slop(&mut self, logical_px: f32) {
        if logical_px.is_finite() && logical_px >= 0.0 {
            self.touch_slop_logical_px = logical_px;
        }
    }

    /// Active tracked pointer contacts (M05.1 diagnostics).
    pub fn active_pointer_contacts(&self) -> usize {
        self.sequences.len()
    }

    /// Cumulative accepted recognizer verdicts (M05.1 diagnostics).
    pub fn accepted_gestures(&self) -> u64 {
        self.accepted_gestures
    }

    /// Cumulative rejected recognizer verdicts (M05.1 diagnostics).
    pub fn rejected_gestures(&self) -> u64 {
        self.rejected_gestures
    }

    /// Cumulative cancelled pointer sequences (M05.1 diagnostics).
    pub fn cancelled_pointer_sequences(&self) -> u64 {
        self.cancelled_pointer_sequences
    }
}
