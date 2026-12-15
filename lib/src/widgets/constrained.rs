use super::Widget;
use super::modifiers::{ViewModifiers, box_modifiers};
use crate::{BoxConstraints, Content, View};

/// Box that bounds its child with `BoxConstraints`
/// (logical px): the measured size clamps to `[min, max]`
/// per axis and content past the maximum is clipped at
/// paint time (like a smaller `SizedBox`).
///
/// Precedence (LAY-21, Phase M03): when ranges conflict
/// the **minimum wins** over both the maximum and any
/// explicit size (`BoxConstraints::new` normalization).
/// Explicit `SizedBox` dimensions on this box are
/// content-box (padding is added on top), while
/// `View::width/height` (M03 `Length`) are outer sizes —
/// see `docs/modernization/layout-contract.md`.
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
            width: crate::core::pack_len(None),
            height: crate::core::pack_len(None),
            min_width: crate::core::pack_len((c.min_width > 0).then_some(c.min_width)),
            max_width: crate::core::pack_len(c.max_width),
            min_height: crate::core::pack_len((c.min_height > 0).then_some(c.min_height)),
            max_height: crate::core::pack_len(c.max_height),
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
