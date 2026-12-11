//! Galería de componentes básicos compartida entre la demo de
//! escritorio (tests) y el host Android: una sola composición
//! para ambos consumidores, sin duplicar la aplicación.

use super::{
    AppBar, Avatar, Badge, BuildContext, Chip, Column, CounterWidget, Divider, ListTile, Row,
    Text, WidgetKey,
};
use crate::material::MaterialTheme;
use crate::{ButtonId, View};

/// ID del `ListTile` clicable de la galería (negocio de la app).
pub const GALLERY_TILE_ID: ButtonId = ButtonId(21);
/// IDs de los contadores locales de la galería: `gallery:a/b/c`.
pub const GALLERY_COUNTER_IDS: [ButtonId; 3] = [ButtonId(31), ButtonId(32), ButtonId(33)];

/// Contenido de la galería (sin scroll propio: el llamador lo
/// coloca en su superficie). Requiere el contexto para los
/// `CounterWidget` incluidos.
pub fn component_gallery(theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let colors = &theme.colors;
    let progress_row = |label: &str, value: f32| {
        Column::new()
            .stretch()
            .child(theme.text(label))
            .child(theme.primary_progress(value))
    };

    let mut counters = Row::new().spacing(12);
    for (name, id) in ["a", "b", "c"].into_iter().zip(GALLERY_COUNTER_IDS) {
        counters = counters.child(CounterWidget::new(WidgetKey::new("gallery", name), id).build(ctx));
    }

    Column::new()
        .spacing(12)
        .stretch()
        .child(
            AppBar::new()
                .title(theme.styled_text(
                    "Galeria",
                    theme.typography.title,
                    colors.on_surface,
                ))
                .trailing(
                    Badge::new("8.4")
                        .background(colors.secondary_container)
                        .text_color(colors.on_secondary_container),
                )
                .height(48)
                .background(colors.elevated)
                .padding(12),
        )
        .child(
            theme.card(
                Column::new()
                    .child(
                        ListTile::new()
                            .leading(Avatar::new("AB").background(colors.primary))
                            .title(theme.text("Primera fila"))
                            .subtitle(theme.text("Avatar, titulo y subtitulo"))
                            .trailing(Badge::count(2)),
                    )
                    .child(Divider::new().margin(4))
                    .child(
                        ListTile::new()
                            .id(GALLERY_TILE_ID)
                            .title(theme.text("Fila clicable"))
                            .subtitle(theme.text("Su click llega a on_click"))
                            .trailing(Badge::count(7)),
                    )
                    .build(),
            ),
        )
        .child(
            Row::new()
                .spacing(8)
                .child(Chip::new("Kairux"))
                .child(Chip::new("Rust").background(colors.tertiary_container))
                .child(Badge::new("Nuevo")),
        )
        .child(progress_row("Progreso 0%", 0.0))
        .child(progress_row("Progreso 25%", 0.25))
        .child(progress_row("Progreso 50%", 0.5))
        .child(progress_row("Progreso 75%", 0.75))
        .child(progress_row("Progreso 100%", 1.0))
        .child(counters)
        .child(
            Row::new()
                .spacing(8)
                .child(theme.filled_tonal_button(ButtonId(41), "Primario"))
                .child(crate::Button::new("Plano").id(ButtonId(42))),
        )
        .child(Text::new("Fin de la galeria").color(colors.on_surface_variant))
        .build()
}
