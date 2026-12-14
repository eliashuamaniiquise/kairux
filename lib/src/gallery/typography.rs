use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::Text;
use crate::{Color, Column, FontStyle, FontWeight, FontWidth, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme) -> View {
    let _ = app;
    let on_surface = theme.colors.on_surface;
    let styled = |label: &str, text: &str, style: crate::TextStyle, color: Color| {
        Column::new().spacing(2).child(
            Text::new(format!("{label}: {text}"))
                .style(style)
                .color(color),
        )
    };

    let mut roles = Column::new().spacing(8);
    for (name, style) in [
        ("display", theme.typography.display),
        ("headline", theme.typography.headline),
        ("title", theme.typography.title),
        ("body", theme.typography.body),
        ("label", theme.typography.label),
        ("supporting", theme.typography.supporting),
    ] {
        let sample = if name == "display" || name == "headline" {
            "Kairux"
        } else {
            "Roles de MaterialTheme"
        };
        roles = roles.child(styled(name, sample, style, on_surface));
    }

    let mut weights = Column::new().spacing(4);
    for (name, weight) in [
        ("Thin 100", FontWeight::Thin),
        ("ExtraLight 200", FontWeight::ExtraLight),
        ("Light 300", FontWeight::Light),
        ("Regular 400", FontWeight::Regular),
        ("Medium 500", FontWeight::Medium),
        ("SemiBold 600", FontWeight::SemiBold),
        ("Bold 700", FontWeight::Bold),
        ("ExtraBold 800", FontWeight::ExtraBold),
        ("Black 900", FontWeight::Black),
    ] {
        weights = weights.child(
            Text::new(format!("{name} — Tipografía"))
                .size(20.0)
                .weight(weight)
                .color(on_surface),
        );
    }

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Roles MaterialTheme",
            "Seis roles tipográficos del esquema.",
            roles,
        ))
        .child(section(
            theme,
            "Tamaños",
            "Tamaño en píxeles lógicos vía Text::size.",
            Column::new()
                .spacing(4)
                .child(Text::new("12 px").size(12.0).color(on_surface))
                .child(Text::new("14 px").size(14.0).color(on_surface))
                .child(Text::new("20 px").size(20.0).color(on_surface))
                .child(Text::new("32 px").size(32.0).color(on_surface))
                .child(Text::new("44 px").size(44.0).color(on_surface)),
        ))
        .child(section(
            theme,
            "Pesos (FontWeight)",
            "Roboto integrada: el motor elige la fuente más cercana al peso pedido.",
            weights,
        ))
        .child(section(
            theme,
            "Estilo y anchura",
            "FontStyle y FontWidth reales del motor tipográfico.",
            Column::new()
                .spacing(4)
                .child(
                    Text::new("Normal")
                        .font_style(FontStyle::Normal)
                        .color(on_surface),
                )
                .child(
                    Text::new("Italic")
                        .font_style(FontStyle::Italic)
                        .color(on_surface),
                )
                .child(
                    Text::new("Oblique")
                        .font_style(FontStyle::Oblique)
                        .color(on_surface),
                )
                .child(
                    Text::new("Condensed")
                        .font_width(FontWidth::Condensed)
                        .color(on_surface),
                )
                .child(
                    Text::new("SemiCondensed")
                        .font_width(FontWidth::SemiCondensed)
                        .color(on_surface),
                )
                .child(
                    Text::new("Normal width")
                        .font_width(FontWidth::Normal)
                        .color(on_surface),
                ),
        ))
        .child(section(
            theme,
            "Espaciado e interlineado",
            "Letter spacing e interlineado multilínea.",
            Column::new()
                .spacing(6)
                .child(
                    Text::new("Sin espaciado")
                        .letter_spacing(0.0)
                        .color(on_surface),
                )
                .child(
                    Text::new("Espaciado 2")
                        .letter_spacing(2.0)
                        .color(on_surface),
                )
                .child(
                    Text::new("Espaciado 6")
                        .letter_spacing(6.0)
                        .color(on_surface),
                )
                .child(
                    Text::new("Línea uno\nLínea dos\nLínea tres")
                        .line_height(2.0)
                        .color(on_surface),
                ),
        ))
        .child(section(
            theme,
            "Color y familia",
            "Color libre por texto; Roboto es la familia integrada.",
            Column::new()
                .spacing(4)
                .child(Text::new("Primario").color(theme.colors.primary))
                .child(Text::new("secundario").color(theme.colors.secondary_container))
                .child(Text::new("terciario").color(theme.colors.tertiary_container))
                .child(Text::new("Roboto (única integrada)").color(on_surface)),
        ))
        .child(section(
            theme,
            "Caracteres soportados",
            "Acentos, signos y dígitos reales de Roboto (sin emojis ni shaping avanzado).",
            Text::new("ÁÉÍÓÚ áéíóú ñ ¡Hola! ¿Qué tal? 0123456789 +-=()").color(on_surface),
        ))
        .child(section(
            theme,
            "Unicode (M06.5)",
            "UAX #29 grapheme clusters (Unicode 15.0), GSUB liga subset, and cross-font fallback to .notdef where the font lacks a glyph.",
            Column::new()
                .spacing(4)
                .child(
                    Text::new("Combining: e\u{301} o\u{308} a\u{301} n\u{303}")
                        .color(on_surface),
                )
                .child(
                    Text::new("Emoji ZWJ sequence: 👨‍👩‍👧 (tofu where unsupported)")
                        .color(on_surface),
                )
                .child(
                    Text::new("Ligature: office file flow")
                        .color(on_surface),
                )
                .child(
                    Text::new("Fallback probe: OK ✓ done")
                        .color(on_surface),
                )
                .child(
                    Text::new(
                        "A well-known multiline paragraph that wraps at spaces and after hyphens while keeping closing punctuation attached to its word, even across several lines of narrow text.",
                    )
                    .color(on_surface),
                ),
        ))
        .build()
}
