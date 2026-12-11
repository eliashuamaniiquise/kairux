use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{BuildContext, Column, ExpandableTile, ListTile, Text, VerticalScroll, WidgetKey};
use crate::{Button, ButtonId, ScrollId, SizedBox, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    let mut tiles = Column::new().spacing(4);
    for i in 1..=10 {
        tiles = tiles.child(
            ListTile::new()
                .title(Text::new(format!("Elemento {i}")).color(theme.colors.on_surface))
                .subtitle(Text::new("Fila dentro de la región desplazable").color(theme.colors.on_surface_variant)),
        );
    }
    // Un botón real dentro de la lista (id 61): tras desplazar, sigue siendo clicable.
    let with_button = tiles.child(
        ListTile::new()
            .id(ButtonId(61))
            .title(Text::new("Botón dentro del scroll").color(theme.colors.on_surface))
            .subtitle(Text::new("Arrastra la lista: no debe activarse por accidente").color(theme.colors.on_surface_variant)),
    );

    let long_lines = Column::new().spacing(4).children(
        (1..=24).map(|i| Text::new(format!("Línea desplazable {i:02}")).color(theme.colors.on_surface)),
    );

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Lista con ListTile y botón",
            "Región de 140 de alto: desplaza y toca la última fila.",
            SizedBox::new()
                .height(140)
                .child(VerticalScroll::new(ScrollId(60)).child(with_button)),
        ))
        .child(section(
            theme,
            "Contenido largo",
            "24 líneas en 100 de alto, con clipping en los bordes.",
            SizedBox::new()
                .height(100)
                .child(VerticalScroll::new(ScrollId(62)).child(long_lines)),
        ))
        .child(section(
            theme,
            "Scroll anidado",
            "Interior de 80 dentro del exterior: cada arrastre desplaza la región donde empezó.",
            SizedBox::new()
                .height(150)
                .child(
                    VerticalScroll::new(ScrollId(63)).child(
                        Column::new()
                            .spacing(6)
                            .child(Text::new("Exterior 1").color(theme.colors.on_surface))
                            .child(
                                SizedBox::new()
                                    .height(80)
                                    .child(
                                        VerticalScroll::new(ScrollId(64)).child(
                                            Column::new().spacing(4).children(
                                                (1..=12).map(|i| {
                                                    Text::new(format!("Interior {i:02}"))
                                                        .color(theme.colors.on_surface)
                                                }),
                                            ),
                                        ),
                                    ),
                            )
                            .child(Text::new("Exterior 2").color(theme.colors.on_surface))
                            .child(Button::new("Botón tras el scroll anidado").id(ButtonId(67))),
                    ),
                ),
        ))
        .child(section(
            theme,
            "Expandible dentro de scroll",
            "Desplaza la pantalla y expande el panel: su contenido ocupa layout real.",
            ExpandableTile::new(WidgetKey::new("gallery-scrolling", "exp"), ButtonId(232))
                .title(Text::new("Panel en scroll").color(theme.colors.on_surface))
                .content(
                    Column::new()
                        .spacing(4)
                        .children((1..=6).map(|i| {
                            Text::new(format!("Contenido expandido {i}"))
                                .color(theme.colors.on_surface)
                        })),
                )
                .build(ctx),
        ))
        .build()
}
