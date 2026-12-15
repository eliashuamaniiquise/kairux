//! Kairux Widget Gallery: aplicación de pruebas compartida
//! entre el ejemplo de escritorio (crate `widget-gallery` del repo
//! hermano `kairux-ejemplos`) y el host Android. Vive aquí porque
//! ambos hosts consumen la misma `Application`; no forma parte del catálogo
//! de widgets (es su consumidor de demostración permanente).
//!
//! Navegación: estado `State<GalleryScreen>` + `ButtonId`s de
//! navegación, sin routing nuevo. Cada categoría vuelve a la
//! pantalla principal con el botón Volver (`NAV_BACK_ID`).

mod accessibility;
mod animation;
mod basic;
pub mod diagnostics;
mod engine_labs;
mod focus_screen;
mod forms;
mod interactive;
mod layers;
mod layout;
mod lists;
mod material_screen;
mod nav_overlays;
mod overlays_data;
mod performance_lab;
mod reactive;
mod registry;
mod responsive;
mod scrolling;
mod state_screen;
mod styles;
mod typography;
mod vector;

use crate::app::Application;
use crate::material::MaterialTheme;
use crate::runtime::TickOutcome;
use crate::widgets::BuildContext;
use crate::widgets::Text;
use crate::widgets::{AnimationController, AnimationSpec, Curve};
use crate::{ButtonId, Column, ScrollId, State, VerticalScroll, View, widgets};

pub use registry::{GALLERY_REGISTRY, GalleryEntry, registry_count_in, registry_len};

/// Botón Volver común a todas las categorías.
pub const NAV_BACK_ID: ButtonId = ButtonId(1);

/// Categorías de la galería, en el orden de la pantalla principal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryScreen {
    Overview,
    Typography,
    Layout,
    BasicComponents,
    Interactive,
    Scrolling,
    Lists,
    FocusInput,
    StateIdentity,
    Animation,
    Material,
    Diagnostics,
    VectorGraphics,
    LayersEffects,
    PerformanceLab,
    StylesTemplates,
    Responsive,
    NavigationOverlays,
    ReactiveServices,
    AccessibilityInteraction,
    Forms,
    OverlaysData,
    EngineLabs,
}

impl GalleryScreen {
    pub const ALL: [GalleryScreen; 23] = [
        GalleryScreen::Overview,
        GalleryScreen::Typography,
        GalleryScreen::Layout,
        GalleryScreen::BasicComponents,
        GalleryScreen::Interactive,
        GalleryScreen::Scrolling,
        GalleryScreen::Lists,
        GalleryScreen::FocusInput,
        GalleryScreen::StateIdentity,
        GalleryScreen::Animation,
        GalleryScreen::Material,
        GalleryScreen::Diagnostics,
        GalleryScreen::VectorGraphics,
        GalleryScreen::LayersEffects,
        GalleryScreen::PerformanceLab,
        GalleryScreen::StylesTemplates,
        GalleryScreen::Responsive,
        GalleryScreen::NavigationOverlays,
        GalleryScreen::ReactiveServices,
        GalleryScreen::AccessibilityInteraction,
        GalleryScreen::Forms,
        GalleryScreen::OverlaysData,
        GalleryScreen::EngineLabs,
    ];

