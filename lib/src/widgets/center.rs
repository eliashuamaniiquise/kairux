use crate::{Content, View};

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
            center: true,
        })
    }
}

impl From<Center> for View {
    fn from(widget: Center) -> Self {
        widget.build()
    }
}

/// Forma breve de construir un `Center`.
pub fn center(child: View) -> View {
    Center::new(child).build()
}
