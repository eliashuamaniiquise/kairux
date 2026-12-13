use super::GalleryApp;
use super::{responsive_row, section};
use crate::material::MaterialTheme;
use crate::widgets::{
    BuildContext, Button, Column, Focusable, Row, Text, TextField, TextFieldState, VirtualList,
    WidgetKey,
};
use crate::{ButtonId, ScrollId, View};

fn button_for(name: &str) -> ButtonId {
    match name {
        "a" => ButtonId(411),
        "b" => ButtonId(412),
        _ => ButtonId(413),
    }
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let ink = theme.colors.on_surface;

    // Destinos principales (orden vivo en app.focus_order).
    let mut boxes = Column::new().spacing(8);
    for key in &app.focus_order {
        boxes = boxes.child(
            Focusable::new(key.clone())
                .button_id(button_for(key.name()))
                .padding(10)
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Text::new(format!("Destino {}", key.name())).color(ink))
                        .child(Button::new("Tocar").id(button_for(key.name()))),
                )
                .build(ctx),
        );
    }
    let disabled = Focusable::new(WidgetKey::new("focus", "off"))
        .enabled(false)
        .padding(10)
        .child(Text::new("Deshabilitado").color(theme.colors.on_surface_variant))
        .build(ctx);

    let virtual_rows = VirtualList::new(WidgetKey::new("gallery-focus", "list"), ScrollId(80))
        .item_count(50)
        .item_height(40)
        .height(160)
        .overscan(2)
        .item_builder(move |index, ctx| {
            Focusable::new(WidgetKey::new(
                "gallery-focus-rows",
                format!("item-{index}"),
            ))
            .button_id(ButtonId(700_000 + index as u64))
            .padding(6)
            .child(
                Row::new()
                    .spacing(8)
                    .child(Text::new(format!("Fila {index}")).color(ink))
                    .child(Button::new("Tocar").id(ButtonId(700_000 + index as u64))),
            )
            .build(ctx)
        })
        .build(ctx);

    let focused_text = match ctx.focused_widget() {
        Some(key) => format!("{}:{}", key.scope(), key.name()),
        None => "ninguno".to_string(),
    };
    let destinations = ctx.focus_destination_count();
    let (window_focused, last, _lifecycle, _invalidation) = {
        let d = ctx.diagnostics();
        (
            d.window_focused,
            format!(
                "{} -> {}",
                d.last_focus_from.as_deref().unwrap_or("-"),
                d.last_focus_to.as_deref().unwrap_or("-")
            ),
            d.lifecycle.clone(),
            d.pending_invalidation.clone(),
        )
    };

    let field_a_key = WidgetKey::new("focus", "field-a");
    let field_a = TextField::new(field_a_key.clone(), ButtonId(901))
        .initial("Hola, Kairux")
        .placeholder("Escribe aquí")
        .build(ctx);
    ctx.bind_button(
        ButtonId(911),
        field_a_key.clone(),
        |s: &mut TextFieldState| {
            s.note_action("insertar á (botón)");
            s.controller_mut().insert_text("á")
        },
    );
    ctx.bind_button(
        ButtonId(912),
        field_a_key.clone(),
        |s: &mut TextFieldState| {
            s.note_action("borrar atrás (botón)");
            s.controller_mut().delete_backward()
        },
    );
    ctx.bind_button(
        ButtonId(913),
        field_a_key.clone(),
        |s: &mut TextFieldState| {
            s.note_action("seleccionar todo (botón)");
            s.controller_mut().select_all()
        },
    );
    // Diagnóstico en vivo del campo A (valores del estado real,
    // leídos tras construirlo en esta misma pasada).
    let (field_a_diag, ime_diag) = {
        // peek_state: el campo ya reclamó su estado al construirse.
        let s = ctx.peek_state::<TextFieldState>(&field_a_key);
        let (text, ime) = match s {
            Some(s) => {
                let c = s.controller();
                let composing = c.composing_range();
                let comp_text = match composing.clone() {
                    Some(r) => format!(
                        "{}..{} ({})",
                        r.start,
                        r.end,
                        c.composing_text().unwrap_or("")
                    ),
                    None => "ninguna".to_string(),
                };
                let sel_utf16 = c.selection_utf16();
                (
                    format!(
                        "Cursor UTF-8: {} · Selección: {}..{} · UTF-16: {}..{} · Escalares: {} · Último: {}",
                        c.cursor(),
                        c.selection().start(),
                        c.selection().end(),
                        sel_utf16.0,
                        sel_utf16.1,
                        crate::editing::scalar_count(c.text()),
                        s.last_action().unwrap_or("—")
                    ),
                    format!("Composición: {} · len_utf16: {}", comp_text, c.len_utf16()),
                )
            }
            None => ("Cursor UTF-8: —".to_string(), "Composición: —".to_string()),
        };
        (
            Text::new(text)
                .color(theme.colors.on_surface_variant)
                .wrap(crate::TextWrap::Word),
            Text::new(ime)
                .color(theme.colors.on_surface_variant)
                .wrap(crate::TextWrap::Word),
        )
    };
    #[cfg(target_os = "linux")]
    let keyboard_support = "Teclado físico: X11/XIM activo en esta sesión Linux";
    #[cfg(not(target_os = "linux"))]
    let keyboard_support =
        "Teclado físico: sin entrada nativa en esta plataforma (usa los botones)";
    let keyboard_support = Text::new(keyboard_support)
        .color(theme.colors.on_surface_variant)
        .wrap(crate::TextWrap::Word);

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Tres destinos enfocables",
            "Toca el botón de un destino para darle el foco (borde/fondo). Reordenar no transfiere el foco: sigue a la clave.",
            Column::new().spacing(8).child(boxes).child(disabled),
        ))
        .child(section(
            theme,
            "Controles de foco",
            "Siguiente/Anterior recorren en orden de registro sin circular; Limpiar libera.",
            responsive_row(
                ctx,
                vec![
                    Button::new("Siguiente").id(ButtonId(401)).build(),
                    Button::new("Anterior").id(ButtonId(402)).build(),
                    Button::new("Limpiar").id(ButtonId(403)).build(),
                ],
            ),
        ))
        .child(section(
            theme,
            "Reordenar, eliminar y restaurar",
            "Eliminar A con el foco en A lo libera (sin transferir). Restaurar lo reinicializa sin foco.",
            responsive_row(
                ctx,
                vec![
                    Button::new("Reordenar").id(ButtonId(404)).build(),
                    Button::new("Eliminar A").id(ButtonId(405)).build(),
                    Button::new("Restaurar A").id(ButtonId(406)).build(),
                ],
            ),
        ))
        .child(section(
            theme,
            "Foco dentro de VirtualList",
            "Enfoca una fila, desplázala fuera de la ventana construida: el foco lógico se libera al reconstruir.",
            virtual_rows,
        ))
        .child(section(
            theme,
            "Text Editing Controller",
            "Dos editores independientes con estado local; los botones son una entrada (el teclado físico escribe en los TextField de abajo).",
            Column::new()
                .spacing(12)
                .child(
                    Focusable::new(WidgetKey::new("focus", "editor-a"))
                        .button_id(ButtonId(801))
                        .padding(8)
                        .child(editor_demo(theme, ctx, WidgetKey::new("editors", "a"), 801, "Hola"))
                        .build(ctx),
                )
                .child(editor_demo(theme, ctx, WidgetKey::new("editors", "b"), 821, "Ábaco")),
        ))
        .child(section(
            theme,
            "TextField",
            "Campo real: toca para enfocar y posicionar el cursor; en Linux escribe con el teclado (Tab/Shift+Tab recorren, Escape libera el foco). Los botones validan el controlador sin teclado.",
            Column::new()
                .spacing(8)
                .child(
                    Column::new()
                        .spacing(6)
                        .child(field_a)
                        .child(
                            Row::new()
                                .spacing(8)
                                .child(
                                    Button::new("Insertar á").id(ButtonId(911)),
                                )
                                .child(
                                    Button::new("Borrar atrás").id(ButtonId(912)),
                                )
                                .child(
                                    Button::new("Seleccionar todo").id(ButtonId(913)),
                                ),
                        )
                        .child(field_a_diag)
                        .child(ime_diag)
                        .child(keyboard_support),
                )
                .child(
                    TextField::new(WidgetKey::new("focus", "field-b"), ButtonId(902))
                        .placeholder("Campo vacío con placeholder")
                        .build(ctx),
                )
                .child(
                    TextField::new(WidgetKey::new("focus", "field-accents"), ButtonId(906))
                        .initial("Canción: áéíóú ñ")
                        .placeholder("Escribe con acentos")
                        .build(ctx),
                )
                .child(
                    TextField::new(WidgetKey::new("focus", "field-off"), ButtonId(903))
                        .initial("Deshabilitado")
                        .enabled(false)
                        .build(ctx),
                )
                .child(
                    TextField::new(WidgetKey::new("focus", "field-ro"), ButtonId(904))
                        .initial("Solo lectura")
                        .readonly(true)
                        .build(ctx),
                )
                .child(
                    crate::widgets::SizedBox::new()
                        .width(260)
                        .child(
                            TextField::new(
                                WidgetKey::new("focus", "field-long"),
                                ButtonId(905),
                            )
                            .initial("Un texto largo que debe desplazarse horizontalmente al editarlo")
                            .build(ctx),
                        ),
                ),
        ))
        .child(section(
            theme,
            "TextField en VirtualList",
            "Cada fila visible es un campo editable con identidad propia.",
            VirtualList::new(WidgetKey::new("gallery-focus", "fields"), ScrollId(81))
                .item_count(20)
                .item_height(40)
                .height(160)
                .overscan(2)
                .item_builder(|index, ctx| {
                    TextField::new(
                        WidgetKey::new("gallery-focus-fields", format!("item-{index}")),
                        ButtonId(950 + index as u64),
                    )
                    .initial(format!("Fila {index}"))
                    .build(ctx)
                })
                .build(ctx),
        ))
        .child(section(
            theme,
            "Diagnóstico de foco",
            "Valores reales del Focus Manager en esta construcción.",
            Column::new()
                .spacing(4)
                .child(Text::new(format!("Enfocado: {focused_text}")).color(ink))
                .child(Text::new(format!("Destinos registrados: {destinations}")).color(ink))
                .child(Text::new(format!("Última transición: {last}")).color(ink))
                .child(Text::new(format!(
                    "Foco de ventana: {}",
                    if window_focused { "sí" } else { "no" }
                )).color(ink)),
        ))
        .build()
}

