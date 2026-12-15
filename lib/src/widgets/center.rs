use super::{BuildContext, CtxWidget, Widget};
use crate::{Content, HorizontalAlignment, VerticalAlignment, View};

/// Centers a child within the space assigned to it by its parent.
pub struct Center {
    child: View,
}

impl Center {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: child.build(),
        }
    }

    /// Centers a context-built (stateful) child (Phase M01).
    pub fn child_ctx(ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        Self {
            child: child.build_with_context(ctx),
        }
    }

    pub fn build(self) -> View {
        View::new(Content::Box {
            child: Box::new(self.child),
            width: crate::core::pack_len(None),
            height: crate::core::pack_len(None),
            min_width: crate::core::pack_len(None),
            max_width: crate::core::pack_len(None),
            min_height: crate::core::pack_len(None),
            max_height: crate::core::pack_len(None),
            halign: HorizontalAlignment::Center,
            valign: VerticalAlignment::Center,
        })
    }
}

impl From<Center> for View {
    fn from(widget: Center) -> Self {
        widget.build()
    }
}

impl Widget for Center {
    fn build(self) -> View {
        Center::build(self)
    }
}

/// Short form for building a `Center`.
pub fn center(child: View) -> View {
    Center::new(child).build()
}
