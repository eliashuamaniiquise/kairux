use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{
    BuildContext, Column, ExpandableTile, ListTile, Signal, Slider, Text, VerticalScroll,
    WidgetKey,
};
use crate::{Button, ButtonId, ScrollId, SizedBox, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    let mut tiles = Column::new().spacing(4);
    for i in 1..=10 {
        tiles = tiles.child(
            ListTile::new()
                .title(Text::new(format!("Element {i}")).color(theme.colors.on_surface))
                .subtitle(
                    Text::new("Row inside the scroll region")
                        .color(theme.colors.on_surface_variant),
                ),
        );
    }
    // A real button inside the list (id 61): still clickable after scrolling.
    let with_button = tiles.child(
        ListTile::new()
            .id(ButtonId(61))
            .title(Text::new("Button inside the scroll").color(theme.colors.on_surface))
            .subtitle(
                Text::new("Drag the list: it must not activate by accident")
                    .color(theme.colors.on_surface_variant),
            ),
    );

    let long_lines =
        Column::new().spacing(4).children((1..=24).map(|i| {
            Text::new(format!("Scrollable line {i:02}")).color(theme.colors.on_surface)
        }));

    struct ArenaDemo {
        clicks: Signal<u32>,
    }
    let arena_clicks_signal = ctx
        .state::<ArenaDemo>(
            &WidgetKey::new("gallery-scrolling", "arena"),
            || ArenaDemo {
                clicks: Signal::new(0),
            },
        )
        .clicks
        .clone();
    let arena_clicks = ctx.observe(&arena_clicks_signal);

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "List with ListTile and button",
            "140-high region: scroll and tap the last row.",
            SizedBox::new()
                .height(140)
                .child(VerticalScroll::new(ScrollId(60)).child(with_button)),
        ))
        .child(section(
            theme,
            "Long content",
            "24 lines in 100 of height, clipped at the edges.",
            SizedBox::new()
                .height(100)
                .child(VerticalScroll::new(ScrollId(62)).child(long_lines)),
        ))
        .child(section(
            theme,
            "Nested scroll",
            "Inner 80 inside the outer: each drag scrolls the region where it started.",
            SizedBox::new().height(150).child(
                VerticalScroll::new(ScrollId(63)).child(
                    Column::new()
                        .spacing(6)
                        .child(Text::new("Outer 1").color(theme.colors.on_surface))
                        .child(SizedBox::new().height(80).child(
                            VerticalScroll::new(ScrollId(64)).child(
                                Column::new().spacing(4).children((1..=12).map(|i| {
                                    Text::new(format!("Inner {i:02}"))
                                        .color(theme.colors.on_surface)
                                })),
                            ),
                        ))
                        .child(Text::new("Outer 2").color(theme.colors.on_surface))
                        .child(Button::new("Button after the nested scroll").id(ButtonId(67))),
                ),
            ),
        ))
        .child(section(
            theme,
            "Gesture arena: tap, slider and scroll",
            "Tap the button to count a click. Drag vertically to scroll (the tap is cancelled); drag the slider horizontally to move it, vertically to scroll instead.",
            SizedBox::new().height(190).child(
                VerticalScroll::new(ScrollId(66)).child(
                    Column::new()
                        .spacing(8)
                        .child(Text::new(format!("Arena clicks: {arena_clicks}")).color(theme.colors.on_surface))
                        .child(
                            Button::new("Tap in scroll")
                                .callback(ctx, "arena-tap", move || {
                                    arena_clicks_signal.update(|n| *n += 1)
                                }),
                        )
                        .child(
                            Slider::new(
                                WidgetKey::new("gallery-scrolling", "arena-slider"),
                                ButtonId(68),
                            )
                            .range(0.0, 100.0)
                            .initial(40.0)
                            .build(ctx),
                        )
                        .children((1..=20).map(|i| {
                            Text::new(format!("Arena row {i:02}")).color(theme.colors.on_surface)
                        })),
                ),
            ),
        ))
        .child(section(
            theme,
            "Expandable inside scroll",
            "Scroll the screen and expand the panel: its content takes real layout space.",
            ExpandableTile::new(WidgetKey::new("gallery-scrolling", "exp"), ButtonId(232))
                .title(Text::new("Panel in scroll").color(theme.colors.on_surface))
                .content(Column::new().spacing(4).children((1..=6).map(|i| {
                    Text::new(format!("Expanded content {i}")).color(theme.colors.on_surface)
                })))
                .build(ctx),
        ))
        .build()
}
