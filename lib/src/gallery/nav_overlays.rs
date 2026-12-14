//! Phase 07D gallery screen: typed navigation stack with
//! results, overlay stack (dialog, bottom sheet, anchored
//! popup menu, snackbar), modal barrier and Back handling.
//! Buttons 1100..=1199 belong to this screen.

use super::GalleryApp;
use super::{responsive_row, section, wrapped_text};
use crate::material::MaterialTheme;
use crate::widgets::{
    BuildContext, Button, Column, Navigator, OverlayEntry, OverlayId, OverlayKind, OverlayStack,
    OverlayView, Row, Text, TextField, WidgetKey, overlay_host,
};
use crate::{ButtonId, View};

const BARRIER_ID: ButtonId = ButtonId(1199);
const DEMO_KEY: &str = "gallery-nav";

#[derive(Clone, Debug, PartialEq)]
enum DemoScreen {
    Root,
    Detail,
    Settings,
}

#[derive(Clone, Debug)]
enum DemoOverlay {
    Dialog,
    Sheet,
    Menu,
    Snack,
}

struct DemoState {
    nav: Navigator<DemoScreen, String>,
    overlays: OverlayStack<DemoOverlay>,
    last_result: String,
}

impl DemoState {
    fn new() -> Self {
        Self {
            nav: Navigator::new(DemoScreen::Root),
            overlays: OverlayStack::new(),
            last_result: String::new(),
        }
    }

    fn push_snackbar(&mut self, text: &str) {
        self.overlays
            .retain(|entry| !matches!(entry.data, DemoOverlay::Snack));
        self.overlays.push(OverlayEntry::new(
            OverlayId(90),
            OverlayKind::Snackbar,
            DemoOverlay::Snack,
        ));
        self.last_result = text.to_string();
    }
}

