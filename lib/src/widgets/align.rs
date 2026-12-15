use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::{Content, HorizontalAlignment, VerticalAlignment, View};

/// Places a single child within the space assigned to it by
/// its parent according to `horizontal`/`vertical`.
///
/// The box adopts the size assigned by its parent (root,
/// `flex`, `stretch`, or a `SizedBox`): without extra space
/// assigned, the child keeps its natural size and alignment
/// has no observable effect. It is the generalization of
/// `Center` (which is `Align` centered on both axes).
pub struct Align {
    child: Option<View>,
    horizontal: HorizontalAlignment,
    vertical: VerticalAlignment,
    modifiers: ViewModifiers,
}

impl Align {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: Some(child.build()),
            horizontal: HorizontalAlignment::Start,
            vertical: VerticalAlignment::Start,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Replaces the child with a context-built (stateful)
    /// one (Phase M01 single-child semantics).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    /// Shortcut equivalent to centering on both axes.
    pub fn center(child: impl Widget) -> Self {
        Self::new(child)
            .horizontal(HorizontalAlignment::Center)
            .vertical(VerticalAlignment::Center)
    }

    pub fn horizontal(mut self, alignment: HorizontalAlignment) -> Self {
        self.horizontal = alignment;
        self
    }

    pub fn vertical(mut self, alignment: VerticalAlignment) -> Self {
        self.vertical = alignment;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        let view = View::new(Content::Box {
            child: Box::new(child),
            width: crate::core::pack_len(None),
            height: crate::core::pack_len(None),
            min_width: crate::core::pack_len(None),
            max_width: crate::core::pack_len(None),
            min_height: crate::core::pack_len(None),
            max_height: crate::core::pack_len(None),
            halign: self.horizontal,
            valign: self.vertical,
        });
        self.modifiers.apply(view)
    }
}

impl Widget for Align {
    fn build(self) -> View {
        Align::build(self)
    }
}
