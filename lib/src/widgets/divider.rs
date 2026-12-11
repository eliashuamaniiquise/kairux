use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Column, Expanded, Row, SizedBox, Widget};
use crate::{Color, View};

/// Línea divisoria de 1 px lógico por defecto.
///
/// Horizontal (defecto): llena el ancho que su padre le
/// asigna —en una `Column` con `stretch` (o cualquier padre que
/// le dé ancho definido)— y mide `thickness` de alto. Vertical:
/// llena el alto asignado en una `Row` con `stretch` y mide
/// `thickness` de ancho. `margin` interioriza la línea con
/// espaciadores transparentes en los cuatro lados.
pub struct Divider {
    vertical: bool,
    thickness: usize,
    color: Color,
    margin: usize,
    modifiers: ViewModifiers,
}

impl Default for Divider {
    fn default() -> Self {
        Self::new()
    }
}

impl Divider {
    pub fn new() -> Self {
        Self {
            vertical: false,
            thickness: 1,
            color: Color(150, 150, 150),
            margin: 0,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn vertical() -> Self {
        Self {
            vertical: true,
            ..Self::new()
        }
    }

    /// Grosor en píxeles lógicos (mínimo efectivo: 1).
    pub fn thickness(mut self, thickness: usize) -> Self {
        self.thickness = thickness.max(1);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Inset uniforme alrededor de la línea.
    pub fn margin(mut self, margin: usize) -> Self {
        self.margin = margin;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let line = if self.vertical {
            SizedBox::new().width(self.thickness)
        } else {
            SizedBox::new().height(self.thickness)
        }
        .background(self.color)
        .build();
        // El margen se construye con espaciadores transparentes:
        // un Padding no serviría porque el fondo se pinta hasta
        // el borde de la caja (el padding queda bajo el fondo).
        let line = if self.margin == 0 {
            line
        } else if self.vertical {
            Row::new()
                .stretch()
                .child(SizedBox::new().width(self.margin))
                .child(
                    Column::new()
                        .child(SizedBox::new().height(self.margin))
                        .child(Expanded::new(line))
                        .child(SizedBox::new().height(self.margin)),
                )
                .child(SizedBox::new().width(self.margin))
                .build()
        } else {
            Column::new()
                .stretch()
                .child(SizedBox::new().height(self.margin))
                .child(
                    Row::new()
                        .child(SizedBox::new().width(self.margin))
                        .child(Expanded::new(line))
                        .child(SizedBox::new().width(self.margin)),
                )
                .child(SizedBox::new().height(self.margin))
                .build()
        };
        self.modifiers.apply(line)
    }
}

impl Widget for Divider {
    fn build(self) -> View {
        Divider::build(self)
    }
}