fn demo_key() -> WidgetKey {
    WidgetKey::new(DEMO_KEY, "demo")
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    ctx.set_theme(theme.clone());
    let viewport = ctx.viewport();
    let key = demo_key();

    // Claim demo state, consume any navigation result, and
    // register the demo bindings (they vanish with the
    // screen, like every binding of a closed overlay).
    let (current_label, history_label, last_result, overlay_kinds) = {
        let state = ctx.state::<DemoState>(&key, DemoState::new);
        if let Some(result) = state.nav.take_result() {
            state.last_result = result;
        }
        let current_label = match state.nav.current() {
            DemoScreen::Root => "Root".to_string(),
            DemoScreen::Detail => "Detail".to_string(),
            DemoScreen::Settings => "Settings".to_string(),
        };
        let history_label = state
            .nav
            .history()
            .iter()
            .map(|screen| match screen {
                DemoScreen::Root => "Root",
                DemoScreen::Detail => "Detail",
                DemoScreen::Settings => "Settings",
            })
            .collect::<Vec<_>>()
            .join(" → ");
        let kinds: Vec<DemoOverlay> = state.overlays.iter().map(|e| e.data.clone()).collect();
        (
            current_label,
            history_label,
            state.last_result.clone(),
            kinds,
        )
    };
    ctx.bind_back(key.clone(), |state: &mut DemoState| {
        if state.overlays.pop().is_some() {
            return true;
        }
        state.nav.pop().is_some()
    });
    ctx.bind_button(BARRIER_ID, key.clone(), |state: &mut DemoState| {
        if state
            .overlays
            .top()
            .is_some_and(|entry| entry.dismiss_on_barrier)
        {
            let _ = state.overlays.pop();
            true
        } else {
            false
        }
    });
    ctx.bind_button(ButtonId(1100), key.clone(), |state: &mut DemoState| {
        state.nav.push(DemoScreen::Detail);
        true
    });
    ctx.bind_button(ButtonId(1101), key.clone(), |state: &mut DemoState| {
        state.nav.pop_with_result("ok-from-detail".to_string());
        true
    });
    ctx.bind_button(ButtonId(1102), key.clone(), |state: &mut DemoState| {
        state.nav.push(DemoScreen::Settings);
        true
    });
    ctx.bind_button(ButtonId(1103), key.clone(), |state: &mut DemoState| {
        state.overlays.push(OverlayEntry::new(
            OverlayId(1),
            OverlayKind::Dialog,
            DemoOverlay::Dialog,
        ));
        true
    });
    ctx.bind_button(ButtonId(1104), key.clone(), |state: &mut DemoState| {
        let _ = state.overlays.pop();
        state.push_snackbar("Guardado");
        true
    });
    ctx.bind_button(ButtonId(1105), key.clone(), |state: &mut DemoState| {
        state.overlays.pop().is_some()
    });
    ctx.bind_button(ButtonId(1106), key.clone(), |state: &mut DemoState| {
        state.overlays.push(OverlayEntry::new(
            OverlayId(2),
            OverlayKind::BottomSheet,
            DemoOverlay::Sheet,
        ));
        true
    });
    ctx.bind_button(ButtonId(1108), key.clone(), |state: &mut DemoState| {
        state.overlays.push(
            OverlayEntry::new(OverlayId(3), OverlayKind::PopupMenu, DemoOverlay::Menu).modal(false),
        );
        true
    });
    ctx.bind_button(ButtonId(1109), key.clone(), |state: &mut DemoState| {
        let _ = state.overlays.pop();
        state.push_snackbar("Acción A");
        true
    });
    ctx.bind_button(ButtonId(1111), key.clone(), |state: &mut DemoState| {
        state.push_snackbar("Demo snackbar");
        true
    });

    let button = |id: u64, label: &str| {
        Button::new(label)
            .id(ButtonId(id))
            .variant_with_theme(theme, crate::widgets::ComponentVariant::Secondary)
            .build()
    };
    let base = Column::new()
        .spacing(12)
        .stretch()
        .child(section(
            theme,
            "Navigator",
            "Push/pop con resultado tipado; Back y Escape cierran primero overlays y luego la ruta.",
            Column::new()
                .spacing(6)
                .child(wrapped_text(theme, format!("Actual: {current_label}")))
                .child(wrapped_text(theme, format!("Historial: {history_label}")))
                .child(wrapped_text(theme, format!("Último resultado: {last_result}")))
                .child(
                    responsive_row(
                        ctx,
                        vec![
                            button(1100, "Push Detail"),
                            button(1101, "Pop con resultado"),
                            button(1102, "Push Settings"),
                        ],
                    ),
                ),
        ))
        .child(section(
            theme,
            "Overlays",
            "Diálogo modal con foco atrapado, bottom sheet, popup anclado y snackbar no modal.",
            Column::new()
                .spacing(6)
                .child(
                    responsive_row(
                        ctx,
                        vec![
                            button(1103, "Diálogo"),
                            button(1106, "BottomSheet"),
                            button(1108, "Popup"),
                            button(1111, "Snackbar"),
                        ],
                    ),
                )
                .child(wrapped_text(
                    theme,
                    "La barrera bloquea el contenido de atrás; tocar fuera cierra. Escape/Back también.",
                )),
        ))
        .build();

    let mut views = Vec::new();
    for kind in overlay_kinds {
        let view = match kind {
            DemoOverlay::Dialog => {
                let content = ctx.with_overlay_scope(|ctx| {
                    Column::new()
                        .spacing(8)
                        .padding(16)
                        .child(theme.styled_text(
                            "Diálogo",
                            theme.typography.title,
                            theme.colors.on_surface,
                        ))
                        .child(
                            TextField::new(WidgetKey::new(DEMO_KEY, "edit"), ButtonId(1120))
                                .initial("Hola")
                                .themed()
                                .build(ctx),
                        )
                        .child(
                            Row::new()
                                .spacing(8)
                                .child(button(1104, "Guardar"))
                                .child(button(1105, "Cancelar")),
                        )
                        .build()
                });
                let content = crate::widgets::Container::new()
                    .child(content)
                    .background(theme.colors.elevated)
                    .rounded(crate::widgets::logical_px(theme.tokens.shape.medium))
                    .build();
                OverlayView::new(OverlayKind::Dialog, content)
            }
            DemoOverlay::Sheet => {
                let content = Column::new()
                    .spacing(8)
                    .padding(16)
                    .child(wrapped_text(theme, "BottomSheet de opciones"))
                    .child(button(1105, "Cerrar"))
                    .build();
                let content = crate::widgets::Container::new()
                    .child(content)
                    .background(theme.colors.elevated)
                    .rounded(crate::widgets::logical_px(theme.tokens.shape.medium))
                    .build();
                OverlayView::new(OverlayKind::BottomSheet, content)
            }
            DemoOverlay::Menu => {
                let content = Column::new()
                    .spacing(4)
                    .padding(8)
                    .child(button(1109, "Acción A"))
                    .child(button(1105, "Cerrar"))
                    .build();
                let content = crate::widgets::Container::new()
                    .child(content)
                    .background(theme.colors.elevated)
                    .rounded(crate::widgets::logical_px(theme.tokens.shape.small))
                    .build();
                OverlayView::new(OverlayKind::PopupMenu, content)
                    .modal(false)
                    .anchor(24.0, 220.0, 120.0, 40.0)
            }
            DemoOverlay::Snack => {
                let content = Row::new()
                    .spacing(8)
                    .cross_alignment(crate::CrossAxisAlignment::Center)
                    .child(Text::new(last_result.clone()).color(theme.colors.on_primary))
                    .child(button(1105, "Cerrar"))
                    .build();
                let content = crate::widgets::Container::new()
                    .child(content)
                    .background(theme.colors.primary)
                    .rounded(crate::widgets::logical_px(theme.tokens.shape.medium))
                    .padding(12)
                    .build();
                OverlayView::new(OverlayKind::Snackbar, content).modal(false)
            }
        };
        views.push(view);
    }
    overlay_host(base, &viewport, views, BARRIER_ID)
}
