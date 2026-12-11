use super::GalleryApp;
use super::section;
use crate::material::MaterialTheme;
use crate::widgets::{
    BuildContext, Button, Checkbox, Column, CounterWidget, ExpandableTile, ListTile, RadioGroup,
    Row, SelectableChip, Slider, SliderState, Switch, Text, WidgetKey,
};
use crate::{ButtonId, View};

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Botones",
            "Plano, tonal de tema, con hijo personalizado y sin identidad (inerte).",
            Column::new()
                .spacing(8)
                .child(Button::new("Plano").id(ButtonId(62)))
                .child(theme.filled_tonal_button(ButtonId(63), "Tonal del tema"))
                .child(
                    Button::new("").id(ButtonId(64)).child(
                        Column::new()
                            .child(Text::new("Con hijo:").color(theme.colors.on_surface))
                            .child(Text::new(format!("Contador app: {}", app.app_clicks.get())).color(theme.colors.on_surface)),
                    ),
                )
                .child(Button::new("Sin identidad (inerte)")),
        ))
        .child(section(
            theme,
            "ListTile interactivo",
            "La fila completa es un botón (id 65).",
            ListTile::new()
                .id(ButtonId(65))
                .title(Text::new("Fila interactiva").color(theme.colors.on_surface))
                .subtitle(Text::new("Tócame y mira el registro").color(theme.colors.on_surface_variant)),
        ))
        .child(section(
            theme,
            "CounterWidget",
            "Contador con estado local independiente (pantalla State & Identity para más controles).",
            Row::new().spacing(12).child(
                CounterWidget::new(
                    WidgetKey::new("gallery-interactive", "solo"),
                    ButtonId(66),
                )
                .build(ctx),
            ),
        ))
        .child(section(
            theme,
            "Checkbox",
            "Dos independientes y uno deshabilitado (marcado).",
            Column::new()
                .spacing(8)
                .child(
                    Checkbox::new(WidgetKey::new("gallery-interactive", "check-a"), ButtonId(201))
                        .label("Aceptar las condiciones")
                        .build(ctx),
                )
                .child(
                    Checkbox::new(WidgetKey::new("gallery-interactive", "check-b"), ButtonId(202))
                        .label("Suscribirse a novedades")
                        .initial(true)
                        .build(ctx),
                )
                .child(
                    Checkbox::new(WidgetKey::new("gallery-interactive", "check-off"), ButtonId(203))
                        .label("Deshabilitado (marcado)")
                        .initial(true)
                        .enabled(false)
                        .build(ctx),
                ),
        ))
        .child(section(
            theme,
            "Switch",
            "Interruptor con y sin habilitar.",
            Column::new()
                .spacing(8)
                .child(
                    Switch::new(WidgetKey::new("gallery-interactive", "switch-a"), ButtonId(204))
                        .label("Notificaciones")
                        .build(ctx),
                )
                .child(
                    Switch::new(WidgetKey::new("gallery-interactive", "switch-off"), ButtonId(205))
                        .label("Deshabilitado")
                        .initial(true)
                        .enabled(false)
                        .build(ctx),
                ),
        ))
        .child(section(
            theme,
            "RadioGroup",
            "Selección exclusiva: inicial «claro», una deshabilitada.",
            RadioGroup::new(
                WidgetKey::new("gallery-interactive", "radio"),
                ButtonId(210),
            )
            .option("claro", Text::new("Claro").color(theme.colors.on_surface))
            .option("oscuro", Text::new("Oscuro").color(theme.colors.on_surface))
            .disabled_option("sistema", Text::new("Sistema (deshabilitado)").color(theme.colors.on_surface_variant))
            .initial("claro")
            .build(ctx),
        ))
        .child(section(
            theme,
            "SelectableChip",
            "Tres chips seleccionables independientes.",
            Row::new()
                .spacing(8)
                .child(
                    SelectableChip::new(WidgetKey::new("gallery-interactive", "chip-a"), ButtonId(221), "Alpha")
                        .initial(true)
                        .build(ctx),
                )
                .child(
                    SelectableChip::new(
                        WidgetKey::new("gallery-interactive", "chip-b"),
                        ButtonId(222),
                        "Beta",
                    )
                    .build(ctx),
                )
                .child(
                    SelectableChip::new(WidgetKey::new("gallery-interactive", "chip-c"), ButtonId(223), "Gamma")
                        .initial(true)
                        .enabled(false)
                        .build(ctx),
                ),
        ))
        .child(section(
            theme,
            "ExpandableTile",
            "Encabezado interactivo y contenido con un botón dentro.",
            ExpandableTile::new(WidgetKey::new("gallery-interactive", "exp"), ButtonId(230))
                .title(Text::new("Panel expandible").color(theme.colors.on_surface))
                .content(
                    Column::new()
                        .spacing(6)
                        .child(Text::new("Aquí va el contenido expandido.").color(theme.colors.on_surface))
                        .child(Button::new("Botón dentro").id(ButtonId(231))),
                )
                .build(ctx),
        ))
        .child(section(
            theme,
            "Slider",
            "Arrastra el thumb o toca la pista; el progreso de debajo sigue el mismo valor.",
            slider_with_progress(theme, ctx),
        ))
        .child(section(
            theme,
            "Registro de eventos",
            "Último evento recibido por la aplicación de galería.",
            Text::new(format!("Último evento: {}", app.last_event.get())).color(theme.colors.on_surface),
        ))
        .build()
}

fn slider_with_progress(theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let key = WidgetKey::new("gallery-interactive", "slider");
    let slider = Slider::new(key.clone(), ButtonId(240))
        .range(0.0, 100.0)
        .step(5.0)
        .initial(25.0)
        .label(Text::new("Volumen").color(theme.colors.on_surface))
        .build(ctx);
    let value = ctx
        .peek_state::<SliderState>(&key)
        .map(|state| state.value())
        .unwrap_or(0.0);
    Column::new()
        .spacing(6)
        .stretch()
        .child(slider)
        .child(theme.primary_progress(value / 100.0))
        .build()
}
