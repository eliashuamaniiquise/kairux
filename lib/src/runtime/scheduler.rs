//! Planificación temporal de frames.
//!
//! El scheduler solo lleva tiempo monotónico (`Instant`): no
//! lee el reloj del sistema en su lógica salvo en los puntos
//! de entrada públicos de `Runtime` que registran que un frame
//! acaba de ejecutarse. Las pruebas inyectan instantes
//! controlados, sin sleeps ni dependencia de la máquina.
//!
//! No es sincronización VSync: es un intervalo objetivo de
//! temporizador. El refresco físico real de cada pantalla lo
//! sigue decidiendo el búfer presentado por el host.

use std::time::{Duration, Instant};

use super::*;

/// Resultado de `Application::tick`: separa «la interfaz cambió»
/// de «la animación sigue activa», porque no son lo mismo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickOutcome {
    /// El estado visual de la aplicación cambió este tick.
    pub changed: bool,
    /// Sigue habiendo trabajo temporal (una animación) y el
    /// host debe programar otro tick.
    pub needs_next_frame: bool,
}

impl TickOutcome {
    pub const fn new(changed: bool, needs_next_frame: bool) -> Self {
        Self {
            changed,
            needs_next_frame,
        }
    }
}

/// Resultado de `Runtime::tick` para esta llamada: separa
/// reconstrucción de renderizado (como `EventOutcome`), más
/// si sigue haciendo falta tiempo de frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameOutcome {
    /// Se ejecutó un render (un `flush` con trabajo).
    pub rendered: bool,
    /// El `flush` reconstruyó la raíz. Solo es `true` junto a
    /// `rendered`: fuera de eso no hay reconstrucción oculta.
    pub rebuilt: bool,
    /// Sigue habiendo trabajo temporal pendiente.
    pub needs_next_frame: bool,
}

impl FrameOutcome {
    pub const fn new(rendered: bool, rebuilt: bool, needs_next_frame: bool) -> Self {
        Self {
            rendered,
            rebuilt,
            needs_next_frame,
        }
    }
}

/// Ritmo objetivo de frames y referencias temporales.
///
/// No duplica la invalidación: Runtime sigue siendo la única
/// fuente de verdad sobre trabajo pendiente; el scheduler
/// solo sabe cuándo toca ejecutar el siguiente frame y si la
/// aplicación declaró actividad temporal.
#[derive(Debug, Clone)]
pub struct FrameScheduler {
    interval: Duration,
    /// Siguiente vencimiento en la rejilla absoluta anclada al
    /// primer frame. Registrar un frame avanza desde el
    /// vencimiento programado (no desde el instante real del
    /// render), así el tiempo residual entre ticks y el
    /// intervalo no se pierde ni se acumula deriva.
    next_frame_at: Option<Instant>,
    last_tick_at: Option<Instant>,
    animation_active: bool,
    reference_stale: bool,
}

impl Default for FrameScheduler {
    fn default() -> Self {
        Self::new(Duration::from_secs(1) / 60)
    }
}

impl FrameScheduler {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            next_frame_at: None,
            last_tick_at: None,
            animation_active: false,
            reference_stale: false,
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn set_interval(&mut self, interval: Duration) {
        self.interval = interval;
    }

    pub fn animation_active(&self) -> bool {
        self.animation_active
    }

    pub fn set_animation_active(&mut self, active: bool) {
        self.animation_active = active;
    }

    /// Marca la referencia temporal como obsoleta: el próximo
    /// `begin_tick` devolverá duración cero en vez de incluir
    /// el tiempo suspendido (sin saltos al reanudar).
    pub fn suspend(&mut self) {
        self.reference_stale = true;
    }

    /// Reinicia la referencia temporal a `now` (ticks en suspensión).
    pub fn reset_reference(&mut self, now: Instant) {
        self.last_tick_at = Some(now);
        self.reference_stale = false;
    }