    /// Categorías navegables desde Overview (sin Overview misma).
    pub const NAVIGABLE: [GalleryScreen; 22] = [
        GalleryScreen::Typography,
        GalleryScreen::Layout,
        GalleryScreen::BasicComponents,
        GalleryScreen::Interactive,
        GalleryScreen::Scrolling,
        GalleryScreen::Lists,
        GalleryScreen::FocusInput,
        GalleryScreen::StateIdentity,
        GalleryScreen::Animation,
        GalleryScreen::Material,
        GalleryScreen::Diagnostics,
        GalleryScreen::VectorGraphics,
        GalleryScreen::LayersEffects,
        GalleryScreen::PerformanceLab,
        GalleryScreen::StylesTemplates,
        GalleryScreen::Responsive,
        GalleryScreen::NavigationOverlays,
        GalleryScreen::ReactiveServices,
        GalleryScreen::AccessibilityInteraction,
        GalleryScreen::Forms,
        GalleryScreen::OverlaysData,
        GalleryScreen::EngineLabs,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Typography => "Typography",
            Self::Layout => "Layout",
            Self::BasicComponents => "Basic Components",
            Self::Interactive => "Interactive Widgets",
            Self::Scrolling => "Scrolling",
            Self::Lists => "Lists & Virtualization",
            Self::FocusInput => "Focus & Input",
            Self::StateIdentity => "State & Identity",
            Self::Animation => "Animation",
            Self::Material => "Material",
            Self::Diagnostics => "Engine Diagnostics",
            Self::VectorGraphics => "Vector Graphics",
            Self::LayersEffects => "Layers & Effects",
            Self::PerformanceLab => "Performance Lab",
            Self::StylesTemplates => "Styles & Templates",
            Self::Responsive => "Responsive & Adaptive",
            Self::NavigationOverlays => "Navigation & Overlays",
            Self::ReactiveServices => "Reactive State & Services",
            Self::AccessibilityInteraction => "Accessibility & Interaction",
            Self::Forms => "Forms & Input",
            Self::OverlaysData => "Overlays & Data",
            Self::EngineLabs => "Engine Labs",
        }
    }

    /// `ButtonId` del botón de navegación a esta categoría.
    pub fn nav_id(self) -> ButtonId {
        let index = Self::NAVIGABLE.iter().position(|s| *s == self).unwrap_or(0);
        ButtonId(100 + index as u64)
    }

    fn from_nav_id(id: ButtonId) -> Option<Self> {
        Self::NAVIGABLE
            .iter()
            .copied()
            .find(|screen| screen.nav_id() == id)
    }
}

/// Definición de la aplicación de galería.
pub struct GalleryApp {
    pub(crate) screen: State<GalleryScreen>,
    pub(crate) dark: bool,
    pub(crate) theme_mode: crate::material::ThemeMode,
    pub(crate) last_event: State<String>,
    pub(crate) app_clicks: State<u32>,
    pub(crate) order: Vec<widgets::WidgetKey>,
    /// App-owned reveal controller for the legacy demo
    /// and the Performance Lab animation scenario
    /// (M08.3: migrated off `motion::Transition`).
    pub(crate) reveal: AnimationController,
    pub(crate) reveal_duration_ms: u32,
    /// Cantidad de la lista principal de la galería (Lists).
    pub(crate) list_count: usize,
    /// Performance Lab scenario index (performance_lab::LAB_*).
    pub(crate) lab_scenario: State<u32>,
    /// Performance Lab element count (capped scenarios).
    pub(crate) lab_count: State<usize>,
    /// Performance Lab overlay visibility.
    pub(crate) lab_overlay: State<bool>,
    /// Performance Lab vector coverage mode (06D):
    /// 0 = Auto, 1 = Gpu, 2 = Hybrid.
    pub(crate) lab_vector_mode: State<u32>,
    /// Política de retención elegida para la lista persistente.
    pub(crate) retention: widgets::StateRetention,
    /// Ids de datos de la lista persistente (identidad por dato).
    pub(crate) persist_ids: Vec<u32>,
    pub(crate) next_persist_id: u32,
    /// item_keys eliminados pendientes de liberar en el próximo build.
    pub(crate) removed_keys: Vec<String>,
    /// Orden vivo de los destinos de la pantalla de foco.
    pub(crate) focus_order: Vec<widgets::WidgetKey>,
    /// Comando de foco pendiente tras un click (401-403).
    pub(crate) pending_focus: Option<crate::runtime::FocusCommand>,
    /// Join/cap indices chosen in the Vector Graphics demo (955/956).
    pub(crate) vector_join: usize,
    /// Responsive demo distribution override (0=auto, 1=compact, 2=medium, 3=expanded; buttons 800-803).
    pub(crate) resp_mode: usize,
    /// Blend-mode cycle index of the Layers & Effects demo (963).
    pub(crate) layer_blend: usize,
    /// Backdrop blur toggle of the Layers & Effects demo (964).
    pub(crate) layer_backdrop: bool,
    pub(crate) vector_cap: usize,
}

impl Default for GalleryApp {
    fn default() -> Self {
        Self::new()
    }
}

impl GalleryApp {
    pub fn new() -> Self {
        Self::with_screen(GalleryScreen::Overview)
    }

