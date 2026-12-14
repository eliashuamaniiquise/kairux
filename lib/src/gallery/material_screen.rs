use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{
    BuildContext, Button, Column, Icon, IconButton, IconGlyph, Row, Surface, SurfaceTone, Text,
};
use crate::{ButtonId, Color, SizedBox, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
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
            "Modo de tema (M07.1)",
            "Light/Dark explicitos nunca son anulados por el sistema; System sigue la apariencia del anfitrión (en escritorio, KAIRUX_SYSTEM_THEME).",
            Column::new()
                .spacing(8)
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Button::new("Claro").id(ButtonId(93)))
                        .child(Button::new("Oscuro").id(ButtonId(94)))
                        .child(Button::new("Sistema").id(ButtonId(95))),
                )
                .child(Text::new(format!("Modo vigente: {:?}", app.theme_mode)).color(theme.colors.on_surface)),
        ))
        .child(section(
            theme,
            "Tokens de diseño",
            "Escalas logicas del tema vigente (spacing/shape/componente).",
            Column::new()
                .spacing(4)
                .child(Text::new(format!(
                    "spacing xs={:.0} sm={:.0} md={:.0}",
                    theme.tokens.spacing.xs,
                    theme.tokens.spacing.sm,
                    theme.tokens.spacing.md
                )).color(theme.colors.on_surface))
                .child(Text::new(format!(
                    "spacing lg={:.0} xl={:.0}",
                    theme.tokens.spacing.lg,
                    theme.tokens.spacing.xl
                )).color(theme.colors.on_surface))
                .child(Text::new(format!(
                    "shape s={:.0} m={:.0} l={:.0}",
                    theme.tokens.shape.small,
                    theme.tokens.shape.medium,
                    theme.tokens.shape.large
                )).color(theme.colors.on_surface))
                .child(Text::new(format!(
                    "elevacion tarjeta={} dialogo={}",
                    theme.tokens.elevation.card,
                    theme.tokens.elevation.dialog
                )).color(theme.colors.on_surface))
                .child(Text::new(format!(
                    "componente boton={:.0} tarjeta={:.0}",
                    theme.tokens.component.button_padding,
                    theme.tokens.component.card_padding
                )).color(theme.colors.on_surface))
                .child(Text::new(format!(
                    "entrada={:.0} tactil={:.0} avatar={:.0}",
                    theme.tokens.component.input_padding,
                    theme.tokens.component.touch_target,
                    theme.tokens.component.avatar_size
                )).color(theme.colors.on_surface)),
        ))
        .child(section(
            theme,
            "Override acotado",
            "Un tema derivado (acento propio) aplicado solo a esta fila; el resto conserva el tema vigente.",
            Column::new()
                .spacing(8)
                .child(theme.card(Text::new("Normal").color(theme.colors.on_surface).build()))
                .child(
                    crate::widgets::Card::new()
                        .themed(&theme.clone().with_accent(Color(120, 80, 200)))
                        .child(Text::new("Derivado").color(theme.colors.on_surface).build())
                        .build(),
                )
                .child(
                    Button::new("Derivado")
                        .themed(&theme.clone().with_accent(Color(120, 80, 200)))
                        .id(ButtonId(96)),
                ),
        ))
        .child(section(
            theme,
            "Estados de control",
            "Enabled, disabled, selected y focused resueltos desde el tema.",
            Column::new()
                .spacing(8)
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Button::new("Normal").id(ButtonId(97)))
                        .child(Button::new("Desactivado").enabled(false).id(ButtonId(98))),
                )
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Button::new("Seleccionado").selected(true).id(ButtonId(99)))
                        .child(
                            Button::new("Enfocado")
                                .state(crate::widgets::ControlState::default().focused(true))
                                .id(ButtonId(100)),
                        ),
                ),
        ))
        .child(section(
            theme,
            "Iconos (M07.2)",
            "Catálogo inicial sobre la grilla de 24 unidades; el color se resuelve del tema vigente.",
            Column::new()
                .spacing(8)
                .child({
                    let mut row = Row::new().spacing(8);
                    for glyph in IconGlyph::ALL.iter().take(10) {
                        row = row.child_ctx(ctx, Icon::new(*glyph));
                    }
                    row
                })
                .child({
                    let mut row = Row::new().spacing(8);
                    for glyph in IconGlyph::ALL.iter().skip(10) {
                        row = row.child_ctx(ctx, Icon::new(*glyph).size(32.0));
                    }
                    row
                }),
        ))
        .child(section(
            theme,
            "IconButton",
            "Identidad estable y etiqueta accesible obligatorias; estados del tema vigente.",
            Row::new()
                .spacing(8)
                .child_ctx(
                    ctx,
                    IconButton::new(ButtonId(101), IconGlyph::Search, "Buscar")
                        .tooltip("Buscar"),
                )
                .child_ctx(
                    ctx,
                    IconButton::new(ButtonId(102), IconGlyph::Settings, "Ajustes")
                        .enabled(false),
                )
                .child_ctx(
                    ctx,
                    IconButton::new(ButtonId(103), IconGlyph::Moon, "Oscuro")
                        .selected(true),
                ),
        ))
        .child(section(
            theme,
            "Superficies",
            "Tonos semánticos del tema y superficies anidadas.",
            Column::new()
                .spacing(8)
                .child(
                    Row::new()
                        .spacing(8)
                        .child_ctx(
                            ctx,
                            Surface::new()
                                .tone(SurfaceTone::PrimaryContainer)
                                .padding(8)
                                .child(Text::new("Primaria").color(theme.colors.on_primary_container)),
                        )
                        .child_ctx(
                            ctx,
                            Surface::new()
                                .tone(SurfaceTone::SecondaryContainer)
                                .padding(8)
                                .child(Text::new("Secundaria").color(theme.colors.on_secondary_container)),
                        ),
                )
                .child({
                    let inner = Surface::new()
                        .tone(SurfaceTone::TertiaryContainer)
                        .padding(8)
                        .child(Text::new("Anidada").color(theme.colors.on_tertiary_container))
                        .build_with_context(ctx);
                    Surface::new()
                        .tone(SurfaceTone::Elevated)
                        .padding(8)
                        .child(inner)
                        .build_with_context(ctx)
                }),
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
