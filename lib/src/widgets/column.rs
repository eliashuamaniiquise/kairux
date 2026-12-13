use super::modifiers::{ViewModifiers, stack_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::View;

/// Columna declarativa: pila vertical de hijos heterogéneos.
///
/// Los hijos se insertan ya construidos (`Widget::build` se
/// ejecuta al insertarlos) y se mueven al árbol final sin
/// clonaciones. `spacing`/`gap` delegan en el único `View::gap`.
pub struct Column {
    children: Vec<View>,
    modifiers: ViewModifiers,
}

impl Default for Column {
    fn default() -> Self {
        Self::new()
    }
}

impl Column {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            modifiers: ViewModifiers::default(),
        }
    }

    /// Añade un hijo (widget, `View` o componente personalizado).
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child.build());
        self
    }

    /// Añade una colección de hijos conservando su orden.
    pub fn children<W: Widget>(mut self, children: impl IntoIterator<Item = W>) -> Self {
        self.children
            .extend(children.into_iter().map(Widget::build));
        self
    }

    /// Adds a context-built child (Phase M01): stateful
    /// widgets (Slider, TextField, Animated*, …) compose
    /// here without manual pre-building with `ctx`.
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.children.push(child.build_with_context(ctx));
        self
    }

    /// Adds a collection of context-built children.
    pub fn children_ctx<W: CtxWidget>(
        mut self,
        ctx: &mut BuildContext,
        children: impl IntoIterator<Item = W>,
    ) -> Self {
        self.children
            .extend(children.into_iter().map(|c| c.build_with_context(ctx)));
        self
    }

    stack_modifiers!();

    pub fn build(self) -> View {
        self.modifiers.apply(crate::column(self.children))
    }
}

impl Widget for Column {
    fn build(self) -> View {
        Column::build(self)
    }
}

/// Fila declarativa: pila horizontal de hijos heterogéneos.
pub struct Row {
    children: Vec<View>,
    modifiers: ViewModifiers,
}

impl Default for Row {
    fn default() -> Self {
        Self::new()
    }
}

impl Row {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            modifiers: ViewModifiers::default(),
        }
    }

    /// Añade un hijo (widget, `View` o componente personalizado).
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child.build());
        self
    }

    /// Añade una colección de hijos conservando su orden.
    pub fn children<W: Widget>(mut self, children: impl IntoIterator<Item = W>) -> Self {
        self.children
            .extend(children.into_iter().map(Widget::build));
        self
    }

    /// Adds a context-built child (Phase M01): stateful
    /// widgets (Slider, TextField, Animated*, …) compose
    /// here without manual pre-building with `ctx`.
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.children.push(child.build_with_context(ctx));
        self
    }

    /// Adds a collection of context-built children.
    pub fn children_ctx<W: CtxWidget>(
        mut self,
        ctx: &mut BuildContext,
        children: impl IntoIterator<Item = W>,
    ) -> Self {
        self.children
            .extend(children.into_iter().map(|c| c.build_with_context(ctx)));
        self
    }

    stack_modifiers!();

    pub fn build(self) -> View {
        self.modifiers.apply(crate::row(self.children))
    }
}

impl Widget for Row {
    fn build(self) -> View {
        Row::build(self)
    }
}