    /// Galería abriendo en una categoría concreta (tests/PPM).
    pub fn with_screen(screen: GalleryScreen) -> Self {
        Self {
            screen: State::new(screen),
            dark: false,
            theme_mode: crate::material::ThemeMode::Light,
            last_event: State::new("Sin eventos todavía".to_string()),
            app_clicks: State::new(0),
            order: vec![
                widgets::WidgetKey::new("gallery-state", "a"),
                widgets::WidgetKey::new("gallery-state", "b"),
                widgets::WidgetKey::new("gallery-state", "c"),
            ],
            reveal: AnimationController::new(AnimationSpec::new(
                std::time::Duration::from_millis(1000),
                Curve::EaseInOut,
            )),
            reveal_duration_ms: 1000,
            list_count: 100_000,
            lab_scenario: State::new(performance_lab::LAB_STATIC),
            lab_count: State::new(1000),
            lab_overlay: State::new(true),
            lab_vector_mode: State::new(0),
            retention: widgets::StateRetention::KeepVisited,
            persist_ids: (0..20).collect(),
            next_persist_id: 20,
            removed_keys: Vec::new(),
            focus_order: vec![
                widgets::WidgetKey::new("focus", "a"),
                widgets::WidgetKey::new("focus", "b"),
                widgets::WidgetKey::new("focus", "c"),
            ],
            pending_focus: None,
            vector_join: 0,
            resp_mode: 0,
            layer_blend: 0,
            layer_backdrop: true,
            vector_cap: 0,
        }
    }

    pub fn screen(&self) -> GalleryScreen {
        *self.screen.get()
    }

    /// Whether the app-owned reveal animation is running.
    pub fn is_animating(&self) -> bool {
        self.reveal.is_active()
    }

    fn note(&mut self, what: &str) {
        self.last_event.set(what.to_string());
    }

    fn body(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let content_width = page_width(ctx);
        match self.screen() {
            GalleryScreen::Overview => self.overview(theme, ctx),
            GalleryScreen::Typography => self.with_header(
                content_width,
                theme,
                GalleryScreen::Typography,
                typography::build(self, theme),
            ),
            GalleryScreen::Layout => self.with_header(
                content_width,
                theme,
                GalleryScreen::Layout,
                layout::build(self, theme, ctx),
            ),
            GalleryScreen::BasicComponents => self.with_header(
                content_width,
                theme,
                GalleryScreen::BasicComponents,
                basic::build(self, theme, ctx),
            ),
            GalleryScreen::Interactive => self.with_header(
                content_width,
                theme,
                GalleryScreen::Interactive,
                interactive::build(self, theme, ctx),
            ),
            GalleryScreen::Scrolling => self.with_header(
                content_width,
                theme,
                GalleryScreen::Scrolling,
                scrolling::build(self, theme, ctx),
            ),
            GalleryScreen::Lists => self.with_header(
                content_width,
                theme,
                GalleryScreen::Lists,
                lists::build(self, theme, ctx),
            ),
            GalleryScreen::FocusInput => self.with_header(
                content_width,
                theme,
                GalleryScreen::FocusInput,
                focus_screen::build(self, theme, ctx),
            ),
            GalleryScreen::StateIdentity => self.with_header(
                content_width,
                theme,
                GalleryScreen::StateIdentity,
                state_screen::build(self, theme, ctx),
            ),
            GalleryScreen::Animation => self.with_header(
                content_width,
                theme,
                GalleryScreen::Animation,
                animation::build(self, theme, ctx),
            ),
            GalleryScreen::Material => self.with_header(
                content_width,
                theme,
                GalleryScreen::Material,
                material_screen::build(self, theme, ctx),
            ),
            GalleryScreen::Diagnostics => self.with_header(
                content_width,
                theme,
                GalleryScreen::Diagnostics,
                diagnostics::build(self, theme, ctx),
            ),
            GalleryScreen::VectorGraphics => self.with_header(
                content_width,
                theme,
                GalleryScreen::VectorGraphics,
                vector::build(self, theme, ctx),
            ),
            GalleryScreen::LayersEffects => self.with_header(
                content_width,
                theme,
                GalleryScreen::LayersEffects,
                layers::build(self, theme, ctx),
            ),
            GalleryScreen::PerformanceLab => self.with_header(
                content_width,
                theme,
                GalleryScreen::PerformanceLab,
                performance_lab::build(self, theme, ctx),
            ),
            GalleryScreen::StylesTemplates => self.with_header(
                content_width,
                theme,
                GalleryScreen::StylesTemplates,
                styles::build(self, theme, ctx),
            ),
            GalleryScreen::Responsive => self.with_header(
                content_width,
                theme,
                GalleryScreen::Responsive,
                responsive::build(self, theme, ctx),
            ),
            GalleryScreen::NavigationOverlays => self.with_header(
                content_width,
                theme,
                GalleryScreen::NavigationOverlays,
                nav_overlays::build(self, theme, ctx),
            ),
            GalleryScreen::ReactiveServices => self.with_header(
                content_width,
                theme,
                GalleryScreen::ReactiveServices,
                reactive::build(self, theme, ctx),
            ),
            GalleryScreen::AccessibilityInteraction => self.with_header(
                content_width,
                theme,
                GalleryScreen::AccessibilityInteraction,
                accessibility::build(self, theme, ctx),
            ),
            GalleryScreen::Forms => self.with_header(
                content_width,
                theme,
                GalleryScreen::Forms,
                forms::build(self, theme, ctx),
            ),
            GalleryScreen::OverlaysData => self.with_header(
                content_width,
                theme,
                GalleryScreen::OverlaysData,
                overlays_data::build(self, theme, ctx),
            ),
            GalleryScreen::EngineLabs => self.with_header(
                content_width,
                theme,
                GalleryScreen::EngineLabs,
                engine_labs::build(self, theme, ctx),
            ),
        }
    }

