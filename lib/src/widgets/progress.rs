use super::{Expanded, Row, SizedBox, Widget};
use crate::{Color, View};

/// Indicador de progreso determinado: pista con relleno
/// proporcional usando pesos `flex` (relleno ∝ valor, resto ∝
/// 1−valor), sin animación propia. El ancho lo define el padre
/// (en una `Column` con `stretch`, o asignado por flex): la
/// fila de segmentos se expande a ese ancho.
///
/// Normalización: `NaN` y −∞ ⇒ 0; +∞ ⇒ 1; el resto se clampea
/// a `[0, 1]`. Sin modo indeterminado (sin consumidor temporal).
pub struct LinearProgressIndicator {
    value: f32,
    thickness: usize,
    track_color: Color,
    progress_color: Color,
    radius: usize,
    padding: usize,
}

impl LinearProgressIndicator {
    pub fn new(value: f32) -> Self {
        Self {
            value: Self::normalized(value),
            thickness: 4,
            track_color: Color(220, 220, 220),
            progress_color: Color(30, 100, 220),
            radius: 2,
            padding: 0,
        }
    }

    pub fn normalized(value: f32) -> f32 {
        if value.is_nan() || value == f32::NEG_INFINITY {
            0.0
        } else if value == f32::INFINITY {
            1.0
        } else {
            value.clamp(0.0, 1.0)
        }
    }

    /// Valor normalizado efectivo ya aplicado por `new`.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Grosor en píxeles lógicos (mínimo efectivo: 1).
    pub fn thickness(mut self, thickness: usize) -> Self {
        self.thickness = thickness.max(1);
        self
    }

    pub fn track_color(mut self, color: Color) -> Self {
        self.track_color = color;
        self
    }

    pub fn progress_color(mut self, color: Color) -> Self {
        self.progress_color = color;
        self
    }

    /// Radio de esquinas aplicado a cada segmento.
    pub fn radius(mut self, radius: usize) -> Self {
        self.radius = radius;
        self
    }

    pub fn padding(mut self, pixels: usize) -> Self {
        self.padding = pixels;
        self
    }

    pub fn build(self) -> View {
        const STEPS: u32 = 1000;
        let fill = (self.value * STEPS as f32).round() as u32;
        let rest = STEPS - fill;
        let segment = |color: Color, weight: u32| {
            Expanded::new(
                SizedBox::new()
                    .height(self.thickness)
                    .background(color)
                    .rounded(self.radius),
            )
            .flex(weight)
        };
        let row = Row::new()
            .child(segment(self.progress_color, fill))
            .child(segment(self.track_color, rest))
            .build();
        if self.padding > 0 {
            row.padding(self.padding)
        } else {
            row
        }
    }
}

impl Widget for LinearProgressIndicator {
    fn build(self) -> View {
        LinearProgressIndicator::build(self)
    }
}
