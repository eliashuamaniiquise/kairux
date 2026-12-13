use super::{BuildContext, CtxWidget, Widget};
use crate::{Content, HorizontalAlignment, VerticalAlignment, View};

/// Centra un hijo dentro del espacio que le asigna su padre.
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
            width: None,
            height: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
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

/// Forma breve de construir un `Center`.
pub fn center(child: View) -> View {
    Center::new(child).build()
}
