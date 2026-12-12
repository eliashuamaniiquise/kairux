//! Custom vector-painting widget.
//!
//! Wraps a `CustomPaint` implementation into the view tree:
//! layout reserves the box reported by `measure()`, and at
//! composition time the engine records its `paint()` calls
//! through a `PaintSink` (see `crate::CustomPaint`). This is
//! the public way to draw arbitrary vector graphics — circles,
//! Bézier curves, transformed paths — with Kairux's own
//! rasterizer, instead of composing only built-in widgets.

use std::sync::Arc;

use crate::{Content, CustomPaint, View};

use super::Widget;

/// A widget whose content is painted by a `CustomPaint`.
pub struct Custom {
    paint: Arc<dyn CustomPaint>,
}

impl Custom {
    pub fn new(paint: Arc<dyn CustomPaint>) -> Self {
        Self { paint }
    }

    /// Convenience constructor from an owned painter value.
    pub fn from_paint<P: CustomPaint + 'static>(paint: P) -> Self {
        Self {
            paint: Arc::new(paint),
        }
    }
}

impl Widget for Custom {
    fn build(self) -> View {
        View::new(Content::Custom(self.paint))
    }
}
