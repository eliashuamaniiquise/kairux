//! `ScrollBar` (M05.3): thumb presentation driven by the metrics
//! snapshot of its container. It owns no scroll state of its own —
//! dragging the thumb issues primary-axis jumps through the linked
//! `ScrollController`.

use super::scroll_view::ScrollController;
use super::{BuildContext, Column, Row, SizedBox, Widget, WidgetKey};
use crate::core::ScrollDirection;
use crate::{Button, ButtonId, ScrollId, View};

/// Scrollbar for one container (M05.3 §22).
///
/// The context build is required: geometry comes from the metrics
/// snapshot installed by the runtime. `thumb_id` + `controller`
/// enable thumb dragging; without them the bar is display-only.
/// Maximum offset used while dragging is the build-time snapshot
/// (rebuilt bars refresh it).
pub struct ScrollBar {
    id: ScrollId,
    direction: ScrollDirection,
    thumb_id: Option<ButtonId>,
    controller: Option<ScrollController>,
    length: Option<usize>,
}

const THUMB_MIN_LEN: usize = 24;
const THUMB_THICKNESS: usize = 12;

impl ScrollBar {
    pub fn new(id: ScrollId) -> Self {
        Self {
            id,
            direction: ScrollDirection::Vertical,
            thumb_id: None,
            controller: None,
            length: None,
        }
    }

    pub fn direction(mut self, direction: ScrollDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Button identity of the draggable thumb.
    pub fn thumb_id(mut self, id: ButtonId) -> Self {
        self.thumb_id = Some(id);
        self
    }

    /// Controller that thumb drags drive.
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Track length in logical px (default: viewport extent).
    pub fn length(mut self, length: usize) -> Self {
        self.length = Some(length);
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let Some(metrics) = ctx.scroll_metrics(self.id) else {
            return Column::new().build();
        };
        let track_len = self.length.unwrap_or_else(|| match self.direction {
            ScrollDirection::Vertical => metrics.viewport_extent.1,
            ScrollDirection::Horizontal => metrics.viewport_extent.0,
        });
        let viewport_primary = match self.direction {
            ScrollDirection::Vertical => metrics.viewport_extent.1,
            ScrollDirection::Horizontal => metrics.viewport_extent.0,
        };
        let content_primary = match self.direction {
            ScrollDirection::Vertical => metrics.content_extent.1,
            ScrollDirection::Horizontal => metrics.content_extent.0,
        };
        let max_offset = metrics.max_offset_component();
        if track_len == 0 || content_primary == 0 || max_offset <= 0.0 {
            return match self.direction {
                ScrollDirection::Vertical => SizedBox::new().size(THUMB_THICKNESS, track_len).build(),
                ScrollDirection::Horizontal => {
                    SizedBox::new().size(track_len, THUMB_THICKNESS).build()
                }
            };
        }
        let thumb_len = ((track_len as f64 * viewport_primary as f64 / content_primary as f64)
            .round() as usize)
            .clamp(THUMB_MIN_LEN.min(track_len), track_len);
        let travel = track_len.saturating_sub(thumb_len);
        let thumb_pos = (metrics.primary_offset() / max_offset * travel as f32).round() as usize;
        let thumb_pos = thumb_pos.min(travel);

        // Optional thumb drag: a pan detector on the thumb drives
        // primary-axis jumps proportional to total displacement
        // from the drag start (build-time metrics snapshot).
        let thumb_drag = match &self.controller {
            Some(controller) => {
                let controller = controller.clone();
                let direction = self.direction;
                let start_offset = metrics.primary_offset();
                let max_offset_drag = max_offset;
                let track_len_f = track_len as f32;
                Some(move |event: &super::GestureEvent| {
                    let displacement = match direction {
                        ScrollDirection::Vertical => event.total_displacement.1,
                        ScrollDirection::Horizontal => event.total_displacement.0,
                    };
                    let ratio = if track_len_f > 0.0 {
                        displacement / track_len_f
                    } else {
                        0.0
                    };
                    controller.jump_to(start_offset + ratio * max_offset_drag);
                })
            }
            None => None,
        };

        let thumb = match self.thumb_id {
            Some(id) => Button::new("").id(id),
            None => Button::new(""),
        };
        let thumb_inner = match self.direction {
            ScrollDirection::Vertical => SizedBox::new()
                .size(THUMB_THICKNESS, thumb_len)
                .child(thumb)
                .build(),
            ScrollDirection::Horizontal => SizedBox::new()
                .size(thumb_len, THUMB_THICKNESS)
                .child(thumb)
                .build(),
        };
        let thumb_view = match thumb_drag {
            Some(on_pan_update) => super::GestureDetector::new()
                .key(WidgetKey::new(
                    "scrollbar-thumb",
                    self.id.0.to_string(),
                ))
                .on_pan_update(on_pan_update)
                .child(thumb_inner)
                .build(ctx),
            None => thumb_inner,
        };
        match self.direction {
            ScrollDirection::Vertical => Column::new()
                .child(SizedBox::new().height(thumb_pos))
                .child(thumb_view)
                .build(),
            ScrollDirection::Horizontal => Row::new()
                .child(SizedBox::new().width(thumb_pos))
                .child(thumb_view)
                .build(),
        }
    }
}

impl Widget for ScrollBar {
    /// Pure build has no metrics snapshot; renders nothing.
    /// Use the context build (`build(ctx)` / `ui!(ctx; …)`).
    fn build(self) -> View {
        Column::new().build()
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ScrollBar::build(self, ctx)
    }
}
