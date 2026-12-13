use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{BuildContext, CounterWidget, Row, Text};
use crate::{Button, ButtonId, View};

fn counter_button(name: &str) -> ButtonId {
    match name {
        "a" => ButtonId(51),
        "b" => ButtonId(52),
        _ => ButtonId(53),
    }
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let mut counters = Row::new().spacing(12);
    for key in &app.order {
        counters =
            counters.child(CounterWidget::new(key.clone(), counter_button(key.name())).build(ctx));
    }
    let retained = ctx.claimed_count();

    crate::Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Contadores locales",
            "Cada contador es un CounterWidget con WidgetKey propia: el estado sigue a la clave, no a la posición.",
            counters,
        ))
        .child(section(
            theme,
            "Controles de identidad",
            "Reordenar invierte el orden sin intercambiar contadores; eliminar libera el estado; restaurar lo reinicializa.",
            Row::new()
                .spacing(8)
                .child(Button::new("Reordenar").id(ButtonId(71)))
                .child(Button::new("Eliminar c").id(ButtonId(72)))
                .child(Button::new("Restaurar c").id(ButtonId(73))),
        ))
        .child(section(
            theme,
            "Diagnóstico de estado",
            "Estados retenidos ahora mismo en el almacén del Runtime (sale de esta construcción).",
            Text::new(format!("Estados locales retenidos tras esta construcción: {retained}"))
                .color(theme.colors.on_surface)
                .wrap(crate::TextWrap::Word),
        ))
        .build()
}