    fn with_header(
        &self,
        content_width: usize,
        theme: &MaterialTheme,
        screen: GalleryScreen,
        content: View,
    ) -> View {
        Column::new()
            .spacing(12)
            .stretch()
            .child(
                widgets::Row::new()
                    .spacing(12)
                    .cross_alignment(crate::CrossAxisAlignment::Center)
                    .child(theme.filled_tonal_button(NAV_BACK_ID, "Volver"))
                    .child(header_title(theme, screen.title())),
            )
            .child(
                VerticalScroll::new(ScrollId(50))
                    .flex(1)
                    .child(page_content(content_width, content)),
            )
            .build()
    }

    fn overview(&self, theme: &MaterialTheme, ctx: &BuildContext) -> View {
        let d = ctx.diagnostics();
        let mut column = Column::new().spacing(10).stretch().child(
            Column::new()
                .spacing(4)
                .child(
                    Text::new("Kairux Widget Gallery")
                        .style(theme.typography.headline)
                        .color(theme.colors.primary),
                )
                .child(wrapped_text(
                    theme,
                    format!(
                        "Laboratorio de pruebas · v{} · {} demostraciones registradas",
                        env!("CARGO_PKG_VERSION"),
                        registry_len()
                    ),
                ))
                .child(wrapped_text(
                    theme,
                    format!(
                        "Plataforma: {} · Arquitectura: {}",
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ),
                ))
                .child(wrapped_text(
                    theme,
                    if d.gpu_available {
                        format!("Renderer: Vulkan ({})", d.gpu_device_name)
                    } else {
                        "Renderer: software propio (CPU)".to_string()
                    },
                ))
                .child(wrapped_text(
                    theme,
                    format!(
                        "Densidad: {:.2} · Lógico: {}×{} · Físico: {}×{}",
                        d.density,
                        d.logical_width,
                        d.logical_height,
                        d.physical_width,
                        d.physical_height
                    ),
                ))
                .child(wrapped_text(
                    theme,
                    format!("Último evento: {}", self.last_event.get()),
                )),
        );
        for screen in GalleryScreen::NAVIGABLE {
            let count = registry_count_in(screen.title());
            column = column.child(
                theme.filled_tonal_button(screen.nav_id(), format!("{} ({count})", screen.title())),
            );
        }
        // Scrollable so every category stays reachable on short
        // viewports (e.g. Android phones), not only at 640x900.
        // Page padding (design pass): content never touches
        // the screen edges on narrow viewports.
        VerticalScroll::new(ScrollId(51))
            .flex(1)
            .child(page_content(
                page_width(ctx),
                column
                    .child(wrapped_text(
                        theme,
                        "Toca una categoría para abrir su demostración. Volver regresa aquí.",
                    ))
                    .build(),
            ))
            .build()
    }
}