    /// Registra que un frame se ejecutó en `now`. También
    /// reinicia la referencia de tick: una animación que
    /// acaba de empezar (p. ej. en el click que acaba de
    /// renderizar) no debe recibir de golpe todo el tiempo
    /// que el host pasó bloqueado sin frames.
    ///
    /// El siguiente vencimiento avanza desde el programado en
    /// pasos de intervalo hasta quedar en el futuro: los
    /// huecos vencidos se omiten (nunca hay ráfaga de frames
    /// de recuperación) y el residual se conserva, así que
    /// ticks cada 16 ms a 60 Hz (16.67 ms) rinden un frame por
    /// tick descartando solo el primer tick incompleto, en
    /// vez de perder la mitad de la cadencia.
    pub fn note_frame(&mut self, now: Instant) {
        self.last_tick_at = Some(now);
        self.next_frame_at = Some(match self.next_frame_at {
            None => now.checked_add(self.interval).unwrap_or(now),
            Some(mut due) => {
                while due <= now {
                    match due.checked_add(self.interval) {
                        Some(next) => due = next,
                        None => break,
                    }
                }
                due
            }
        });
    }

    /// Duración desde el tick anterior y nueva referencia.
    /// La primera llamada (o la primera tras una suspensión sin
    /// ticks intermedios) devuelve cero.
    pub fn begin_tick(&mut self, now: Instant) -> Duration {
        if self.reference_stale {
            self.reference_stale = false;
            self.last_tick_at = Some(now);
            return Duration::ZERO;
        }
        let elapsed = match self.last_tick_at {
            Some(last) => now.saturating_duration_since(last),
            None => Duration::ZERO,
        };
        self.last_tick_at = Some(now);
        elapsed
    }

    /// ¿Toca ejecutar un frame en `now` según el intervalo?
    /// Sin frame previo siempre toca.
    pub fn is_due(&self, now: Instant) -> bool {
        match self.next_frame_at {
            None => true,
            Some(due) => now >= due,
        }
    }

    /// Tiempo restante hasta el próximo frame debido.
    pub fn time_until_due(&self, now: Instant) -> Duration {
        match self.next_frame_at {
            None => Duration::ZERO,
            Some(due) => due.saturating_duration_since(now),
        }
    }
}

/// Runtime scheduling entry points (ARQ-02 extraction):
/// flush, frame pacing, tick and app update.
impl<A: Application> Runtime<A> {
    /// Applies the pending invalidation, at most once:
    /// `None` does nothing, `Paint` renders, `Rebuild`
    /// rebuilds and renders. If rendering fails, the
    /// invalidation is kept for a later `flush` (in the
    /// `Rebuild` case the already-rebuilt root is rebuilt
    /// again on retry).
    pub fn flush(&mut self) -> io::Result<()> {
        if self.lifecycle == LifecycleState::Suspended {
            // Suspended: never renders and never drops pending work.
            return Ok(());
        }
        self.ensure_active("apply invalidations")?;
        let _ = self.flush_inner(None)?;
        Ok(())
    }

    /// Like `flush`, recording the frame at `at` when it renders.
    /// Returns `(rendered, rebuilt)` sampled inside the flush
    /// after the async drain (RT-18): a completion drained here
    /// that merges `Rebuild` counts as rebuilt even when the
    /// pending rank was only `Paint` before the drain.
    fn flush_inner(&mut self, at: Option<Instant>) -> io::Result<(bool, bool)> {
        // GST-06: builds snapshot hover age against the runtime
        // clock, so a flush after idle must observe the current
        // instant instead of the last dispatch/tick hint.
        self.advance_runtime_clock(at.unwrap_or_else(Instant::now));
        self.drain_async();
        // Snapshot after draining: merges from completions
        // are part of this flush's work; merges during the
        // rebuild/render below bump the epoch and survive
        // (RT-01) instead of being erased by the clear.
        let epoch = self.pending_epoch();
        match self.pending_now() {
            Invalidation::None => Ok((false, false)),
            Invalidation::Paint => {
                self.render_at(at)?;
                self.clear_pending(epoch);
                Ok((true, false))
            }
            Invalidation::Rebuild => {
                self.rebuild_root().map_err(state_io)?;
                self.render_at(at)?;
                self.clear_pending(epoch);
                Ok((true, true))
            }
        }
    }

    /// Scheduler temporal vigente.
    pub fn scheduler(&self) -> &FrameScheduler {
        &self.scheduler
    }

