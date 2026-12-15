//! Núcleo arquitectónico de Kairux: tipos fundamentales sin
//! dependencia de `Frame`, de las plataformas nativas ni de
//! widgets concretos.
//!
//! La dirección de dependencias es:
//! `core → typography` (solo para `TextStyle`/`FontFamily` en la
//! representación declarativa de vistas), y el resto de capas
//! (`frame`, `widgets`, `material`, `app`, plataformas) dependen
//! del núcleo a través de la fachada pública de `lib.rs`.
//! Typography no depende del núcleo: es una hoja sobre `std`.

mod color;
mod effects;
mod geometry;
mod paint;
mod semantics;
mod vector;
mod view;

pub use color::{BlendMode, Color, ColorA, Premultiplied};
pub use effects::{ImageFilter, LayerOptions, OpacityMask};
pub use geometry::{
    BoxConstraints, CrossAxisAlignment, EdgePadding, HorizontalAlignment, Insets, Length,
    MainAxisAlignment, OverflowPolicy, VerticalAlignment, WindowInsets,
};
pub use paint::{
    Brush, CustomPaint, FillRule, GradientStop, Paint, PaintSink, PaintStyle, StrokeCap, StrokeJoin,
};
pub use semantics::{
    AccessibilityRole, SemanticsAction, SemanticsActions, SemanticsDesc, SemanticsId,
    SemanticsNode, SemanticsValue,
};
pub use vector::{Bounds, Path, Point, Rect, Size, Transform2D, Vector};
pub use view::{
    ButtonId, RgbImage, ScrollDirection, ScrollId, ScrollPhysics, TransformOrigin, View,
    WidgetKey, button, column, horizontal_scroll, row, row_or_column, scroll_view,
    transform_view, vertical_scroll,
};

pub(crate) use geometry::Axis;
pub(crate) use semantics::{SemanticsActionCall, semantics_id};
pub(crate) use vector::PathVerb;
pub(crate) use view::{Content, Flow, StackPosition, TextFieldContent, pack_len, unpack_len};
