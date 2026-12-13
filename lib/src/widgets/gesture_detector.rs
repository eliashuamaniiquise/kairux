//! `GestureDetector` (M05.2): a layout-transparent wrapper that
//! registers gesture recognizers for its child subtree with the
//! runtime arena. The child view is returned unchanged except for
//! detector markers the compositor turns into hit areas.

use super::{BuildContext, CtxWidget, Widget, WidgetKey};
use crate::runtime::{PointerDevice, PointerId};
use crate::View;
use std::time::Duration;

/// Typed data delivered to gesture callbacks (M05.2).
///
/// Positions are logical pixels. For single-contact gestures,
/// `position` is the contact point (f32 for focal computations,
/// integral values for single contacts); for collective scale and
/// rotation events it is the focal point (contact midpoint).
/// `delta` is movement since the previous event, while
/// `total_displacement` is measured from `start_position`.
/// `velocity` is the bounded-estimator output in logical px/s.
/// `scale` is relative span (1.0 for single contacts and at
/// collective start); `rotation` is accumulated radians and
/// `rotation_delta` the incremental radians of this event.
#[derive(Debug, Clone, PartialEq)]
pub struct GestureEvent {
    pub pointer: PointerId,
    pub device: PointerDevice,
    pub position: (f32, f32),
    pub start_position: (f32, f32),
    pub delta: (f32, f32),
    pub total_displacement: (f32, f32),
    pub velocity: (f32, f32),
    pub time_us: u64,
    pub scale: f32,
    pub rotation: f32,
    pub rotation_delta: f32,
    pub contact_count: usize,
}

/// Callback family stored per detector binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GestureCallbackKind {
    Tap,
    DoubleTap,
    LongPress,
    DragStart,
    DragUpdate,
    DragEnd,
    PanStart,
    PanUpdate,
    PanEnd,
    ScaleStart,
    ScaleUpdate,
    ScaleEnd,
    RotationStart,
    RotationUpdate,
    RotationEnd,
    Cancel,
}

/// Owned gesture callback: runs on the dispatching thread with no
/// registry locks held; panics propagate like click callbacks.
pub(crate) type GestureCallback = Box<dyn FnMut(&GestureEvent) + Send>;

/// Which recognizers a detector asked for (presence flags).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct DetectorKinds {
    pub tap: bool,
    pub double_tap: bool,
    pub long_press: bool,
    pub drag: bool,
    pub pan: bool,
    pub scale: bool,
    pub rotation: bool,
    pub cancel: bool,
    pub long_press_duration: Option<Duration>,
}

/// Wraps a child subtree with gesture recognition (M05.2).
///
/// The wrapper does not change layout: it returns the child view
/// stamped with this detector's key. At build time (context form)
/// the configured callbacks register with the runtime arena under
/// the detector identity; inner controls keep priority (innermost
/// wins), and a detector only receives events for contacts whose
/// initial hit path includes it.
///
/// Identity: `key(...)` when given; otherwise
/// `local_key("gesture-detector")` under the current component
/// scope, so repeated instances in one scope need explicit keys.
///
/// ```
/// use kairux::prelude::*;
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicUsize, Ordering};
/// pub fn detector(ctx: &mut BuildContext, taps: Arc<AtomicUsize>) -> View {
///     GestureDetector::new()
///         .key(ctx.local_key("box"))
///         .on_tap(move |_event| {
///             taps.fetch_add(1, Ordering::SeqCst);
///         })
///         .child(Text::new("Tap me"))
///         .build(ctx)
/// }
/// ```
pub struct GestureDetector {
    key: Option<WidgetKey>,
    child: Option<View>,
    on_tap: Option<GestureCallback>,
    on_double_tap: Option<GestureCallback>,
    on_long_press: Option<GestureCallback>,
    on_drag_start: Option<GestureCallback>,
    on_drag_update: Option<GestureCallback>,
    on_drag_end: Option<GestureCallback>,
    on_pan_start: Option<GestureCallback>,
    on_pan_update: Option<GestureCallback>,
    on_pan_end: Option<GestureCallback>,
    on_scale_start: Option<GestureCallback>,
    on_scale_update: Option<GestureCallback>,
    on_scale_end: Option<GestureCallback>,
    on_rotation_start: Option<GestureCallback>,
    on_rotation_update: Option<GestureCallback>,
    on_rotation_end: Option<GestureCallback>,
    on_cancel: Option<GestureCallback>,
    long_press_duration: Option<Duration>,
}

const DEFAULT_KEY_NAME: &str = "gesture-detector";

impl GestureDetector {
    pub fn new() -> Self {
        Self {
            key: None,
            child: None,
            on_tap: None,
            on_double_tap: None,
            on_long_press: None,
            on_drag_start: None,
            on_drag_update: None,
            on_drag_end: None,
            on_pan_start: None,
            on_pan_update: None,
            on_pan_end: None,
            on_scale_start: None,
            on_scale_update: None,
            on_scale_end: None,
            on_rotation_start: None,
            on_rotation_update: None,
            on_rotation_end: None,
            on_cancel: None,
            long_press_duration: None,
        }
    }

    /// Explicit detector identity (required for several instances
    /// in one component scope).
    pub fn key(mut self, key: WidgetKey) -> Self {
        self.key = Some(key);
        self
    }