    /// Ritmo objetivo de frames (p. ej. 30, 60, 90, 120 Hz;
    /// cualquier valor en 1..=1000). No afirma sincronización
    /// con el refresco físico: es un intervalo de temporizador.
    pub fn set_target_frame_rate(&mut self, hz: u32) -> io::Result<()> {
        self.ensure_not_terminated("configure the frame rate")?;
        if hz == 0 || hz > 1000 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("frecuencia de frame inválida: {hz} Hz"),
            ));
        }
        self.scheduler.set_interval(Duration::from_secs(1) / hz);
        Ok(())
    }

    /// Sets the target frame interval (06F pacing): hosts
    /// that can query the display refresh rate (e.g. 90/120
    /// Hz panels) should call this once at startup. The
    /// scheduler grid advances by this interval; it does
    /// not replace the host's own vsync/choreographer path.
    pub fn set_frame_interval(&mut self, interval: Duration) {
        self.scheduler.set_interval(interval);
    }

    /// Current target frame interval.
    pub fn frame_interval(&self) -> Duration {
        self.scheduler.interval()
    }

    /// Tiempo que el host puede esperar antes del próximo
    /// frame temporal, o `None` para bloquear indefinidamente
    /// (sin animación ni trabajo pendiente, en suspensión o
    /// tras terminar). Determinista respecto a `now`.
    pub fn frame_wait(&self, now: Instant) -> Option<Duration> {
        if !self.is_active() {
            return None;
        }
        // Async completions wake the host immediately
        // (Phase 07E): the next tick drains them.
        if self.hub.has_pending() {
            return Some(Duration::ZERO);
        }
        let tooltip_wait = self.tooltip_wait(now);
        let gesture_wait = self.next_gesture_deadline_wait(now);
        let scroll_wait = self.next_scroll_wait();
        if !self.scheduler.animation_active()
            && !self.keyboard_scroll.is_active()
            && self.pending_now() == Invalidation::None
            && !self.application.wants_periodic_ticks()
            && !self.animation_registry.values().any(|c| c.is_active())
            && tooltip_wait.is_none()
            && gesture_wait.is_none()
            && scroll_wait.is_none()
        {
            return None;
        }
        let mut wait = self.scheduler.time_until_due(now);
        if let Some(remaining) = tooltip_wait {
            wait = wait.min(remaining);
        }
        if let Some(remaining) = gesture_wait {
            wait = wait.min(remaining);
        }
        if let Some(remaining) = scroll_wait {
            wait = wait.min(remaining);
        }
        Some(wait)
    }

    /// Advances temporal work at `now` (host monotonic
    /// clock): lets the application step, invalidates if it
    /// changed, and runs at most one `flush` if the target
    /// interval elapsed. Never renders while suspended
    /// (resets the time reference to avoid accumulating debt)
    /// and errors if terminated.
    pub fn tick(&mut self, now: Instant) -> io::Result<FrameOutcome> {
        self.ensure_not_terminated("run a tick")?;
        self.advance_runtime_clock(now);
        if self.lifecycle == LifecycleState::Suspended {
            self.scheduler.reset_reference(now);
            return Ok(FrameOutcome::new(
                false,
                false,
                self.scheduler.animation_active(),
            ));
        }

        // Async completions land before the app tick so
        // results are visible to it in the same frame.
        let delivered = self.drain_async();
        // Gesture deadlines (M05.2): expired double-tap windows and
        // due long presses resolve before the app tick.
        self.process_gesture_deadlines(now);
        let elapsed = self.scheduler.begin_tick(now);
        // Scroll physics (M05.3): ballistic/spring/programmatic
        // activities and controller commands advance by elapsed
        // monotonic time before the application tick.
        self.process_scroll_activities(elapsed);
        let step = self.application.tick(elapsed);
        if step.changed {
            self.invalidate();
        }
        // Claimed animation controllers advance by real
        // elapsed time (Phase 07F); suspended ticks never
        // reach here, and the scheduler reference resets
        // while suspended, so resume does not jump.
        // Unified reduced-motion authority (M08.2): the
        // Runtime predicate decides here, at advance time.
        // Decorative controllers land on their final state
        // immediately; functional timers (Toast expiry)
        // advance by real elapsed time unaffected. An
        // override installed after the first build therefore
        // takes effect in both directions without poisoning
        // specs at claim time.
        let reduced = self.reduced_motion();
        let mut animations_changed = false;
        let mut animations_active = false;
        let mut changed_keys: Vec<WidgetKey> = Vec::new();
        for (key, controller) in &self.animation_registry {
            let changed = if reduced && !controller.is_functional() {
                if controller.is_active() {
                    controller.finish();
                    true
                } else {
                    false
                }
            } else {
                controller.advance(elapsed)
            };
            if changed {
                animations_changed = true;
                changed_keys.push(key.clone());
            }
            animations_active |= controller.is_active();
        }
        if animations_changed {
            // Selective invalidation (M08.2): when every
            // changed controller is claimed inside a
            // retained boundary, queue those regions for
            // the regional planner instead of forcing a
            // root rebuild. Any root-owned controller (or
            // unmapped key) keeps the conservative root
            // path via the normal Rebuild merge below.
            let mut regions: Vec<WidgetKey> = Vec::new();
            let mut all_owned = !changed_keys.is_empty();
            for key in &changed_keys {
                match self
                    .retained_regions
                    .iter()
                    .find(|(_, region)| region.animation_keys.contains(key))
                {
                    Some((region_key, _)) => {
                        if !regions.contains(region_key) {
                            regions.push(region_key.clone());
                        }
                    }
                    None => {
                        all_owned = false;
                        break;
                    }
                }
            }
            if all_owned {
                self.pending_animation_regions = regions;
            }
            self.merge_pending(Invalidation::Rebuild);
        }
        self.scheduler
            .set_animation_active(step.needs_next_frame || animations_active);

        // Tooltip reveal (Phase 07G): announce exactly once
        // when continuous hover crosses the delay.
        let mut tooltip_announced_now = false;
        if let Some(id) = self.hovered_button
            && self.tooltip_anchors.iter().any(|(anchor, _)| *anchor == id)
            && self.hover_tooltip_announced != Some(id)
            && let Some(since) = self.hover_since
            && now.saturating_duration_since(since) >= crate::widgets::TOOLTIP_DELAY
        {
            self.hover_tooltip_announced = Some(id);
            self.merge_pending(Invalidation::Rebuild);
            tooltip_announced_now = true;
        }

        if !self.scheduler.is_due(now)
            && delivered == 0
            && !animations_changed
            && !tooltip_announced_now
        {
            return Ok(FrameOutcome::new(
                false,
                false,
                step.needs_next_frame
                    || animations_active
                    || self.keyboard_scroll.is_active()
                    || self.pending_now() != Invalidation::None,
            ));
        }

        let mut scroll_invalidation = Invalidation::None;
        self.keyboard_scroll.advance(now, |id, offset| {
            if self.frame.scroll_offset(id) != offset {
                self.frame.set_scroll_offset(id, offset);
                let invalidation = if self.root.contains_virtual_scroll(id) {
                    Invalidation::Rebuild
                } else {
                    Invalidation::Paint
                };
                scroll_invalidation = scroll_invalidation.merge(invalidation);
            }
        });
        self.merge_pending(scroll_invalidation);
        // RT-18: rebuilt is sampled inside the flush (after
        // its async drain), not before it.
        let (rendered, rebuilt) = self.flush_inner(Some(now))?;
        Ok(FrameOutcome::new(
            rendered,
            rebuilt,
            step.needs_next_frame
                || animations_active
                || self.keyboard_scroll.is_active()
                || self.pending_now() != Invalidation::None,
        ))
    }

    /// Ejecuta `update` sobre la aplicación y, solo si devuelve
    /// `true` (hubo cambio, p. ej. `State::set`), solicita una
    /// reconstrucción agrupada. Es la vía para integrar
    /// `State` sin suscripciones: quien muta decide si hubo
    /// cambio. Mutar vía `application_mut()` no invalida por
    /// sí solo; hace falta `invalidate()` o esta vía. En
    /// suspensión sí ejecuta y conserva la invalidación; tras
    /// terminar devuelve error sin ejecutar el closure.
    pub fn update(&mut self, update: impl FnOnce(&mut A) -> bool) -> io::Result<bool> {
        self.ensure_not_terminated("update the application")?;
        let changed = update(&mut self.application);
        if changed {
            self.invalidate();
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn default_interval_is_60_hz() {
        let scheduler = FrameScheduler::default();
        assert_eq!(scheduler.interval(), Duration::from_secs(1) / 60);
        assert!(!scheduler.animation_active());
    }

    #[test]
    fn first_frame_is_due_and_then_interval_governs() {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(Duration::from_millis(10));

        assert!(scheduler.is_due(base));
        assert_eq!(scheduler.time_until_due(base), Duration::ZERO);

        scheduler.note_frame(base);
        assert!(!scheduler.is_due(at(base, 9)));
        assert_eq!(
            scheduler.time_until_due(at(base, 9)),
            Duration::from_millis(1)
        );
        assert!(scheduler.is_due(at(base, 10)));
        assert_eq!(scheduler.time_until_due(at(base, 25)), Duration::ZERO);
    }

    #[test]
    fn begin_tick_measures_elapsed_and_resets_after_suspension() {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(Duration::from_millis(16));

        assert_eq!(scheduler.begin_tick(base), Duration::ZERO);
        assert_eq!(
            scheduler.begin_tick(at(base, 40)),
            Duration::from_millis(40)
        );
        assert_eq!(scheduler.begin_tick(at(base, 45)), Duration::from_millis(5));

        scheduler.suspend();
        assert_eq!(scheduler.begin_tick(at(base, 10_000)), Duration::ZERO);
        assert_eq!(
            scheduler.begin_tick(at(base, 10_016)),
            Duration::from_millis(16)
        );
    }

    #[test]
    fn reset_reference_discards_suspended_time() {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(Duration::from_millis(16));

        scheduler.begin_tick(base);
        scheduler.suspend();
        scheduler.reset_reference(at(base, 5_000));
        assert_eq!(
            scheduler.begin_tick(at(base, 5_020)),
            Duration::from_millis(20)
        );
    }

    /// Simula ticks del host cada `step_ms` durante `horizon_ms`
    /// contando renders (vencimiento + `note_frame` en ese tick).
    fn simulate(step_ms: u64, interval: Duration, horizon_ms: u64) -> usize {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(interval);
        scheduler.note_frame(base);
        let mut renders = 0;
        let mut t = step_ms;
        while t <= horizon_ms {
            let now = at(base, t);
            if scheduler.is_due(now) {
                renders += 1;
                scheduler.note_frame(now);
            }
            t += step_ms;
        }
        renders
    }

    #[test]
    fn absolute_grid_preserves_cadence_at_16_and_17_ms_steps() {
        let hz60 = Duration::from_secs(1) / 60;
        // Antes de la rejilla absoluta: ~31 renders en 1 s con
        // pasos de 16 ms. Ahora la cadencia se conserva.
        let at16 = simulate(16, hz60, 1000);
        assert!((59..=62).contains(&at16), "16 ms steps rendered {at16}");
        let at17 = simulate(17, hz60, 1000);
        assert!((57..=60).contains(&at17), "17 ms steps rendered {at17}");
    }

    #[test]
    fn absolute_grid_scales_with_target_frequency() {
        let at30 = simulate(16, Duration::from_secs(1) / 30, 1000);
        assert!((28..=32).contains(&at30), "30 Hz rendered {at30}");
        let at90 = simulate(16, Duration::from_secs(1) / 90, 1000);
        assert_eq!(at90, 62, "90 Hz is tick-bound at 16 ms steps");
        let at120 = simulate(16, Duration::from_secs(1) / 120, 1000);
        assert_eq!(at120, 62, "120 Hz is tick-bound at 16 ms steps");
    }

    #[test]
    fn late_wake_skips_missed_slots_without_burst() {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(Duration::from_millis(10));
        scheduler.note_frame(base);

        // Despertar 10 s tarde: un solo vencimiento, y el
        // siguiente queda en el futuro de la rejilla (sin
        // ráfaga de recuperación en el mismo tick).
        let late = at(base, 10_000);
        assert!(scheduler.is_due(late));
        scheduler.note_frame(late);
        assert!(!scheduler.is_due(late));
        let wait = scheduler.time_until_due(late);
        assert!(wait > Duration::ZERO && wait <= Duration::from_millis(10));
    }

    #[test]
    fn irregular_steps_keep_the_grid_phase() {
        let base = Instant::now();
        let mut scheduler = FrameScheduler::new(Duration::from_millis(20));
        scheduler.note_frame(base);

        // 7 ms + 29 ms + 33 ms ≈ dos intervalos (40 ms): dos
        // renders como máximo, nunca ráfaga acumulada.
        let mut renders = 0;
        for offset in [7u64, 36, 69] {
            let now = at(base, offset);
            if scheduler.is_due(now) {
                renders += 1;
                scheduler.note_frame(now);
            }
        }
        assert_eq!(renders, 2);
    }

    #[test]
    fn tick_outcome_separates_changed_from_active() {
        assert_eq!(TickOutcome::default(), TickOutcome::new(false, false));
        assert_eq!(
            TickOutcome::new(true, false),
            TickOutcome {
                changed: true,
                needs_next_frame: false
            }
        );
        assert_eq!(
            FrameOutcome::default(),
            FrameOutcome::new(false, false, false)
        );
    }
}
