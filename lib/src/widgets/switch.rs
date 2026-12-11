use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::{Align, Button, Row, SizedBox, Text, WidgetKey};
use crate::{ButtonId, Color, HorizontalAlignment, VerticalAlignment, View};

const PRIMARY: Color = Color(30, 100, 220);
const TRACK_OFF: Color = Color(200, 200, 205);
const DISABLED: Color = Color(170, 170, 175);
const INK: Color = Color(40, 40, 40);

/// Interruptor booleano con estado local. La pista es una
/// píldora y el thumb un círculo alineado a izquierda
/// (apagado) o derecha (encendido) según el valor real; sin
/// animación de desplazamiento (sin ticks permanentes).
pub struct Switch {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
    initial: bool,
    enabled: bool,
    modifiers: ViewModifiers,
}

impl Switch {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: String::new(),
            initial: false,
            enabled: true,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn initial(mut self, initial: bool) -> Self {
        self.initial = initial;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let on = *ctx.state::<bool>(&key, || self.initial);
        if self.enabled {
            ctx.bind_button(self.button_id, key, |state: &mut bool| {
                *state = !*state;
                true
            });
        }
        let (track, thumb_color) = if !self.enabled {
            (DISABLED, Color(230, 230, 235))
        } else if on {
            (PRIMARY, Color(255, 255, 255))
        } else {
            (TRACK_OFF, Color(255, 255, 255))
        };
        let thumb = SizedBox::new()
            .size(20, 20)
            .rounded(10)
            .background(thumb_color);
        let track_view = SizedBox::new()
            .size(52, 28)
            .rounded(14)
            .background(track)
            .child(
                Align::new(thumb)
                    .horizontal(if on {
                        HorizontalAlignment::End
                    } else {
                        HorizontalAlignment::Start
                    })
                    .vertical(VerticalAlignment::Center),
            )
            .build();

        let mut row = Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(track_view);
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

impl StatefulWidget for Switch {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Switch::build(self, ctx)
    }
}
