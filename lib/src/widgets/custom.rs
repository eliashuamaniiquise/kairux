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
    semantics: Option<crate::widgets::SemanticsDesc>,
}

impl Custom {
    pub fn new(paint: Arc<dyn CustomPaint>) -> Self {
        Self {
            paint,
            semantics: None,
        }
    }

    /// Accessibility descriptor for custom-painted
    /// content (Phase 07G); without it the content stays
    /// decorative and out of the semantics tree.
    pub fn semantics(mut self, desc: crate::widgets::SemanticsDesc) -> Self {
        self.semantics = Some(desc);
        self
    }

    /// Convenience constructor from an owned painter value.
    pub fn from_paint<P: CustomPaint + 'static>(paint: P) -> Self {
        Self {
            paint: Arc::new(paint),
            semantics: None,
        }
    }
}

impl Widget for Custom {
    fn build(self) -> View {
        let view = View::new(Content::Custom(self.paint));
        match self.semantics {
            Some(desc) => view.semantics(desc),
            None => view,
        }
    }
}
