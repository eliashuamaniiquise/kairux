use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{Button, Column, Row, Text};
use crate::{ButtonId, Color, SizedBox, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme) -> View {
    let colors = &theme.colors;
    let swatch = |name: &str, color: Color| {
        Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(
                SizedBox::new()
                    .size(36, 14)
                    .background(color)
                    .outline(Color(150, 150, 150)),
            )
            .child(Text::new(name.to_string()).color(theme.colors.on_surface))
    };

    let toggle_label = if app.dark {
        "Tema oscuro (toca para claro)"
    } else {
        "Tema claro (toca para oscuro)"
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Tema",
            "MaterialTheme claro/oscuro del esquema, construido al vuelo: toda la galería se recolorea.",
            Button::new(toggle_label).id(ButtonId(91)),
        ))
        .child(section(
            theme,
            "Roles de color",
            "ColorScheme completo del tema vigente.",
            Column::new()
                .spacing(4)
                .child(swatch("surface", colors.surface))
                .child(swatch("on_surface", colors.on_surface))
                .child(swatch("on_surface_variant", colors.on_surface_variant))
                .child(swatch("elevated", colors.elevated))
                .child(swatch("primary", colors.primary))
                .child(swatch("on_primary", colors.on_primary))
                .child(swatch("primary_container", colors.primary_container))
                .child(swatch("on_primary_container", colors.on_primary_container))
                .child(swatch("secondary_container", colors.secondary_container))
                .child(swatch("on_secondary_container", colors.on_secondary_container))
                .child(swatch("tertiary_container", colors.tertiary_container))
                .child(swatch("on_tertiary_container", colors.on_tertiary_container)),
        ))
        .child(section(
            theme,
            "Componentes con tema",
            "Card, badge, progreso y botón tonal con roles del esquema.",
            Column::new()
                .spacing(8)
                .child(theme.card(Text::new("Tarjeta Material").color(theme.colors.on_surface).build()))
                .child(Row::new().spacing(8).child(theme.badge("Tema")).child(theme.filled_tonal_button(ButtonId(92), "Tonal")))
                .child(theme.primary_progress(0.65)),
        ))
        .build()
}