    /// Pure child subtree.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    /// Context-built child subtree (stateful children).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    pub fn on_tap(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_tap = Some(Box::new(callback));
        self
    }

    /// Double tap: defers a configured `on_tap` until the runtime
    /// double-tap window resolves (ADR-015). Without `on_tap`, only
    /// the double tap fires.
    pub fn on_double_tap(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_double_tap = Some(Box::new(callback));
        self
    }

    pub fn on_long_press(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_long_press = Some(Box::new(callback));
        self
    }

    /// Hold duration for long press (runtime default otherwise).
    pub fn long_press_duration(mut self, duration: Duration) -> Self {
        self.long_press_duration = Some(duration);
        self
    }

    /// Axis-locked drag (either axis locks on first dominant travel).
    pub fn on_drag_start(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_drag_start = Some(Box::new(callback));
        self
    }

    pub fn on_drag_update(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_drag_update = Some(Box::new(callback));
        self
    }

    pub fn on_drag_end(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_drag_end = Some(Box::new(callback));
        self
    }

    /// Free pan (any direction claims).
    pub fn on_pan_start(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_pan_start = Some(Box::new(callback));
        self
    }

    pub fn on_pan_update(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_pan_update = Some(Box::new(callback));
        self
    }

    pub fn on_pan_end(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_pan_end = Some(Box::new(callback));
        self
    }

    pub fn on_scale_start(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_scale_start = Some(Box::new(callback));
        self
    }

    pub fn on_scale_update(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_scale_update = Some(Box::new(callback));
        self
    }

    pub fn on_scale_end(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_scale_end = Some(Box::new(callback));
        self
    }

    /// Rotation in radians (accumulated in `GestureEvent::rotation`).
    pub fn on_rotation_start(
        mut self,
        callback: impl FnMut(&GestureEvent) + Send + 'static,
    ) -> Self {
        self.on_rotation_start = Some(Box::new(callback));
        self
    }

    pub fn on_rotation_update(
        mut self,
        callback: impl FnMut(&GestureEvent) + Send + 'static,
    ) -> Self {
        self.on_rotation_update = Some(Box::new(callback));
        self
    }

    pub fn on_rotation_end(
        mut self,
        callback: impl FnMut(&GestureEvent) + Send + 'static,
    ) -> Self {
        self.on_rotation_end = Some(Box::new(callback));
        self
    }

    /// Fired when an accepted detector gesture is cancelled
    /// (never for gestures that were rejected before starting).
    pub fn on_cancel(mut self, callback: impl FnMut(&GestureEvent) + Send + 'static) -> Self {
        self.on_cancel = Some(Box::new(callback));
        self
    }

    /// Registers this detector with the runtime and returns the
    /// child view stamped with its key. With no callbacks set this
    /// is a pure passthrough (no marker, no registration).
    pub fn build(mut self, ctx: &mut BuildContext) -> View {
        let child = self.child.take().unwrap_or_else(|| crate::column([]));
        let mut handlers: Vec<(GestureCallbackKind, GestureCallback)> = Vec::new();
        let mut kinds = DetectorKinds {
            long_press_duration: self.long_press_duration,
            ..DetectorKinds::default()
        };
        macro_rules! take_handler {
            ($field:ident, $kind:expr, $flag:ident) => {
                if let Some(handler) = self.$field.take() {
                    kinds.$flag = true;
                    handlers.push(($kind, handler));
                }
            };
        }
        take_handler!(on_tap, GestureCallbackKind::Tap, tap);
        take_handler!(on_double_tap, GestureCallbackKind::DoubleTap, double_tap);
        take_handler!(on_long_press, GestureCallbackKind::LongPress, long_press);
        take_handler!(on_drag_start, GestureCallbackKind::DragStart, drag);
        take_handler!(on_drag_update, GestureCallbackKind::DragUpdate, drag);
        take_handler!(on_drag_end, GestureCallbackKind::DragEnd, drag);
        take_handler!(on_pan_start, GestureCallbackKind::PanStart, pan);
        take_handler!(on_pan_update, GestureCallbackKind::PanUpdate, pan);
        take_handler!(on_pan_end, GestureCallbackKind::PanEnd, pan);
        take_handler!(on_scale_start, GestureCallbackKind::ScaleStart, scale);
        take_handler!(on_scale_update, GestureCallbackKind::ScaleUpdate, scale);
        take_handler!(on_scale_end, GestureCallbackKind::ScaleEnd, scale);
        take_handler!(on_rotation_start, GestureCallbackKind::RotationStart, rotation);
        take_handler!(on_rotation_update, GestureCallbackKind::RotationUpdate, rotation);
        take_handler!(on_rotation_end, GestureCallbackKind::RotationEnd, rotation);
        take_handler!(on_cancel, GestureCallbackKind::Cancel, cancel);
        if handlers.is_empty() {
            return child;
        }
        let key = self
            .key
            .clone()
            .unwrap_or_else(|| ctx.local_key(DEFAULT_KEY_NAME));
        ctx.register_detector(key.clone(), kinds, handlers);
        let mut child = child;
        if !child.gesture_detectors.contains(&key) {
            child.gesture_detectors.push(key);
        }
        child
    }
}

impl Widget for GestureDetector {
    /// Pure build: returns the child unchanged. Callbacks only
    /// register through the context build (`build` / `ui!(ctx; …)`).
    fn build(self) -> View {
        self.child.unwrap_or_else(|| crate::column([]))
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        GestureDetector::build(self, ctx)
    }
}
