use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, PointerPhase, PointerSample, StatefulWidget};
use super::{Column, Expanded, Row, SizedBox, Text, Widget, WidgetKey};
use crate::{ButtonId, Color, View};

const PRIMARY: Color = Color(30, 100, 220);
const TRACK: Color = Color(200, 200, 205);
const DISABLED: Color = Color(170, 170, 175);
const INK: Color = Color(40, 40, 40);

/// Estado local de un `Slider`.
#[derive(Debug, Clone, Copy)]
pub struct SliderState {
    value: f32,
}

impl SliderState {
    pub fn value(&self) -> f32 {
        self.value
    }
}

/// Normaliza y ajusta un valor al rango (con snap opcional).
/// `NaN`/−∞ ⇒ mínimo; `+∞` ⇒ máximo; el resto se clampea.
fn normalize(value: f32, min: f32, max: f32, step: Option<f32>) -> f32 {
    if max <= min {
        return min;
    }
    let mut value = if value.is_nan() || value == f32::NEG_INFINITY {
        min
    } else if value == f32::INFINITY {
        max
    } else {
        value.clamp(min, max)
    };
    if let Some(step) = step
        && step > 0.0
        && step.is_finite()
    {
        value = ((value - min) / step).round() * step + min;
        value = value.clamp(min, max);
    }
    value
}

fn value_at(
    sample: &PointerSample,
    min: f32,
    max: f32,
    step: Option<f32>,
) -> f32 {
    let (rect_x, _rect_y, rect_w, _rect_h) = sample.rect;
    if rect_w == 0 || max <= min {
        return min;
    }
    let rel = sample.x.saturating_sub(rect_x);
    let fraction = if rel >= rect_w {
        1.0
    } else {
        rel as f32 / rect_w as f32
    };
    normalize(min + fraction * (max - min), min, max, step)
}

/// Control deslizante determinado con captura de puntero
/// (`PointerPhase::Down/Move/Up` del `Runtime`): tap para
/// saltar al valor, arrastre para recorrer (clamp fuera del
/// rect), liberación fuera también vale. Sin captura no hay
/// binding y el arrastre no desplaza scrolls ni activa
/// botones: el host traduce los movimientos a `PointerMove`
/// solo mientras el `Runtime` reporta captura activa.
pub struct Slider {
    key: WidgetKey,
    button_id: ButtonId,
    min: f32,
    max: f32,
    step: Option<f32>,
    initial: f32,
    enabled: bool,
    label: Option<View>,
    modifiers: ViewModifiers,
}

impl Slider {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            min: 0.0,
            max: 1.0,
            step: None,
            initial: 0.0,
            enabled: true,
            label: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Rango `[min, max]` (finito; si `max <= min`, todo vale `min`).
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = if min.is_finite() { min } else { 0.0 };
        self.max = if max.is_finite() && max > self.min {
            max
        } else {
            self.min
        };
        self
    }

    /// Incremento de ajuste (ignorado si no es finito y positivo).
    pub fn step(mut self, step: f32) -> Self {
        self.step = if step.is_finite() && step > 0.0 {
            Some(step)
        } else {
            None
        };
        self
    }

    pub fn initial(mut self, value: f32) -> Self {
        self.initial = value;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn label(mut self, label: impl Widget) -> Self {
        self.label = Some(label.build());
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let (min, max, step) = (self.min, self.max, self.step);
        let initial = normalize(self.initial, min, max, step);
        let value = ctx.state::<SliderState>(&key, || SliderState { value: initial }).value;
        if self.enabled {
            ctx.bind_pointer(self.button_id, key, move |state: &mut SliderState, sample| {
                if sample.phase == PointerPhase::Down
                    || sample.phase == PointerPhase::Move
                    || sample.phase == PointerPhase::Up
                {
                    let next = value_at(sample, min, max, step);
                    if next != state.value {
                        state.value = next;
                        return true;
                    }
                }
                false
            });
        }

        let fraction = if max > min {
            ((value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_weight = (fraction * 1000.0).round() as u32;
        let (fill_color, track_color) = if self.enabled {
            (PRIMARY, TRACK)
        } else {
            (DISABLED, Color(215, 215, 220))
        };
        let track = Row::new()
            .spacing(2)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(
                Expanded::new(
                    SizedBox::new()
                        .height(4)
                        .rounded(2)
                        .background(fill_color),
                )
                .flex(fill_weight),
            )
            .child(
                SizedBox::new()
                    .size(16, 16)
                    .rounded(8)
                    .background(fill_color),
            )
            .child(
                Expanded::new(
                    SizedBox::new()
                        .height(4)
                        .rounded(2)
                        .background(track_color),
                )
                .flex(1000 - fill_weight),
            )
            .build();
        // El área de captura es el `Container` estirado con el
        // campo button fijado: `Button` no estira su columna
        // interna y la pista quedaría en su ancho natural.
        let track_button = if self.enabled {
            let mut view = super::container(track);
            view.button = Some(self.button_id);
            view
        } else {
            track
        };
        let row = Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(Expanded::new(track_button))
            .child(
                Text::new(format!("{value:.2}"))
                    .color(if self.enabled { INK } else { DISABLED }),
            );
        let row = row.build();

        let mut column = Column::new().spacing(4).stretch();
        if let Some(label) = self.label {
            column = column.child(label);
        }
        column = column.child(row);
        self.modifiers.apply(column.build())
    }
}

impl StatefulWidget for Slider {
    type State = SliderState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> SliderState {
        SliderState {
            value: normalize(self.initial, self.min, self.max, self.step),
        }
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Slider::build(self, ctx)
    }
}
