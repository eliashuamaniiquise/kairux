use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::{Button, Column, Expanded, Row, Text, Widget, WidgetKey};
use crate::{ButtonId, Color, View};

/// Fila expandible: encabezado interactivo (botón con el id
/// dado) y contenido arbitrario que ocupa layout real solo
/// cuando está expandido (sin `Reveal`: la altura es la del
/// contenido, los botones internos funcionan y el scroll
/// exterior lo desplaza como cualquier otro contenido).
pub struct ExpandableTile {
    key: WidgetKey,
    button_id: ButtonId,
    title: Option<View>,
    content: Option<View>,
    initial_expanded: bool,
    modifiers: ViewModifiers,
}

impl ExpandableTile {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            title: None,
            content: None,
            initial_expanded: false,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn title(mut self, title: impl Widget) -> Self {
        self.title = Some(title.build());
        self
    }

    pub fn content(mut self, content: impl Widget) -> Self {
        self.content = Some(content.build());
        self
    }

    pub fn initial_expanded(mut self, expanded: bool) -> Self {
        self.initial_expanded = expanded;
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let expanded = *ctx.state::<bool>(&key, || self.initial_expanded);
        ctx.bind_button(self.button_id, key, |state: &mut bool| {
            *state = !*state;
            true
        });

        let title = self.title.unwrap_or_else(|| crate::column([]));
        let header = Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(Expanded::new(title))
            .child(Text::new(if expanded { "-" } else { "+" }).color(Color(40, 40, 40)))
            .build();
        let header = Button::new("").id(self.button_id).child(header).build();

        let mut column = Column::new().spacing(8).child(header);
        if expanded && let Some(content) = self.content {
            column = column.child(content);
        }
        self.modifiers.apply(column.build())
    }
}

impl StatefulWidget for ExpandableTile {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial_expanded
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        ExpandableTile::build(self, ctx)
    }
}
