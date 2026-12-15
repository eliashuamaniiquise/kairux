//! `ScrollView` and `ScrollController` (M05.3): axis-aware scroll
//! containers with programmatic control and metrics. One canonical
//! scroll state lives in the `Frame`; this module owns the public
//! builder, the controller handle and the metrics snapshot type.

use super::{BuildContext, CtxWidget, Widget};
use crate::{ScrollId, View};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use crate::core::{ScrollDirection, ScrollPhysics};

/// Coarse activity of one scroll container (metrics surface).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollActivityState {
    #[default]
    Idle,
    Dragging,
    Ballistic,
    SpringBack,
    Programmatic,
}

/// Snapshot of one container's scroll geometry (M05.3 §13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMetrics {
    /// Logical offset in pixels (x, y), clamped range.
    pub offset: (f32, f32),
    /// Viewport extent in logical px (x, y).
    pub viewport_extent: (usize, usize),
    /// Content extent in logical px (x, y).
    pub content_extent: (usize, usize),
    /// Maximum logical offset per axis.
    pub max_offset: (f32, f32),
    /// Visual overscroll beyond the bounds (bouncing physics).
    pub overscroll: (f32, f32),
    pub direction: ScrollDirection,
    pub activity: ScrollActivityState,
}

impl ScrollMetrics {
    /// Primary-axis offset (y for vertical, x for horizontal).
    pub fn primary_offset(&self) -> f32 {
        match self.direction {
            ScrollDirection::Vertical => self.offset.1,
            ScrollDirection::Horizontal => self.offset.0,
        }
    }

    pub fn is_at_start(&self) -> bool {
        self.primary_offset() <= 0.0
    }

    pub fn is_at_end(&self) -> bool {
        self.primary_offset() >= self.max_offset_component()
    }

    pub fn max_offset_component(&self) -> f32 {
        match self.direction {
            ScrollDirection::Vertical => self.max_offset.1,
            ScrollDirection::Horizontal => self.max_offset.0,
        }
    }
}

/// One queued programmatic command (bounded queue, ADR-020).
pub(crate) enum ScrollCommand {
    JumpTo {
        x: f32,
        y: f32,
    },
    JumpPrimary {
        offset: f32,
    },
    ScrollBy {
        x: f32,
        y: f32,
    },
    AnimateTo {
        x: f32,
        y: f32,
        duration: Duration,
    },
    Stop,
    ScrollToStart,
    ScrollToEnd,
    EnsureVisible {
        offset: (f32, f32),
        extent: (f32, f32),
    },
}

pub(crate) const MAX_QUEUED_COMMANDS: usize = 64;

/// One registered metrics observer callback.
pub(crate) type MetricsObserver = Arc<dyn Fn(ScrollMetrics) + Send + Sync>;

/// Shared controller state. The runtime registry holds a strong
/// reference while the container is mounted; application handles
/// keep the same inner alive across rebuilds.
pub(crate) struct ScrollControllerInner {
    pub scroll_id: ScrollId,
    pub queue: Mutex<VecDeque<ScrollCommand>>,
    pub wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    pub observers: Mutex<Vec<MetricsObserver>>,
    pub last_published: Mutex<Option<ScrollMetrics>>,
}

impl ScrollControllerInner {
    fn enqueue(&self, command: ScrollCommand) {
        let wake;
        {
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if queue.len() < MAX_QUEUED_COMMANDS {
                queue.push_back(command);
            }
            wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
        }
        if let Some(wake) = wake {
            wake();
        }
    }

    pub(crate) fn publish(&self, metrics: ScrollMetrics) {
        let observers = {
            let mut last = self
                .last_published
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if *last == Some(metrics) {
                return;
            }
            *last = Some(metrics);
            self.observers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        };
        for observer in &observers {
            observer(metrics);
        }
    }
}

