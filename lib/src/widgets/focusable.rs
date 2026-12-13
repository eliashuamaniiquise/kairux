use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::BuildContext;
use super::{Widget, WidgetKey, container};
use crate::{ButtonId, Color, View};

/// Componente enfocable: registra un destino de foco en el
/// `Runtime` y se dibuja con borde/fondo cuando `ctx.is_focused`.
/// No tiene estado local propio (el foco vive en el gestor).
///
/// La asociación a un botón existente es opcional
/// (`.button_id(..)`): pulsarlo solicita el foco sin consumir
/// su binding de click. Deshabilitado: se registra como tal
/// (la solicitud se rechaza y el traversal lo omite) y no
/// muestra el estilo de enfocado.
pub struct Focusable {
    key: WidgetKey,
    button_id: Option<ButtonId>,
    enabled: bool,
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl Focusable {
    pub fn new(key: WidgetKey) -> Self {
        Self {
            key,
            button_id: None,
            enabled: true,
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Botón existente cuya pulsación solicita este foco.
    pub fn button_id(mut self, button_id: ButtonId) -> Self {
        self.button_id = Some(button_id);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        ctx.register_focus(&self.key, self.enabled, self.button_id);
        let focused = self.enabled && ctx.is_focused(&self.key);
        let child = self.child.unwrap_or_else(|| crate::column([]));
        let mut view = container(child);
        // Semantics (Phase 07G): this wrapper is the
        // focusable node; augment any child descriptor
        // with key/enabled/Focus, else create a Generic
        // (or Button, when it carries a button) node.
        view.semantics = Some(match view.semantics.take() {
            Some(mut desc) => {
                if desc.widget_key.is_none() {
                    desc.widget_key = Some(self.key.clone());
                }
                desc.enabled = desc.enabled && self.enabled;
                desc.actions = desc.actions.union(crate::widgets::SemanticsActions::FOCUS);
                desc
            }
            None => crate::widgets::SemanticsDesc::new(if self.button_id.is_some() {
                crate::widgets::AccessibilityRole::Button
            } else {
                crate::widgets::AccessibilityRole::Generic
            })
            .enabled(self.enabled)
            .widget_key(self.key.clone())
            .actions(crate::widgets::SemanticsActions::FOCUS),
        });
        if focused {
            view = view
                .outline(Color(30, 100, 220))
                .background(Color(230, 240, 255));
        }
        if self.enabled
            && let Some(id) = self.button_id
        {
            view.button = Some(id);
        }
        self.modifiers.apply(view)
    }
}
