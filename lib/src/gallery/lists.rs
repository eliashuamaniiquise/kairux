use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{
    Badge, BuildContext, Button, Checkbox, Column, CounterWidget, Row, Slider, Spacer,
    Text, VirtualList, VirtualListState, WidgetKey,
};
use crate::{ButtonId, ScrollId, View};

pub(super) fn build(
    app: &GalleryApp,
    theme: &MaterialTheme,
    ctx: &mut BuildContext,
) -> View {
    let ink = theme.colors.on_surface;
    let main_key = WidgetKey::new("gallery-lists", "main");
    let main = VirtualList::new(main_key.clone(), ScrollId(70))
        .item_count(app.list_count)
        .item_height(44)
        .height(240)
        .overscan(3)
        .item_builder(move |index, _ctx| {
            Row::new()
                .spacing(8)
                .cross_alignment(crate::CrossAxisAlignment::Center)
                .child(Text::new(format!("Elemento {index}")).color(ink))
                .child(Spacer::new())
                .child(Badge::count((index % 97) as u32))
                .build()
        })
        .build(ctx);
    let main_state = ctx.peek_state::<VirtualListState>(&main_key);
    let (main_window, main_offset) = match main_state {
        Some(state) => (state.last_window(), state.last_offset()),
        None => ((0, 0), 0),
    };

    let persist_key = WidgetKey::new("gallery-lists", "persist");
    let persist_ids = app.persist_ids.clone();
    let persist_ids_for_key = persist_ids.clone();
    let persist = VirtualList::new(persist_key.clone(), ScrollId(71))
        .item_count(persist_ids.len())
        .item_height(72)
        .height(240)
        .overscan(2)
        .retention(app.retention)
        .removed_item_keys(app.removed_keys.clone())
        .item_key(move |index| format!("item-{}", persist_ids_for_key[index]))
        .item_builder(move |index, ctx| {
            let id = persist_ids[index];
            Column::new()
                .spacing(2)
                .child(Text::new(format!("Dato {id}")).color(ink))
                .child(
                    CounterWidget::new(
                        WidgetKey::new(
                            "gallery-lists-persist",
                            format!("item-{id}"),
                        ),
                        ButtonId(500_000 + id as u64),
                    )
                    .build(ctx),
                )
                .build()
        })
        .build(ctx);
    let persist_state = ctx.peek_state::<VirtualListState>(&persist_key);
    let retained = persist_state.map(|s| s.retained_count()).unwrap_or(0);
    let persist_window = persist_state.map(|s| s.last_window()).unwrap_or((0, 0));

    let sliders = VirtualList::new(
        WidgetKey::new("gallery-lists", "sliders"),
        ScrollId(73),
    )
    .item_count(50)
    .item_height(52)
    .height(160)
    .overscan(2)
    .item_builder(move |index, ctx| {
        Slider::new(
            WidgetKey::new("gallery-lists-sliders", format!("item-{index}")),
            ButtonId(700_000 + index as u64),
        )
        .range(0.0, 100.0)
        .initial(((index * 37) % 101) as f32)
        .label(Text::new(format!("Nivel {index}")).color(ink))
        .build(ctx)
    })
    .build(ctx);

    let checks = VirtualList::new(
        WidgetKey::new("gallery-lists", "checks"),
        ScrollId(72),
    )
    .item_count(50)
    .item_height(36)
    .height(160)
    .overscan(2)
    .item_builder(|index, ctx| {
        Checkbox::new(
            WidgetKey::new("gallery-lists-checks", format!("item-{index}")),
            ButtonId(600_000 + index as u64),
        )
        .label(format!("Fila {index}"))
        .build(ctx)
    })
    .build(ctx);

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Cantidad de elementos",
            format!(
                "Lista principal: {} elementos · ventana construida {:?} · offset {}",
                app.list_count, main_window, main_offset
            ),
            Column::new()
                .spacing(8)
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Button::new("100").id(ButtonId(331)))
                        .child(Button::new("1 000").id(ButtonId(332)))
                        .child(Button::new("10 000").id(ButtonId(333)))
                        .child(Button::new("100 000").id(ButtonId(334))),
                )
                .child(main),
        ))
        .child(section(
            theme,
            "Persistencia por dato (contadores)",
            format!(
                "La identidad sigue al dato, no al índice. Retenidos: {retained} · ventana {:?} · política {:?}",
                persist_window, app.retention
            ),
            Column::new()
                .spacing(8)
                .child(
                    Row::new()
                        .spacing(8)
                        .child(Button::new("Insertar").id(ButtonId(351)))
                        .child(Button::new("Eliminar último").id(ButtonId(352)))
                        .child(Button::new("Reordenar").id(ButtonId(353))),
                )
                .child(persist),
        ))
        .child(section(
            theme,
            "Política de retención",
            "VisibleOnly libera al salir; KeepVisited retiene todo; Bounded(4) retiene lo visitado con LRU (máx. 4 fuera de ventana).",
            Row::new()
                .spacing(8)
                .child(Button::new("VisibleOnly").id(ButtonId(341)))
                .child(Button::new("KeepVisited").id(ButtonId(342)))
                .child(Button::new("Bounded(4)").id(ButtonId(343))),
        ))
        .child(section(
            theme,
            "Sliders por fila",
            "Captura de puntero dentro de filas virtuales: arrastra un thumb.",
            sliders,
        ))
        .child(section(
            theme,
            "Checkboxes por fila",
            "Cada fila visible es un Checkbox con estado local persistente.",
            checks,
        ))
        .build()
}
