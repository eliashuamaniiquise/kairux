use super::modifiers::{ViewModifiers, box_modifiers};
use super::Widget;
use crate::{BoxConstraints, Content, View};

/// Caja que acota el tamaño de su hijo con `BoxConstraints`
/// (píxeles lógicos): el tamaño medido se clampea a
/// `[min, max]` por eje y el contenido que exceda el máximo
/// queda recortado por los límites de la caja al pintar
/// (igual que un `SizedBox` más pequeño que su hijo).
pub struct ConstrainedBox {
    constraints: BoxConstraints,
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl ConstrainedBox {
    pub fn new(constraints: BoxConstraints) -> Self {
        Self {
            constraints,
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Fija el hijo; un segundo `child` lo sustituye.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        let c = self.constraints;
        let view = View::new(Content::Box {
            child: Box::new(child),
            width: None,
            height: None,
            min_width: (c.min_width > 0).then_some(c.min_width),
            max_width: c.max_width,
            min_height: (c.min_height > 0).then_some(c.min_height),
            max_height: c.max_height,
            halign: crate::HorizontalAlignment::Start,
            valign: crate::VerticalAlignment::Start,
        });
        self.modifiers.apply(view)
    }
}

impl Widget for ConstrainedBox {
    fn build(self) -> View {
        ConstrainedBox::build(self)
    }
}
