use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{Button, Column, Row, Text, reveal, sized_box};
use crate::{ButtonId, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme) -> View {
    let value = app.transition.value();
    let percent = value as u32 * 100 / u32::from(u16::MAX);
    let state = if app.animating {
        "en curso"
    } else {
        "detenida (el scheduler reposa)"
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Reveal con Transition",
            "La barra se revela con el progreso de la transición (tick del scheduler).",
            Column::new()
                .spacing(6)
                .stretch()
                .child(reveal(
                    value,
                    sized_box(Some(220), Some(26), None).background(theme.colors.primary),
                ))
                .child(theme.primary_progress(value as f32 / f32::from(u16::MAX))),
        ))
        .child(section(
            theme,
            "Controles",
            format!("Estado: {state} · {percent} %"),
            Row::new()
                .spacing(8)
                .child(Button::new("Iniciar").id(ButtonId(81)))
                .child(Button::new("Reiniciar").id(ButtonId(82)))
                .child(Button::new("Cambiar dirección").id(ButtonId(83))),
        ))
        .child(section(
            theme,
            "Duración",
            format!("Duración actual: {} ms", app.anim_duration_ms),
            Row::new()
                .spacing(8)
                .child(Button::new("400 ms").id(ButtonId(84)))
                .child(Button::new("1000 ms").id(ButtonId(85)))
                .child(Button::new("2000 ms").id(ButtonId(86))),
        ))
        .child(Text::new("Al terminar, tick deja de pedir frames: no hay bucle permanente.").color(theme.colors.on_surface_variant))
        .build()
}
