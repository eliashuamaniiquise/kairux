use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::{Align, Button, Row, SizedBox, Text, WidgetKey};
use crate::{ButtonId, Color, View};

const PRIMARY: Color = Color(30, 100, 220);
const OUTLINE: Color = Color(120, 120, 120);
const DISABLED: Color = Color(160, 160, 165);
const INK: Color = Color(40, 40, 40);

/// Casilla de verificación con estado local (`bool` en el
/// almacén del `Runtime`). El indicador es un cuadrado
/// redondeado con un núcleo relleno cuando está marcada
/// (geometría del motor, sin glifos de iconos). Deshabilitada:
/// sin botón ni binding, colores atenuados, el estado se conserva.
pub struct Checkbox {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
    initial: bool,
    enabled: bool,
    size: usize,
    modifiers: ViewModifiers,
}

impl Checkbox {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: String::new(),
            initial: false,
            enabled: true,
            size: 22,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Valor inicial (solo la primera vez que aparece la clave).
    pub fn initial(mut self, initial: bool) -> Self {
        self.initial = initial;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Lado de la caja en píxeles lógicos.
    pub fn size(mut self, size: usize) -> Self {
        self.size = size.max(8);
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let checked = *ctx.state::<bool>(&key, || self.initial);
        if self.enabled {
            ctx.bind_button(self.button_id, key, |state: &mut bool| {
                *state = !*state;
                true
            });
        }
        let (fill, outline) = if !self.enabled {
            (DISABLED, DISABLED)
        } else if checked {
            (PRIMARY, PRIMARY)
        } else {
            (Color(0, 0, 0), OUTLINE)
        };
        let mut indicator = SizedBox::new()
            .size(self.size, self.size)
            .rounded((self.size / 5).max(2))
            .outline(outline);
        if checked {
            let inner = self.size / 2;
            indicator = indicator.child(
                Align::center(
                    SizedBox::new()
                        .size(inner, inner)
                        .rounded(2)
                        .background(Color(255, 255, 255)),
                ),
            );
        }
        if checked {
            indicator = indicator.background(fill);
        }

        let mut row = Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(indicator);
        if !self.label.is_empty() {
            row = row.child(
                Text::new(self.label).color(if self.enabled { INK } else { DISABLED }),
            );
        }
        let row = row.build();
        let view = if self.enabled {
            Button::new("").id(self.button_id).child(row).build()
        } else {
            row
        };
        self.modifiers.apply(view)
    }
}

impl StatefulWidget for Checkbox {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Checkbox::build(self, ctx)
    }
}