impl Application for GalleryApp {
    fn config(&self) -> std::io::Result<crate::app::AppConfig> {
        // Alto suficiente para el índice completo sin recortar
        // botones de navegación en escritorio (640×420 por defecto
        // se queda corto); en móvil manda el rectángulo seguro.
        "width = 640\nheight = 900\ntheme = light\nfont = roboto"
            .parse()
            .map_err(std::io::Error::other)
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        // M07.1: mode-driven resolution (System uses the
        // host-reported appearance installed in the context;
        // the legacy dark toggle mirrors into the mode).
        let chosen = match self.theme_mode {
            crate::material::ThemeMode::Light => theme.clone(),
            crate::material::ThemeMode::Dark => MaterialTheme::dark(),
            crate::material::ThemeMode::System => {
                MaterialTheme::for_mode(crate::material::ThemeMode::System, ctx.system_dark())
            }
        };
        let body = self.body(&chosen, ctx);
        crate::material::MaterialApp::new(&chosen).build(|theme| {
            crate::material::Scaffold::new(body)
                .app_bar(theme.text("Kairux Widget Gallery"))
                .background(theme.colors.surface)
        })
    }

    fn vector_raster_mode(&self) -> Option<crate::VectorRasterMode> {
        Some(match *self.lab_vector_mode.get() {
            1 => crate::VectorRasterMode::Gpu,
            2 => crate::VectorRasterMode::Hybrid,
            _ => crate::VectorRasterMode::Auto,
        })
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == NAV_BACK_ID {
            self.screen.set(GalleryScreen::Overview);
            self.note("Volver (overview)");
            return;
        }
        if let Some(screen) = GalleryScreen::from_nav_id(id) {
            self.screen.set(screen);
            self.note(screen.title());
            return;
        }
        match id {
            x if x == widgets::GALLERY_TILE_ID => self.note("ListTile de la galería"),
            ButtonId(41) => self.note("Botón Primario de la galería"),
            ButtonId(42) => self.note("Botón Plano de la galería"),
            ButtonId(61) => self.note("ListTile dentro de scroll"),
            ButtonId(63) => self.note("ListTile interactivo"),
            ButtonId(64) => {
                self.app_clicks.update(|v| v + 1);
                self.note("Contador de la aplicación");
            }
            ButtonId(71) => {
                self.order.reverse();
                self.note("Reordenar contadores");
            }
            ButtonId(72) => {
                self.order.retain(|key| key.name() != "c");
                self.note("Eliminar contador c");
            }
            ButtonId(73) => {
                if self.order.iter().all(|key| key.name() != "c") {
                    self.order
                        .push(widgets::WidgetKey::new("gallery-state", "c"));
                }
                self.note("Restaurar contador c");
            }
            ButtonId(81) => {
                self.reveal.configure(AnimationSpec::new(
                    std::time::Duration::from_millis(u64::from(self.reveal_duration_ms)),
                    Curve::EaseInOut,
                ));
                self.reveal.play();
                self.note("Iniciar animación");
            }
            ButtonId(82) => {
                self.reveal.seek(0.0);
                self.reveal.play();
                self.note("Reiniciar animación");
            }
            ButtonId(83) => {
                self.reveal.reverse();
                self.note("Cambiar dirección");
            }
            ButtonId(84) => {
                self.reveal_duration_ms = 400;
                self.reveal.configure(AnimationSpec::new(
                    std::time::Duration::from_millis(400),
                    Curve::EaseInOut,
                ));
                self.note("Duración 400 ms");
            }
            ButtonId(85) => {
                self.reveal_duration_ms = 1000;
                self.reveal.configure(AnimationSpec::new(
                    std::time::Duration::from_millis(1000),
                    Curve::EaseInOut,
                ));
                self.note("Duración 1000 ms");
            }
            ButtonId(86) => {
                self.reveal_duration_ms = 2000;
                self.reveal.configure(AnimationSpec::new(
                    std::time::Duration::from_millis(2000),
                    Curve::EaseInOut,
                ));
                self.note("Duración 2000 ms");
            }
            ButtonId(1001) => {
                self.lab_scenario.set(performance_lab::LAB_STATIC);
            }
            ButtonId(1002) => {
                self.lab_scenario.set(performance_lab::LAB_ANIMATION);
            }
            ButtonId(1003) => {
                self.lab_scenario.set(performance_lab::LAB_TEXT_PATHS);
            }
            ButtonId(1004) => {
                self.lab_scenario.set(performance_lab::LAB_LAYERS);
            }
            ButtonId(1005) => {
                self.lab_scenario.set(performance_lab::LAB_LIST);
            }
            ButtonId(1011) => {
                self.lab_count.set(100);
            }
            ButtonId(1012) => {
                self.lab_count.set(1000);
            }
            ButtonId(1013) => {
                self.lab_count.set(10000);
            }
            ButtonId(1020) => {
                let next = !self.lab_overlay.get();
                self.lab_overlay.set(next);
            }
            ButtonId(1022) => {
                let next = (self.lab_vector_mode.get() + 1) % 3;
                self.lab_vector_mode.set(next);
                self.note(match next {
                    1 => "Vector coverage: GPU",
                    2 => "Vector coverage: Hybrid",
                    _ => "Vector coverage: Auto",
                });
            }
            ButtonId(1021) => {
                if *self.lab_scenario.get() != performance_lab::LAB_ANIMATION {
                    self.lab_scenario.set(performance_lab::LAB_ANIMATION);
                }
                self.reveal.configure(AnimationSpec::new(
                    std::time::Duration::from_millis(2000),
                    Curve::EaseInOut,
                ));
                self.reveal.seek(0.0);
                self.reveal.play();
                self.note("Run animation (Performance Lab)");
            }
            ButtonId(331) => self.list_count = 100,
            ButtonId(332) => self.list_count = 1_000,
            ButtonId(333) => self.list_count = 10_000,
            ButtonId(334) => self.list_count = 100_000,
            ButtonId(341) => self.retention = widgets::StateRetention::VisibleOnly,
            ButtonId(342) => self.retention = widgets::StateRetention::KeepVisited,
            ButtonId(343) => self.retention = widgets::StateRetention::Bounded(4),
            ButtonId(351) => {
                let id = self.next_persist_id;
                self.next_persist_id += 1;
                self.persist_ids.push(id);
            }
            ButtonId(352) => {
                if let Some(id) = self.persist_ids.pop() {
                    self.removed_keys.push(format!("item-{id}"));
                }
            }
            ButtonId(353) => self.persist_ids.reverse(),
            ButtonId(401) => self.pending_focus = Some(crate::runtime::FocusCommand::Next),
            ButtonId(402) => self.pending_focus = Some(crate::runtime::FocusCommand::Previous),
            ButtonId(403) => self.pending_focus = Some(crate::runtime::FocusCommand::Clear),
            ButtonId(404) => self.focus_order.reverse(),
            ButtonId(405) => {
                self.focus_order.retain(|key| key.name() != "a");
            }
            ButtonId(406) => {
                if self.focus_order.iter().all(|key| key.name() != "a") {
                    self.focus_order
                        .insert(0, widgets::WidgetKey::new("focus", "a"));
                }
            }
            ButtonId(955) => {
                self.vector_join = (self.vector_join + 1) % 3;
                self.note("Unión de trazo");
            }
            ButtonId(956) => {
                self.vector_cap = (self.vector_cap + 1) % 3;
                self.note("Extremo de trazo");
            }
            ButtonId(963) => {
                self.layer_blend = (self.layer_blend + 1) % 7;
                self.note("Modo de mezcla de capa");
            }
            ButtonId(964) => {
                self.layer_backdrop = !self.layer_backdrop;
                self.note("Backdrop blur experimental");
            }
            ButtonId(91) => {
                self.dark = !self.dark;
                self.theme_mode = if self.dark {
                    crate::material::ThemeMode::Dark
                } else {
                    crate::material::ThemeMode::Light
                };
                self.note(if self.dark {
                    "Tema oscuro"
                } else {
                    "Tema claro"
                });
            }
            ButtonId(93) => {
                self.theme_mode = crate::material::ThemeMode::Light;
                self.dark = false;
                self.note("Modo de tema: claro");
            }
            ButtonId(94) => {
                self.theme_mode = crate::material::ThemeMode::Dark;
                self.dark = true;
                self.note("Modo de tema: oscuro");
            }
            ButtonId(95) => {
                self.theme_mode = crate::material::ThemeMode::System;
                self.note("Modo de tema: sistema");
            }
            ButtonId(700..=739) => {
                self.app_clicks.update(|v| v + 1);
                self.note("Styles & Templates");
            }
            ButtonId(800) => {
                self.resp_mode = 0;
                self.note("Responsive: automático");
            }
            ButtonId(801) => {
                self.resp_mode = 1;
                self.note("Responsive: compacto");
            }
            ButtonId(802) => {
                self.resp_mode = 2;
                self.note("Responsive: medio");
            }
            ButtonId(803) => {
                self.resp_mode = 3;
                self.note("Responsive: expandido");
            }
            other => {
                self.note(&format!("botón {other:?}"));
            }
        }
    }

