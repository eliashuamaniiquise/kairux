//! Vocabulario declarativo sobre el árbol y el layout de Kairux.
use crate::{Content, View};
pub use crate::{button, column, row, row_or_column, typography as text, vertical_scroll};

mod center;
mod text;

pub use center::{Center, center};
pub use text::Text;

/// Contenedor decorable con los modificadores de View.
pub fn container(child: View) -> View {
    column([child]).stretch()
}

/// Reserva dimensiones opcionales. Con `None`, usa el tamaño del hijo en ese eje.
pub fn sized_box(width: Option<usize>, height: Option<usize>, child: Option<View>) -> View {
    View::new(Content::Box {
        child: Box::new(child.unwrap_or_else(|| column([]))),
        width,
        height,
        center: false,
    })
}

/// Pide una parte del espacio restante del eje principal.
pub fn expanded(child: View) -> View {
    child.flex(1)
}

/// Revela verticalmente el hijo sin cambiar su ancho medido. Los hermanos se
/// colocan con la altura revelada y el contenido oculto queda fuera de los clics.
pub fn reveal(progress: u16, child: View) -> View {
    View::new(Content::Reveal(progress, Box::new(child)))
}
