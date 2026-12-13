//! Viewport entry points (ARQ-02 extraction): resize
//! events, physical-size changes and scroll requests
//! routed through the Runtime.

use super::*;

impl<A: Application> Runtime<A> {
    pub(super) fn resize_event(
        &mut self,
        width: usize,
        height: usize,
        density: f32,
    ) -> io::Result<EventOutcome> {
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.resize_with_density_f32(width, height, density)?;
        let after = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        let changed = before != after && self.is_active();
        if changed && !self.virtual_windows.is_empty() {
            // Las ventanas virtuales se calcularon para el
            // viewport anterior: reconstruir ya, no esperar a
            // la siguiente interacción.
            self.rebuild_root().map_err(state_io)?;
            return Ok(EventOutcome::new(true, true));
        }
        Ok(EventOutcome::new(changed, false))
    }

    /// Cancela la pulsación en curso. Devuelve si había una.
    pub fn pointer_cancel(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        self.capture_session = None;
        let had_hover = self.hovered_button.take().is_some();
        self.hover_since = None;
        self.hover_tooltip_announced = None;
        self.frame.pointer_cancel() || had_hover
    }

    pub fn pressed_button(&self) -> Option<ButtonId> {
        self.frame.pressed_button()
    }

    /// Desplaza el contenedor bajo el puntero. Un delta positivo baja.
    pub fn scroll_vertical(&mut self, x: usize, y: usize, delta: isize) -> bool {
        if !self.is_active() {
            return false;
        }
        let Some(id) = self.frame.scroll_vertical_id(x, y, delta) else {
            return false;
        };
        self.keyboard_scroll.cancel_motion(id);
        true
    }

    pub fn resize(&mut self, width: usize, height: usize) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize(width, height)?;
        self.after_resize(before);
        Ok(())
    }

    /// Densidad entera heredada (1× o 2×).
    pub fn resize_with_density(
        &mut self,
        width: usize,
        height: usize,
        density: usize,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize_with_density(width, height, density)?;
        self.after_resize(before);
        Ok(())
    }

    /// Densidad fraccionaria (`0 < density ≤ 8`, finita).
    pub fn resize_with_density_f32(
        &mut self,
        width: usize,
        height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame.resize_with_density_f32(width, height, density)?;
        self.after_resize(before);
        Ok(())
    }

    /// Dimensiones físicas exactas + densidad fraccionaria
    /// (p. ej. 1080×2400 a 2.75× sin obligar lógicas enteras).
    pub fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.ensure_not_terminated("redimensionar")?;
        let before = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        self.frame
            .resize_physical_with_density(physical_width, physical_height, density)?;
        self.after_resize(before);
        Ok(())
    }

    fn after_resize(&mut self, before: ((usize, usize), (usize, usize), f32)) {
        let after = (
            self.frame.dimensions(),
            self.frame.pixel_dimensions(),
            self.frame.density(),
        );
        if before != after && self.lifecycle == LifecycleState::Suspended {
            self.merge_pending(Invalidation::Paint);
        }
    }
}