fn editor_demo(
    theme: &MaterialTheme,
    ctx: &mut BuildContext,
    key: WidgetKey,
    base: u64,
    initial: &str,
) -> View {
    use crate::editing::{TextEditingController, scalar_count, utf16_len};
    let (shown, stats) = {
        let c = ctx.state::<TextEditingController>(&key, || {
            TextEditingController::with_text(initial.to_string())
        });
        let shown = if c.is_empty() {
            "(vacío)".to_string()
        } else {
            c.text().to_string()
        };
        let stats = format!(
            "bytes={} escalares={} utf16={} cursor={} sel={}..{}",
            c.len_bytes(),
            scalar_count(c.text()),
            utf16_len(c.text()),
            c.cursor(),
            c.selection().start(),
            c.selection().end()
        );
        (shown, stats)
    };
    let id = |offset: u64| ButtonId(base + offset);
    let bind = |ctx: &mut BuildContext, offset: u64, op: fn(&mut TextEditingController) -> bool| {
        ctx.bind_button(id(offset), key.clone(), op);
    };
    bind(ctx, 0, |c| c.insert_text("ñ"));
    bind(ctx, 1, |c| c.insert_text("á"));
    bind(ctx, 2, |c| c.move_left());
    bind(ctx, 3, |c| c.move_right());
    bind(ctx, 4, |c| c.move_start());
    bind(ctx, 5, |c| c.move_end());
    bind(ctx, 6, |c| c.select_all());
    bind(ctx, 7, |c| c.delete_backward());
    bind(ctx, 8, |c| c.delete_forward());
    bind(ctx, 9, |c| c.clear());
    bind(ctx, 10, |c| c.replace_selection("XX"));

    Column::new()
        .spacing(6)
        .child(Text::new(shown).color(theme.colors.on_surface))
        .child(
            Text::new(stats)
                .style(theme.typography.supporting)
                .color(theme.colors.on_surface_variant),
        )
        .child(responsive_row(
            ctx,
            vec![
                Button::new("Insertar ñ").id(id(0)).build(),
                Button::new("Insertar á").id(id(1)).build(),
                Button::new("<").id(id(2)).build(),
                Button::new(">").id(id(3)).build(),
                Button::new("Inicio").id(id(4)).build(),
                Button::new("Fin").id(id(5)).build(),
            ],
        ))
        .child(responsive_row(
            ctx,
            vec![
                Button::new("Seleccionar todo").id(id(6)).build(),
                Button::new("Borrar atrás").id(id(7)).build(),
                Button::new("Borrar adelante").id(id(8)).build(),
                Button::new("Limpiar").id(id(9)).build(),
                Button::new("Sustituir sel.").id(id(10)).build(),
            ],
        ))
        .build()
}
