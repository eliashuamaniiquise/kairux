use super::Widget;
use crate::{Content, HorizontalAlignment, VerticalAlignment, View};

/// Centra un hijo dentro del espacio que le asigna su padre.
pub struct Center {
    child: View,
}

impl Center {
    pub fn new(child: View) -> Self {
        Self { child }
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
