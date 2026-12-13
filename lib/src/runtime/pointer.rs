//! Pointer, keyboard, IME and hover dispatch (ARQ-02
//! extraction from `runtime/mod.rs`): the `Runtime` impl
//! parts that turn host input into binding invocations,
//! focus requests and coalesced rebuilds.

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
                    && self.tooltip_anchors.contains(&id)
        )
    }

    pub(super) fn tooltip_wait(&self, now: Instant) -> Option<Duration> {
        if !self.tooltip_pending() {
            return None;
        }
        self.hover_since
            .map(|since| (since + crate::widgets::TOOLTIP_DELAY).saturating_duration_since(now))
    }

    /// Activates a button through the exact click path
    /// (Phase 07G keyboard/semantics entry): widget binding
    /// when present, else `Application::on_click`, plus the
    /// app focus-command follow-up — identical restrictions
    /// and rebuild semantics to a pointer click.
    fn activate_button(&mut self, id: ButtonId) -> io::Result<EventOutcome> {
        let position = self.bindings.iter().position(|binding| binding.id() == id);
        let changed = match position {
            Some(index) => self.bindings[index].invoke(&mut self.store),
            None => {
                self.application.on_click(id);
                true
            }
        };
        if position.is_none()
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

    /// Ejecuta un comando de foco desde `dispatch`: si cambió,
    /// reconstruye en el acto (mismo criterio que un click).
    /// Back/Escape resolution (Phase 07D): active editor
    /// under a visible keyboard first (closes the IME via
    /// focus clearing), then registered back bindings in
    /// reverse order, then `Application::on_back`, then the
    /// legacy focus clear. A consumed event rebuilds.
    /// Semantics tree collected by the last render
    /// (Phase 07G), in visual-tree traversal order.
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

    /// Dirige un evento de edición al destino enfocado que
    /// acepta texto, solo con foco lógico, foco de ventana y
    /// runtime activo. Sin destino o sin binding: rechazado
    /// sin efecto (outcome por defecto).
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

    /// Snapshot inmutable del editor activo para consultas IME
    /// (hilo del glue / JNI). (session, generation, text, sel_start_u16, sel_end_u16, composing_start_u16, composing_end_u16)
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

    /// Estado local de un componente, si existe con ese tipo.
    pub fn widget_state<S: 'static>(&self, key: &WidgetKey) -> Option<&S> {
        self.store.get_ref(key)
    }

    /// Número de estados locales retenidos actualmente.
    pub fn local_state_len(&self) -> usize {
        self.store.len()
    }

    /// Recupera (y limpia) el error del último rebuild tras
    /// click detectado vía `pointer_up` (API `bool`).
    pub fn take_build_error(&mut self) -> Option<StateError> {
        self.last_build_error.take()
    }

    /// Hay captura de puntero activa: el botón presionado tiene
    /// un binding de puntero (control deslizante). Los hosts la
    /// consultan para traducir movimientos a `PointerMove` en
    /// vez de a gestos de scroll/cancelación.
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

    /// Registra la pulsación; devuelve si cambió el botón
    /// presionado o si un control con captura cambió de valor.
    pub fn pointer_down(&mut self, x: usize, y: usize) -> bool {
        self.pointer_down_inner(x, y).0
    }

    pub(super) fn pointer_down_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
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
                // Sesión de captura ligada a (botón, clave): si un
                // rebuild posterior cambia la clave bajo este
                // botón, el gesto se cancelará, no se transferirá.
                self.capture_session = Some((id, self.pointer_bindings[position].key().clone()));
                if self.invoke_pointer(position, PointerPhase::Down, x, y) {
                    needs_rebuild = true;
                }
            } else {
                self.capture_session = None;
            }
            // Asociación puntero→foco: pulsar un botón asociado a
            // un destino enfoca ese destino (sin consumir su
            // binding de click, que sigue su camino en el Up).
            // Se procesa también tras un binding de puntero: un
            // campo de texto enfoca y posiciona el cursor a la vez.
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

    /// Movimiento con captura activa (control deslizante):
    /// devuelve si el valor cambió y hubo que reconstruir.
    pub fn pointer_move(&mut self, x: usize, y: usize) -> bool {
        self.pointer_move_inner(x, y).0
    }

    pub(super) fn pointer_move_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
        if !self.is_active() {
            return (false, false);
        }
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
            // La fila cambió de identidad bajo el mismo botón
            // (reordenado/eliminado durante la captura): se
            // cancela la captura sin invocar al nuevo binding.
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

    /// Completa la pulsación en `(x, y)`. Si el botón coincide
    /// con una asociación de estado local, muta ese estado (sin
    /// pasar por `Application::on_click`); en caso contrario
    /// aplica `Application::on_click`. Si hubo cambio efectivo,
    /// reconstruye la raíz sin renderizarla. Devuelve si había
    /// una pulsación activa, es decir, si el host debe repintar.
    /// Un error de construcción se conserva para
    /// `take_build_error` (esta API devuelve solo `bool`).
    pub fn pointer_up(&mut self, x: usize, y: usize) -> bool {
        self.pointer_up_inner(x, y).0
    }

    /// Como `pointer_up`, informando además si la raíz se reconstruyó.
    /// Con captura de puntero activa, la liberación se entrega
    /// al control (fase `Up`, incluso fuera de su rect) y nunca
    /// se convierte en click ni en `on_click`.
    pub(super) fn pointer_up_inner(&mut self, x: usize, y: usize) -> (bool, bool) {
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
            let position = self.bindings.iter().position(|binding| binding.id() == id);
            let widget_changed = match position {
                Some(index) => self.bindings[index].invoke(&mut self.store),
                None => {
                    self.application.on_click(id);
                    true
                }
            };
            if position.is_none()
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
                // La reconstrucción inmediata ya satisface una
                // Rebuild pendiente: queda solo el render (Paint)
                // para que flush no reconstruya dos veces.
                rebuilt = self.rebuild_after_click();
            }
        }
        (was_pressed, rebuilt)
    }
}