    fn take_focus_command(&mut self) -> Option<crate::runtime::FocusCommand> {
        self.pending_focus.take()
    }

    fn tick(&mut self, elapsed: std::time::Duration) -> TickOutcome {
        // The app-owned reveal controller advances here
        // (it is not ctx-claimed); `advance` reports the
        // completing tick as changed, so the resting label
        // updates without waiting for a click.
        let changed = self.reveal.advance(elapsed);
        TickOutcome::new(changed, self.reveal.is_active())
    }
}

/// Usable content width for a gallery page: viewport
/// minus the 20px page margins on both sides (design
/// pass: content never touches or crosses the edges).
pub(super) fn page_width(ctx: &BuildContext) -> usize {
    let available = ctx.viewport().available_width();
    (available - 40.0).max(200.0) as usize
}

/// Centers `content` in the viewport with an explicit
/// measure cap: the SizedBox width bounds descendant
/// measurement to the page width regardless of any
/// ancestor's natural width, so nothing can widen the
/// page past the screen (design-pass width guarantee).
pub(super) fn page_content(width: usize, content: View) -> View {
    widgets::Align::new(widgets::SizedBox::new().width(width).child(content).build())
        .horizontal(crate::HorizontalAlignment::Center)
        .build()
}

fn header_title(theme: &MaterialTheme, title: &str) -> View {
    Text::new(format!("Kairux · {title}"))
        .style(theme.typography.title)
        .color(theme.colors.on_surface)
        .wrap(crate::TextWrap::Word)
        .build()
}

