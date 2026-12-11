use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{Align, Center, Container, Padding, Text};
use crate::{
    BoxConstraints, Color, Column, ConstrainedBox, CrossAxisAlignment, Expanded,
    HorizontalAlignment, MainAxisAlignment, Row, SizedBox, Spacer, VerticalAlignment, View,
};

const RED: Color = Color(200, 30, 30);
const GREEN: Color = Color(30, 200, 30);
const BLUE: Color = Color(30, 30, 220);
const TRACK: Color = Color(120, 130, 160);
const INK: Color = Color(255, 255, 255);

fn bx(color: Color, w: usize, h: usize) -> View {
    SizedBox::new().size(w, h).background(color).build()
}

fn main_row(alignment: MainAxisAlignment) -> View {
    SizedBox::new()
        .width(280)
        .height(18)
        .background(TRACK)
        .child(
            Row::new()
                .main_alignment(alignment)
                .child(bx(RED, 14, 10))
                .child(bx(GREEN, 14, 10))
                .child(bx(BLUE, 14, 10)),
        )
        .build()
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme) -> View {
    let _ = app;
    let ink = theme.colors.on_surface;

    let column_row = Column::new()
        .spacing(6)
        .child(
            Column::new()
                .spacing(2)
                .child(bx(RED, 30, 8))
                .child(bx(GREEN, 20, 8)),
        )
        .child(
            Row::new()
                .spacing(2)
                .child(bx(BLUE, 8, 14))
                .child(bx(RED, 8, 20)),
        )
        .build();

    let container_padding = Row::new()
        .spacing(8)
        .child(
            Container::new()
                .child(Text::new("Container").color(INK))
                .background(BLUE)
                .padding(6),
        )
        .child(
            Padding::new(6)
                .child(Text::new("Padding").color(ink))
                .background(GREEN),
        )
        .build();

    let align_grid = Column::new()
        .spacing(6)
        .child(
            SizedBox::new()
                .size(150, 48)
                .background(TRACK)
                .child(Center::new(bx(RED, 16, 16))),
        )
        .child(
            Row::new()
                .spacing(6)
                .child(
                    SizedBox::new()
                        .size(56, 40)
                        .background(TRACK)
                        .child(
                            Align::new(bx(RED, 12, 12))
                                .horizontal(HorizontalAlignment::Start)
                                .vertical(VerticalAlignment::Start),
                        ),
                )
                .child(
                    SizedBox::new()
                        .size(56, 40)
                        .background(TRACK)
                        .child(
                            Align::new(bx(GREEN, 12, 12))
                                .horizontal(HorizontalAlignment::Center)
                                .vertical(VerticalAlignment::Center),
                        ),
                )
                .child(
                    SizedBox::new()
                        .size(56, 40)
                        .background(TRACK)
                        .child(
                            Align::new(bx(BLUE, 12, 12))
                                .horizontal(HorizontalAlignment::End)
                                .vertical(VerticalAlignment::End),
                        ),
                ),
        )
        .build();

    let sizes = Row::new()
        .spacing(8)
        .child(
            Column::new()
                .spacing(6)
                .child(SizedBox::new().size(70, 22).background(RED))
                .child(
                    ConstrainedBox::new(BoxConstraints::new(50, None, 16, None))
                        .child(bx(GREEN, 8, 8))
                        .background(GREEN),
                )
                .child(
                    ConstrainedBox::new(BoxConstraints::max(34, 12))
                        .child(bx(BLUE, 80, 20))
                        .background(BLUE),
                ),
        )
        .build();

    let flex_demo = Column::new()
        .spacing(6)
        .stretch()
        .child(
            Row::new()
                .child(Text::new("izq").color(ink))
                .child(Spacer::new())
                .child(Text::new("der").color(ink)),
        )
        .child(
            Row::new()
                .child(Expanded::new(bx(RED, 0, 12)))
                .child(Expanded::new(bx(GREEN, 0, 12)).flex(2))
                .child(Expanded::new(bx(BLUE, 0, 12)).flex(3)),
        )
        .build();

    let main_alignments = Column::new()
        .spacing(6)
        .child(Text::new("Start").color(ink))
        .child(main_row(MainAxisAlignment::Start))
        .child(Text::new("Center").color(ink))
        .child(main_row(MainAxisAlignment::Center))
        .child(Text::new("End").color(ink))
        .child(main_row(MainAxisAlignment::End))
        .child(Text::new("SpaceBetween").color(ink))
        .child(main_row(MainAxisAlignment::SpaceBetween))
        .child(Text::new("SpaceAround").color(ink))
        .child(main_row(MainAxisAlignment::SpaceAround))
        .child(Text::new("SpaceEvenly").color(ink))
        .child(main_row(MainAxisAlignment::SpaceEvenly))
        .build();

    let cross_cell = |child: View| {
        SizedBox::new()
            .size(60, 16)
            .background(TRACK)
            .child(child)
    };
    let cross_alignments = Row::new()
        .spacing(10)
        .child(cross_cell(
            Column::new()
                .cross_alignment(CrossAxisAlignment::Start)
                .child(bx(RED, 12, 10))
                .build(),
        ))
        .child(cross_cell(
            Column::new()
                .cross_alignment(CrossAxisAlignment::Center)
                .child(bx(GREEN, 12, 10))
                .build(),
        ))
        .child(cross_cell(
            Column::new()
                .cross_alignment(CrossAxisAlignment::End)
                .child(bx(BLUE, 12, 10))
                .build(),
        ))
        .child(
            SizedBox::new()
                .width(60)
                .background(TRACK)
                .child(Column::new().stretch().child(bx(RED, 12, 10))),
        )
        .build();

    let overflow = SizedBox::new()
        .size(90, 26)
        .background(TRACK)
        .child(
            Column::new()
                .child(bx(RED, 40, 14))
                .child(bx(GREEN, 40, 14))
                .child(bx(BLUE, 40, 14)),
        )
        .build();

    let nested = ConstrainedBox::new(BoxConstraints::max(150, 60))
        .child(
            Column::new()
                .spacing(4)
                .child(
                    Row::new()
                        .spacing(4)
                        .child(bx(RED, 16, 12))
                        .child(Expanded::new(bx(GREEN, 0, 12))),
                )
                .child(Text::new("anidado").color(ink)),
        )
        .background(BLUE)
        .padding(6)
        .build();

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Column y Row",
            "Pilas vertical y horizontal con gap.",
            column_row,
        ))
        .child(section(
            theme,
            "Container y Padding",
            "Un hijo con fondo, u inset uniforme.",
            container_padding,
        ))
        .child(section(
            theme,
            "Center y Align",
            "Centrado y alineación dentro de cajas asignadas.",
            align_grid,
        ))
        .child(section(
            theme,
            "SizedBox y ConstrainedBox",
            "Tamaños exactos, mínimos y máximos.",
            sizes,
        ))
        .child(section(
            theme,
            "Spacer y Expanded (flex)",
            "Pesos 1:2:3; el residuo va al último flexible.",
            flex_demo,
        ))
        .child(section(
            theme,
            "MainAxisAlignment",
            "Seis distribuciones a lo largo del eje principal.",
            main_alignments,
        ))
        .child(section(
            theme,
            "CrossAxisAlignment",
            "Posición transversal: Start, Center, End y Stretch.",
            cross_alignments,
        ))
        .child(section(
            theme,
            "Overflow y clipping",
            "Contenido mayor que la caja: se recorta a sus límites.",
            overflow,
        ))
        .child(section(
            theme,
            "Composición anidada",
            "Fila flexible dentro de caja con restricciones.",
            nested,
        ))
        .build()
}
