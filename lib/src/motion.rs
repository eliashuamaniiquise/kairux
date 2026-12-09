/// Transición normalizada. Los extremos son 0 y `u16::MAX`.
/// Al invertirla parte del valor que se estaba mostrando.
#[derive(Clone, Copy)]
pub struct Transition {
    from: u16,
    target: u16,
    elapsed_ms: u32,
    duration_ms: u32,
}

impl Transition {
    pub const fn new(value: u16) -> Self {
        Self {
            from: value,
            target: value,
            elapsed_ms: 0,
            duration_ms: 0,
        }
    }

    pub fn value(self) -> u16 {
        if self.elapsed_ms >= self.duration_ms {
            return self.target;
        }
        let t = f64::from(self.elapsed_ms) / f64::from(self.duration_ms);
        let eased = t * t * (3.0 - 2.0 * t);
        (f64::from(self.from) + (f64::from(self.target) - f64::from(self.from)) * eased).round()
            as u16
    }

    pub fn retarget(&mut self, target: u16, duration_ms: u32) {
        if self.target == target {
            return;
        }
        self.from = self.value();
        self.target = target;
        self.elapsed_ms = 0;
        self.duration_ms = if self.from == target { 0 } else { duration_ms };
    }

    /// Avanza la transición. Devuelve si estaba activa en este cuadro.
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        if self.elapsed_ms >= self.duration_ms {
            return false;
        }
        self.elapsed_ms = self
            .elapsed_ms
            .saturating_add(elapsed_ms)
            .min(self.duration_ms);
        true
    }

    pub fn finish(&mut self) {
        self.elapsed_ms = self.duration_ms;
    }
}
