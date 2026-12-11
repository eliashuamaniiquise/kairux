use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{AppBar, Avatar, Badge, BuildContext, Card, Chip, Column, Divider, Row, Text, component_gallery};
use crate::{Button, ButtonId, Color, View};

pub(super) fn build(
    app: &GalleryApp,
    theme: &MaterialTheme,
    ctx: &mut BuildContext,
) -> View {
    let _ = app;
    let sample = crate::widgets::RgbImage::new(
        &[218, 92, 67, 239, 171, 103, 68, 79, 153, 50, 149, 153],
        2,
        2,
    )
    .expect("muestra RGB de 2 × 2");
    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Imagen RGB",
            "Recorte redondeado con opacidad completa y al 50 %.",
            Row::new().spacing(8)
                .child(sample.cover(118, 48).build().rounded(10))
                .child(sample.cover(118, 48).opacity(128).build().rounded(10)),
        ))
        .child(section(
            theme,
            "Galería completa (8.4)",
            "La misma composición que en Android: AppBar, Card, ListTile, Divider, Chip, Badge, Avatar y progreso.",
            component_gallery(theme, ctx),
        ))
        .child(section(
            theme,
            "AppBar con acciones",
            "Leading y trailing reales: botón con identidad en trailing.",
            AppBar::new()
                .leading(Button::new("Menú").id(ButtonId(65)))
                .title(Text::new("Barra de la app").color(theme.colors.on_surface))
                .trailing(Badge::count(5))
                .height(44)
                .background(theme.colors.elevated)
                .padding(12)
                .build(),
        ))
        .child(section(
            theme,
            "Avatar de iniciales",
            "Tamaños 24, 40 y 56; sin imágenes.",
            Row::new()
                .spacing(10)
                .cross_alignment(crate::CrossAxisAlignment::Center)
                .child(Avatar::new("A").size(24).background(Color(30, 100, 220)))
                .child(Avatar::new("AB").size(40).background(Color(110, 110, 140)))
                .child(Avatar::new("XYZ").size(56).background(Color(200, 30, 30))),
        ))
        .child(section(
            theme,
            "Divider vertical y Card con borde",
            "Divider en una fila estirada y tarjeta con outline.",
            Row::new()
                .spacing(10)
                .stretch()
                .child(Text::new("izq").color(theme.colors.on_surface))
                .child(Divider::vertical().color(Color(200, 30, 30)).thickness(2))
                .child(Text::new("der").color(theme.colors.on_surface)),
        ))
        .child(section(
            theme,
            "Card con restricciones",
            "Ancho máximo 180 y borde visible.",
            Card::new()
                .child(Text::new("Tarjeta acotada").color(theme.colors.on_surface))
                .background(theme.colors.elevated)
                .outline(theme.colors.primary)
                .rounded(10)
                .padding(10)
                .elevation(1)
                .constraints(crate::BoxConstraints::max(180, 80)),
        ))
        .child(section(
            theme,
            "Chip con contenido",
            "Chip con texto y chip con contenido arbitrario.",
            Row::new()
                .spacing(8)
                .child(Chip::new("Etiqueta"))
                .child(Chip::new("").child(Badge::new("con badge"))),
        ))
        .build()
}
