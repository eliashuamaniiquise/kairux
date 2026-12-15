//! Phase 07B gallery screen: declarative styles, variants,
//! visual states, control templates and theme context.
//! Buttons 700..=739 belong to this screen.

use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{
    Avatar, Badge, Button, ButtonParts, Card, Checkbox, Column, ComponentStyle, ComponentVariant,
    ControlState, Expanded, ListTile, ListTileParts, ResolvedStyle, Row, StackedButtonTemplate,
    Switch, Text, TextField, ToggleParts, WidgetKey,
};
use crate::{ButtonId, Color, SizedBox, View};

fn variant_button(theme: &MaterialTheme, id: u64, label: &str, variant: ComponentVariant) -> View {
    Button::new(label)
        .id(ButtonId(id))
        .variant_with_theme(theme, variant)
        .build()
}

pub(super) fn build(
    app: &GalleryApp,
    theme: &MaterialTheme,
    ctx: &mut crate::widgets::BuildContext,
) -> View {
    let _ = app;
    // Installed root theme for ctx-based controls (the
    // gallery may be showing its dark variant).
    ctx.set_theme(theme.clone());
    let derived_demo = ctx.with_derived_theme(
        |theme| {
            theme.colors.primary = Color(214, 48, 49);
            theme.tokens.shape.medium = 2.0;
        },
        |ctx| {
            Card::new()
                .themed(ctx.theme())
                .child(
                    Button::new("Button with derived theme")
                        .id(ButtonId(737))
                        .variant_with_theme(ctx.theme(), ComponentVariant::Primary),
                )
                .build()
        },
    );

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Variants",
            "Primary, Secondary, Ghost, and Danger resolved from theme roles and tokens.",
            Column::new()
                .spacing(8)
                .child(variant_button(theme, 700, "Primary", ComponentVariant::Primary))
                .child(variant_button(theme, 701, "Secondary", ComponentVariant::Secondary))
                .child(variant_button(theme, 702, "Ghost", ComponentVariant::Ghost))
                .child(variant_button(theme, 703, "Danger", ComponentVariant::Danger)),
        ))
        .child(section(
            theme,
            "Visual states",
            "Selected, focused, pressed, hover (simulated), and disabled: disabled does not respond.",
            Column::new()
                .spacing(8)
                .child(
                    Button::new("Selected")
                        .id(ButtonId(710))
                        .variant_with_theme(theme, ComponentVariant::Secondary)
                        .state(ControlState::new().selected(true)),
                )
                .child(
                    Button::new("Focused")
                        .id(ButtonId(711))
                        .variant_with_theme(theme, ComponentVariant::Primary)
                        .state(ControlState::new().focused(true)),
                )
                .child(
                    Button::new("Pressed / Hover")
                        .id(ButtonId(712))
                        .variant_with_theme(theme, ComponentVariant::Primary)
                        .state(ControlState::new().pressed(true).hovered(true)),
                )
                .child(
                    Button::new("Disabled")
                        .id(ButtonId(713))
                        .variant_with_theme(theme, ComponentVariant::Primary)
                        .enabled(false),
                ),
        ))
        .child(section(
            theme,
            "Precedence",
            "Component style (orange, radius 2) below the variant; direct modifiers win (teal, padding 20).",
            Button::new("Explicit wins")
                .id(ButtonId(720))
                .variant_with_theme(theme, ComponentVariant::Primary)
                .control_style(
                    ComponentStyle::new()
                        .background(Color(240, 120, 40))
                        .radius(2),
                )
                .background(Color(24, 120, 110))
                .padding(20),
        ))
        .child(section(
            theme,
            "Button templates",
            "Same behavior, different structure: stacked with avatar and badge, plus a custom closure.",
            Column::new()
                .spacing(8)
                .child(
                    Button::new("Stacked")
                        .id(ButtonId(730))
                        .variant_with_theme(theme, ComponentVariant::Secondary)
                        .leading(Avatar::new("A").size(28))
                        .trailing(Badge::count(3))
                        .template(StackedButtonTemplate),
                )
                .child(
                    Button::new("Custom closure")
                        .id(ButtonId(731))
                        .variant_with_theme(theme, ComponentVariant::Ghost)
                        .trailing(Text::new("»").color(theme.colors.primary))
                        .template(|parts: ButtonParts, _style: &ResolvedStyle| {
                            let mut column = Column::new().spacing(2);
                            if let Some(leading) = parts.leading {
                                column = column.child(leading);
                            }
                            column = column.child(parts.label);
                            if let Some(trailing) = parts.trailing {
                                column = column.child(
                                    Row::new()
                                        .spacing(4)
                                        .child(SizedBox::new().size(24, 2).background(Color(120, 120, 120)))
                                        .child(trailing),
                                );
                            }
                            column.build()
                        }),
                ),
        ))
        .child(section(
            theme,
            "Card and list templates",
            "The card adds a side bar; the row moves trailing below the subtitle. Click still works.",
            Column::new()
                .spacing(8)
                .child(
                    Card::new()
                        .themed(theme)
                        .child(Text::new("Card with template").color(theme.colors.on_surface))
                        .template(|child: View, _style: &ResolvedStyle| {
                            Row::new()
                                .spacing(8)
                                .child(SizedBox::new().size(6, 28).background(Color(88, 101, 242)))
                                .child(Expanded::new(child))
                                .build()
                        }),
                )
                .child(
                    ListTile::new()
                        .id(ButtonId(733))
                        .themed(theme)
                        .leading(Avatar::new("L").size(32))
                        .title(Text::new("Row with template").color(theme.colors.on_surface))
                        .subtitle(Text::new("Trailing moves below the subtitle").color(theme.colors.on_surface_variant))
                        .trailing(Badge::count(7))
                        .template(|parts: ListTileParts, _style: &ResolvedStyle| {
                            let mut column = Column::new().spacing(4);
                            if let Some(title) = parts.title {
                                column = column.child(title);
                            }
                            if let Some(subtitle) = parts.subtitle {
                                column = column.child(subtitle);
                            }
                            let mut bottom = Row::new().spacing(8);
                            if let Some(leading) = parts.leading {
                                bottom = bottom.child(leading);
                            }
                            if let Some(trailing) = parts.trailing {
                                bottom = bottom.child(trailing);
                            }
                            column.child(bottom.build()).build()
                        }),
                ),
        ))
        .child(section(
            theme,
            "Themed Checkbox, Switch, and TextField",
            "With .themed() they read the context theme; the checkbox template puts the label below.",
            Column::new()
                .spacing(10)
                .child(
                    Checkbox::new(WidgetKey::new("gallery-styles", "check"), ButtonId(734))
                        .label("I accept the terms")
                        .themed()
                        .template(|parts: ToggleParts, _style: &ResolvedStyle| {
                            let mut column = Column::new()
                                .spacing(4)
                                .cross_alignment(crate::CrossAxisAlignment::Center)
                                .child(parts.indicator);
                            if let Some(label) = parts.label {
                                column = column.child(label);
                            }
                            column.build()
                        })
                        .build(ctx),
                )
                .child(
                    Switch::new(WidgetKey::new("gallery-styles", "switch"), ButtonId(735))
                        .label("Context theme")
                        .initial(true)
                        .themed()
                        .build(ctx),
                )
                .child(
                    TextField::new(WidgetKey::new("gallery-styles", "field"), ButtonId(736))
                        .initial("Hello")
                        .placeholder("Type here")
                        .label(Text::new("Name").color(theme.colors.on_surface))
                        .helper(
                            Text::new("Focus and IME still reach the field")
                                .style(theme.typography.supporting)
                                .color(theme.colors.on_surface_variant),
                        )
                        .prefix(Text::new(">").color(theme.colors.primary))
                        .suffix(Text::new("OK").style(theme.typography.label).color(theme.colors.on_surface_variant))
                        .themed()
                        .build(ctx),
                ),
        ))
        .child(section(
            theme,
            "Theme context and minimum sizes",
            "A derived subtree does not mutate the parent theme; the card sets a 220×64 minimum.",
            Column::new()
                .spacing(8)
                .child(derived_demo)
                .child(
                    Card::new()
                        .themed(theme)
                        .control_style(ComponentStyle::new().min_width(220).min_height(64))
                        .child(Text::new("Minimum 220×64").color(theme.colors.on_surface)),
                ),
        ))
        .build()
}
