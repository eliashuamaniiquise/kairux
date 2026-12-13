use crate::{
    Color, View, Widget,
    widgets::{column, container, expanded, sized_box},
};

use super::MaterialTheme;

pub(crate) const SCAFFOLD_BODY_REGION: &str = "__kairux_scaffold_body";

/// Construye la superficie principal de la app con su tema.
pub struct MaterialApp<'a> {
    theme: &'a MaterialTheme,
}

impl<'a> MaterialApp<'a> {
    pub fn new(theme: &'a MaterialTheme) -> Self {
        Self { theme }
    }

    /// Entrega el tema a la vista raíz y convierte su `Scaffold` en un `View`.
    pub fn build(self, home: impl FnOnce(&MaterialTheme) -> Scaffold) -> View {
        home(self.theme).build(self.theme)
    }
}

/// Marco de una pantalla Material. La barra superior es opcional y el cuerpo
/// recibe el espacio restante. Un scroll dentro del cuerpo deja la barra fija.
pub struct Scaffold {
    body: View,
    app_bar: Option<View>,
    background: Option<Color>,
}

impl Scaffold {
    pub fn new(body: impl Widget) -> Self {
        Self {
            body: body.build(),
            app_bar: None,
            background: None,
        }
    }

    /// Context-built body (Phase M01): stateful subtrees
    /// compose into a Scaffold without manual pre-building.
    pub fn new_ctx(body: impl crate::CtxWidget, ctx: &mut crate::BuildContext) -> Self {
        Self {
            body: body.build_with_context(ctx),
            app_bar: None,
            background: None,
        }
    }

    pub fn app_bar(mut self, bar: impl Widget) -> Self {
        self.app_bar = Some(bar.build());
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn build(self, theme: &MaterialTheme) -> View {
        // Altura intrínseca cero para que la barra reserve su espacio primero.
        // SizedBox también recorta el cuerpo a su área.
        let content = self.body.default_live_region(SCAFFOLD_BODY_REGION);
        let body = expanded(sized_box(None, Some(0), Some(content)));
        let bar = self
            .app_bar
            .map(|bar| theme.surface(bar).padding(14).elevation(2));
        column(bar.into_iter().chain([body]))
            .stretch()
            .background(self.background.unwrap_or(theme.colors.surface))
    }
}

impl MaterialTheme {
    /// Da a un componente el fondo de superficie elevada del tema.
    pub fn surface(&self, child: View) -> View {
        container(child).background(self.colors.elevated)
    }
}