/// Programmatic handle for one scroll container (M05.3 ADR-020).
///
/// Clone it into component state, link it with
/// `ScrollView::controller(...)`, and issue commands from callbacks
/// or handlers. Commands queue (bounded) and drain at runtime
/// tick/flush boundaries; commands for an absent or replaced
/// container are dropped at drain, never delivered to a different
/// instance reusing the `ScrollId`.
#[derive(Clone)]
pub struct ScrollController {
    pub(crate) inner: Arc<ScrollControllerInner>,
}

impl ScrollController {
    pub fn new(scroll_id: ScrollId) -> Self {
        Self {
            inner: Arc::new(ScrollControllerInner {
                scroll_id,
                queue: Mutex::new(VecDeque::new()),
                wake: Mutex::new(None),
                observers: Mutex::new(Vec::new()),
                last_published: Mutex::new(None),
            }),
        }
    }

    pub fn scroll_id(&self) -> ScrollId {
        self.inner.scroll_id
    }

    /// Jumps both axes to a logical offset (clamped at drain).
    pub fn jump_to_xy(&self, x: f32, y: f32) {
        self.inner.enqueue(ScrollCommand::JumpTo { x, y });
    }

    /// Jumps the primary axis to an offset (other axis unchanged).
    pub fn jump_to(&self, offset: f32) {
        self.inner.enqueue(ScrollCommand::JumpPrimary { offset });
    }

    /// Relative immediate scroll by a logical delta.
    pub fn scroll_by_xy(&self, dx: f32, dy: f32) {
        self.inner.enqueue(ScrollCommand::ScrollBy { x: dx, y: dy });
    }

    /// Animated scroll to an offset over `duration` (ease-out cubic).
    pub fn animate_to_xy(&self, x: f32, y: f32, duration: Duration) {
        self.inner
            .enqueue(ScrollCommand::AnimateTo { x, y, duration });
    }

    /// Cancels the current ballistic/spring/programmatic activity.
    pub fn stop(&self) {
        self.inner.enqueue(ScrollCommand::Stop);
    }

    pub fn scroll_to_start(&self) {
        self.inner.enqueue(ScrollCommand::ScrollToStart);
    }

    pub fn scroll_to_end(&self) {
        self.inner.enqueue(ScrollCommand::ScrollToEnd);
    }

    /// Minimally scrolls so the content range
    /// `[offset, offset + extent]` becomes visible (per axis).
    pub fn ensure_visible(&self, offset: (f32, f32), extent: (f32, f32)) {
        self.inner
            .enqueue(ScrollCommand::EnsureVisible { offset, extent });
    }

    /// Registers a metrics observer; fires only on actual changes.
    pub fn observe_metrics(&self, callback: impl Fn(ScrollMetrics) + Send + Sync + 'static) {
        self.inner
            .observers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arc::new(callback));
    }
}

/// Axis-aware scroll container (M05.3).
///
/// `build(ctx)` registers the optional controller link with the
/// runtime; the pure `Widget::build` path returns the child view
/// without linking (documented: controllers require the context
/// form, exactly like other stateful widgets).
pub struct ScrollView {
    id: ScrollId,
    direction: ScrollDirection,
    physics: ScrollPhysics,
    controller: Option<ScrollController>,
    child: Option<View>,
}

impl ScrollView {
    pub fn new(id: ScrollId) -> Self {
        Self {
            id,
            direction: ScrollDirection::Vertical,
            physics: ScrollPhysics::Clamping,
            controller: None,
            child: None,
        }
    }

    pub fn direction(mut self, direction: ScrollDirection) -> Self {
        self.direction = direction;
        self
    }

    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = physics;
        self
    }

    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        if let Some(controller) = &self.controller {
            ctx.register_scroll_controller(self.id, controller.inner.clone());
        }
        let child = self.child.unwrap_or_else(|| crate::column([]));
        crate::scroll_view(self.id, self.direction, self.physics, child)
    }
}

impl Widget for ScrollView {
    fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        crate::scroll_view(self.id, self.direction, self.physics, child)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ScrollView::build(self, ctx)
    }
}
