use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::{Align, Button, Column, Row, SizedBox, Widget, WidgetKey};
use crate::{ButtonId, Color, View};

const PRIMARY: Color = Color(30, 100, 220);
const OUTLINE: Color = Color(120, 120, 120);
const DISABLED: Color = Color(160, 160, 165);

/// Estado de un `RadioGroup`: a lo sumo una opción seleccionada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RadioState {
    selected: Option<String>,
}

impl RadioState {
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
}

struct RadioOption {
    value: String,
    label: View,
    enabled: bool,
}

/// Grupo de selección mutuamente excluyente. La selección es
/// un único `Option<String>` en el estado del grupo (nunca
/// varios booleanos): por construcción no puede haber dos
/// opciones seleccionadas. Los `ButtonId` de las opciones se
/// asignan secuencialmente desde `first_button_id` (el llamador
/// reserva ese rango, como con cualquier otro id manual).
/// Si la opción seleccionada desaparece de la lista, ninguna
/// se muestra seleccionada y el valor se conserva en el estado
/// mientras el grupo siga presente (documentado).
pub struct RadioGroup {
    key: WidgetKey,
    first_button_id: ButtonId,
    options: Vec<RadioOption>,
    initial: Option<String>,
    modifiers: ViewModifiers,
}

impl RadioGroup {
    pub fn new(key: WidgetKey, first_button_id: ButtonId) -> Self {
        Self {
            key,
            first_button_id,
            options: Vec::new(),
            initial: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn option(mut self, value: impl Into<String>, label: impl Widget) -> Self {
        self.options.push(RadioOption {
            value: value.into(),
            label: label.build(),
            enabled: true,
        });
        self
    }

    /// Opción mostrada pero deshabilitada (sin binding).
    pub fn disabled_option(mut self, value: impl Into<String>, label: impl Widget) -> Self {
        self.options.push(RadioOption {
            value: value.into(),
            label: label.build(),
            enabled: false,
        });
        self
    }

    /// Selección inicial por valor (solo la primera construcción).
    pub fn initial(mut self, value: impl Into<String>) -> Self {
        self.initial = Some(value.into());
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let initial = self.initial.clone();
        let selected = ctx
            .state::<RadioState>(&key, || RadioState { selected: initial })
            .selected
            .clone();

        let mut column = Column::new().spacing(8);
        for (index, option) in self.options.into_iter().enumerate() {
            let is_selected = selected.as_deref() == Some(option.value.as_str());
            let dot_color = if !option.enabled {
                DISABLED
            } else if is_selected {
                PRIMARY
            } else {
                OUTLINE
            };
            let mut indicator = SizedBox::new()
                .size(18, 18)
                .rounded(9)
                .outline(dot_color);
            if is_selected {
                indicator = indicator.child(
                    Align::center(
                        SizedBox::new()
                            .size(9, 9)
                            .rounded(5)
                            .background(if option.enabled { PRIMARY } else { DISABLED }),
                    ),
                );
            }
            let row = Row::new()
                .spacing(8)
                .cross_alignment(crate::CrossAxisAlignment::Center)
                .child(indicator)
                .child(option.label)
                .build();
            if option.enabled {
                let button_id = ButtonId(self.first_button_id.0 + index as u64);
                let value = option.value.clone();
                ctx.bind_button(button_id, key.clone(), move |state: &mut RadioState| {
                    if state.selected.as_deref() == Some(value.as_str()) {
                        false
                    } else {
                        state.selected = Some(value.clone());
                        true
                    }
                });
                column = column.child(Button::new("").id(button_id).child(row));
            } else {
                column = column.child(row);
            }
        }
        self.modifiers.apply(column.build())
    }
}

impl StatefulWidget for RadioGroup {
    type State = RadioState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> RadioState {
        RadioState {
            selected: self.initial.clone(),
        }
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        RadioGroup::build(self, ctx)
    }
}
