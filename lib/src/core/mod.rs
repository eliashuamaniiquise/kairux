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
mod vector;
mod view;

pub use color::{BlendMode, Color, ColorA, Premultiplied};
pub use effects::{ImageFilter, LayerOptions, OpacityMask};
pub use geometry::{
    BoxConstraints, CrossAxisAlignment, EdgePadding, HorizontalAlignment, MainAxisAlignment,
    OverflowPolicy, VerticalAlignment,
};
pub use paint::{
    Brush, CustomPaint, FillRule, GradientStop, Paint, PaintSink, PaintStyle, StrokeCap, StrokeJoin,
};
pub use vector::{Bounds, Path, Point, Rect, Size, Transform2D, Vector};
pub use view::{ButtonId, ScrollId, View, button, column, row, row_or_column, vertical_scroll};

pub(crate) use geometry::Axis;
pub(crate) use vector::PathVerb;
pub(crate) use view::{Content, Flow, StackPosition};
