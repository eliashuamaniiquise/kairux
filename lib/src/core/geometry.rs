//! Primitivas geométricas de orientación del layout.
//!
//! Hoy el único concepto geométrico compartido entre la
//! representación declarativa (`core::view`) y la disposición
//! (`frame`) es el eje principal de un contenedor. No hay tipos
//! públicos de punto o rectángulo: el motor trabaja con píxeles
//! lógicos enteros y rectángulos privados de pintura.

/// Distribución de los hijos a lo largo del eje principal de
/// una pila cuando sobra espacio (sin `flex` que lo consuma).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MainAxisAlignment {
    /// Pegados al principio (comportamiento histórico).
    #[default]
    Start,
    /// Grupo centrado; el residuo impar queda al final.
    Center,
    /// Pegados al final.
    End,
    /// Espacio entre hijos; con un hijo equivale a `Start`.
    SpaceBetween,
    /// Espacio alrededor de cada hijo (mitad a cada lado).
    SpaceAround,
    /// Espacios iguales entre y alrededor de los hijos.
    SpaceEvenly,
}

/// Posición de cada hijo en el eje transversal de una pila.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CrossAxisAlignment {
    /// Al principio (comportamiento histórico sin `stretch`).
    #[default]
    Start,
    /// Centrado en el eje transversal.
    Center,
    /// Al final del eje transversal.
    End,
    /// Estirado a todo el eje transversal (= `View::stretch`).
    Stretch,
}

/// Alineación horizontal de un hijo dentro de una caja (`Align`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HorizontalAlignment {
    #[default]
    Start,
    Center,
    End,
}

/// Alineación vertical de un hijo dentro de una caja (`Align`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VerticalAlignment {
    #[default]
    Start,
    Center,
    End,
}

/// Restricciones de tamaño en píxeles lógicos para un contenedor.
///
/// `None` en un máximo significa «sin límite explícito» (el
/// tamaño lo decide el hijo o el espacio disponible), nunca un
/// infinito aritmético: las resoluciones son saturantes.
/// Rangos imposibles (`max < min`) se resuelven en el
/// constructor_normalizando el máximo al mínimo (gana `min`),
/// así que una instancia construida con `new` siempre cumple
/// `min ≤ max` cuando hay máximo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxConstraints {
    pub min_width: usize,
    pub max_width: Option<usize>,
    pub min_height: usize,
    pub max_height: Option<usize>,
}

impl Default for BoxConstraints {
    fn default() -> Self {
        Self::unbounded()
    }
}

impl BoxConstraints {
    /// Construye normalizando rangos imposibles (gana el mínimo).
    pub fn new(
        min_width: usize,
        max_width: Option<usize>,
        min_height: usize,
        max_height: Option<usize>,
    ) -> Self {
        Self {
            min_width,
            max_width: max_width.map(|max| max.max(min_width)),
            min_height,
            max_height: max_height.map(|max| max.max(min_height)),
        }
    }

    /// Sin mínimos ni máximos: el tamaño lo decide el contenido.
    pub fn unbounded() -> Self {
        Self {
            min_width: 0,
            max_width: None,
            min_height: 0,
            max_height: None,
        }
    }

    /// Tamaño exacto en ambos ejes.
    pub fn exact(width: usize, height: usize) -> Self {
        Self {
            min_width: width,
            max_width: Some(width),
            min_height: height,
            max_height: Some(height),
        }
    }

    /// Solo máximos (mínimos a cero).
    pub fn max(max_width: usize, max_height: usize) -> Self {
        Self::new(0, Some(max_width), 0, Some(max_height))
    }

    /// Reducir `value` a `[min_width, max_width]` saturando.
    pub fn clamp_width(&self, value: usize) -> usize {
        let value = match self.max_width {
            Some(max) => value.min(max),
            None => value,
        };
        value.max(self.min_width)
    }

    /// Reducir `value` a `[min_height, max_height]` saturando.
    pub fn clamp_height(&self, value: usize) -> usize {
        let value = match self.max_height {
            Some(max) => value.min(max),
            None => value,
        };
        value.max(self.min_height)
    }

    pub fn is_width_exact(&self) -> bool {
        self.max_width == Some(self.min_width)
    }

    pub fn is_height_exact(&self) -> bool {
        self.max_height == Some(self.min_height)
    }

    /// Removes fixed padding from both axes (saturating,
    /// ranges re-normalized so `min <= max` still holds and
    /// an exact size stays exact at the reduced value).
    pub fn deflate(self, horizontal: usize, vertical: usize) -> Self {
        Self::new(
            self.min_width.saturating_sub(horizontal),
            self.max_width.map(|max| {
                max.saturating_sub(horizontal)
                    .max(self.min_width.saturating_sub(horizontal))
            }),
            self.min_height.saturating_sub(vertical),
            self.max_height.map(|max| {
                max.saturating_sub(vertical)
                    .max(self.min_height.saturating_sub(vertical))
            }),
        )
    }
}

/// Per-side padding in logical pixels (Phase 07H.2).
///
/// Used as the minimum padding of `SafeArea` sides and as a
/// general asymmetric-inset value. Unlike `WindowInsets`
/// (host-reported, fractional), these are app-chosen minimums
/// in whole logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgePadding {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl EdgePadding {
    pub const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    pub const fn new(left: usize, top: usize, right: usize, bottom: usize) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn all(value: usize) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }

    pub const fn symmetric(horizontal: usize, vertical: usize) -> Self {
        Self {
            left: horizontal,
            top: vertical,
            right: horizontal,
            bottom: vertical,
        }
    }

    pub fn horizontal_total(&self) -> usize {
        self.left.saturating_add(self.right)
    }

    pub fn vertical_total(&self) -> usize {
        self.top.saturating_add(self.bottom)
    }

    pub fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }
}

/// What happens when a node's content exceeds the rect the
/// layout allocated for it (Phase 07H.2 overflow policies).
///
/// - `Visible` (default, historical behavior): overflow
///   paints outside the allocated rect, subject only to
///   ancestor clips (Box/Scroll/Reveal/viewport). The debug
///   overflow inspector reports it.
/// - `Clip`: the subtree is clipped to the allocated rect;
///   the inspector still reports the clipped amount.
/// - `Allow`: overflow paints outside and is never reported
///   (intentional bleed, badges, caret/extensions).
///
/// Scrollable content is not overflow: nodes inside a
/// `VerticalScroll` are exempt from reporting, as are
/// overlay-stack layers above the base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowPolicy {
    #[default]
    Visible,
    Clip,
    Allow,
}

/// Eje principal a lo largo del cual se disponen los hijos.
#[derive(Clone, Copy)]
pub(crate) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    /// Reordena `(a lo largo, a lo ancho)` según el eje.
    pub(crate) fn orient(self, along: usize, across: usize) -> (usize, usize) {
        match self {
            Self::Horizontal => (along, across),
            Self::Vertical => (across, along),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orient_maps_along_and_across() {
        assert_eq!(Axis::Horizontal.orient(10, 3), (10, 3));
        assert_eq!(Axis::Vertical.orient(10, 3), (3, 10));
    }
}