/// Body text that wraps at the available width instead
/// of clipping at the screen edge (design pass: long
/// status/info lines on narrow viewports).
pub(super) fn wrapped_text(theme: &MaterialTheme, text: impl Into<String>) -> View {
    Text::new(text)
        .style(theme.typography.body)
        .color(theme.colors.on_surface)
        .wrap(crate::TextWrap::Word)
        .build()
}

/// Button row that goes vertical on compact viewports
/// (design pass): rows of actions never overflow the
/// right edge on phones; on wider screens they stay a
/// single row as before.
pub(super) fn responsive_row(ctx: &BuildContext, children: Vec<View>) -> View {
    let viewport = ctx.viewport();
    match viewport.size_class(&widgets::Breakpoints::default()) {
        widgets::SizeClass::Compact => widgets::Column::new()
            .spacing(8)
            .stretch()
            .children(children)
            .build(),
        _ => widgets::Row::new().spacing(8).children(children).build(),
    }
}

/// Pequeña ayuda compartida entre pantallas (título + descripción + cuerpo).
pub(super) fn section(
    theme: &MaterialTheme,
    title: impl Into<String>,
    description: impl Into<String>,
    body: impl widgets::Widget,
) -> View {
    Column::new()
        .spacing(8)
        .stretch()
        .child(
            Text::new(title)
                .style(theme.typography.title)
                .color(theme.colors.on_surface)
                .wrap(crate::TextWrap::Word),
        )
        .child(
            Text::new(description)
                .style(theme.typography.supporting)
                .color(theme.colors.on_surface_variant)
                .wrap(crate::TextWrap::Word),
        )
        .child(body.build())
        .build()
}
