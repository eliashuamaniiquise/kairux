use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Column, Expanded, Row, SizedBox, Widget};
use crate::{Color, View};

/// Divider line, 1 logical px by default.
///
/// Horizontal (default): fills the width assigned by its
/// parent — in a `Column` with `stretch` (or any parent
/// that gives it a definite width) — and measures
/// `thickness` in height. Vertical: fills the assigned
/// height in a `Row` with `stretch` and measures
/// `thickness` in width. `margin` insets the line with
/// transparent spacers on all four sides.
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

    /// Thickness in logical pixels (effective minimum: 1).
    pub fn thickness(mut self, thickness: usize) -> Self {
        self.thickness = thickness.max(1);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Uniform inset around the line.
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
        // The margin is built with transparent spacers: a
        // Padding would not work because the background is
        // painted to the edge of the box (the padding would
        // sit under the background).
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
