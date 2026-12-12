//! Typed draw commands: the instructions the compositor emits
//! and a backend executes, without touching the surface.
//!
//! Each variant represents an operation the engine already knew
//! how to perform via `Painter` (evaluated-and-rejected variants
//! are justified in the phase report: `DrawBorder` decomposes
//! into two fills — border + inset interior —; `DrawRect` is
//! `FillRoundedRect` with radius 0 and its solid-fill fast path;
//! `DrawGradient` travels as the fill's (top, bottom) pair; and
//! `DrawGlyph*` does not exist because text layout and glyph
//! rasterization stay in the backend via `FontManager`, exactly
//! as today: the command carries the whole text, not loose
//! glyphs).
//!
//! Logical coordinates (signed i128 in rects, as in
//! `RoundedRect`): the backend scales to physical pixels with
//! the active density, exactly as `Painter` did over the
//! surface. The effective clip is the backend's
//! PushClip/PopClip stack; `DrawText` carries no clip of its
//! own and inherits the stack top at the emission point (in
//! the compositor: the clip the node received when painting,
//! exactly as before).

use crate::Color;
use crate::core::{LayerOptions, OpacityMask, Paint, Path, Rect, Transform2D};
use crate::typography::{FontFamily, TextAlign, TextStyle, TextWrap};
use crate::widgets::RgbImage;

use super::painter::RoundedRect;
use super::surface::Clip;

/// One paint instruction, in composition order.
/// (Not `Copy`: `DrawPath` owns its path's verb storage.)
#[derive(Clone)]
pub(super) enum DrawCommand<'a> {
    /// Fills the whole surface with the color (frame start).
    Clear(Color),
    /// Fills a rounded rect with a vertical gradient
    /// (top == bottom is the solid case, with its backend fast path).
    FillRoundedRect {
        rect: RoundedRect,
        top: Color,
        bottom: Color,
    },
    /// Soft shadow under a rounded rect.
    DrawShadow { rect: RoundedRect, depth: u8 },
    /// RGB image scaled (cover) into the rect, with opacity.
    DrawImage {
        image: RgbImage,
        rect: RoundedRect,
        opacity: u8,
    },
    /// Whole text run at a logical position; the backend
    /// shapes it with `FontManager` (shared metrics and cache).
    DrawText {
        x: i128,
        y: i128,
        value: &'a str,
        color: Color,
        family: &'a FontFamily,
        style: TextStyle,
        wrap: TextWrap,
        align: TextAlign,
        max_width: Option<f32>,
    },
    /// Vector path fill/stroke in its local logical space;
    /// `transform` maps it into device logical space at
    /// execution (identity for already-placed geometry).
    DrawPath {
        path: Path,
        transform: Transform2D,
        paint: Paint,
    },
    /// Pushes a logical clip (intersected at execution).
    PushClip(Clip),
    /// Pushes a clip rect defined in a transformed (local)
    /// space; the backend tests pixels against the exact
    /// rect via the inverse transform, not its axis bounds.
    /// Emitters must not use axis-aligned fast paths while a
    /// transformed clip is on the stack (Canvas routes those
    /// draws through DrawPath, which tests per pixel).
    PushTransformedClip {
        rect: crate::core::Rect,
        transform: Transform2D,
    },
    /// Restores the previous clip from the stack.
    PopClip,
    /// Opens an offscreen layer: following commands render into
    /// an intermediate premultiplied surface (bounded to
    /// `bounds` in device logical space — or the current clip
    /// when `None` — expanded by the filter margin at
    /// execution) until `EndLayer`. Group opacity, filter,
    /// mask and blend mode apply once, at `EndLayer`, onto the
    /// parent target. Layers nest; ending a layer also
    /// truncates clips pushed inside it.
    BeginLayer {
        options: LayerOptions,
        bounds: Option<Rect>,
    },
    /// Closes and composites the innermost layer.
    EndLayer,
    /// Blurs, in place, the already-drawn content behind a
    /// logical region (plus filter margin), scaled by
    /// `opacity`. Experimental: cost is region-sized, never
    /// full-frame unless the region is.
    DrawBackdropBlur { rect: Rect, sigma: f32, opacity: u8 },
    /// Pushes an opacity mask captured by layers opened after
    /// this point (see `OpacityMask`).
    PushOpacityMask(OpacityMask),
    /// Pops the innermost opacity mask.
    PopOpacityMask,
}

impl core::fmt::Debug for DrawCommand<'_> {
    /// Inspectable summary without dumping pixels or long texts:
    /// variant plus geometry (enough to compare lists in tests).
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DrawCommand::Clear(color) => write!(f, "Clear({color:?})"),
            DrawCommand::FillRoundedRect { rect, top, .. } => write!(
                f,
                "FillRoundedRect(x={}, y={}, {}x{}, r={}, top={top:?})",
                rect.x, rect.y, rect.width, rect.height, rect.radius
            ),
            DrawCommand::DrawShadow { rect, depth } => write!(
                f,
                "DrawShadow(x={}, y={}, {}x{}, r={}, depth={depth})",
                rect.x, rect.y, rect.width, rect.height, rect.radius
            ),
            DrawCommand::DrawImage {
                image,
                rect,
                opacity,
            } => write!(
                f,
                "DrawImage({}x{} @ {},{}, {}x{}, opacity={opacity})",
                image.width, image.height, rect.x, rect.y, rect.width, rect.height
            ),
            DrawCommand::DrawText { value, x, y, .. } => {
                write!(f, "DrawText({value:.24?} @ {x},{y})")
            }
            DrawCommand::DrawPath { path, paint, .. } => write!(
                f,
                "DrawPath(bounds={:?}, style={:?}, verbs={})",
                path.bounds(),
                paint.style,
                path.verbs().len()
            ),
            DrawCommand::PushTransformedClip { rect, .. } => write!(
                f,
                "PushTransformedClip({}x{} @ {},{})",
                rect.width, rect.height, rect.x, rect.y
            ),
            DrawCommand::PushClip(clip) => write!(
                f,
                "PushClip({}..{}, {}..{})",
                clip.left, clip.right, clip.top, clip.bottom
            ),
            DrawCommand::PopClip => write!(f, "PopClip"),
            DrawCommand::BeginLayer { options, bounds } => write!(
                f,
                "BeginLayer(bounds={bounds:?}, opacity={}, blend={:?}, filter={:?})",
                options.opacity, options.blend_mode, options.filter
            ),
            DrawCommand::EndLayer => write!(f, "EndLayer"),
            DrawCommand::DrawBackdropBlur {
                rect,
                sigma,
                opacity,
            } => write!(
                f,
                "DrawBackdropBlur({}x{} @ {},{}, sigma={sigma}, opacity={opacity})",
                rect.width, rect.height, rect.x, rect.y
            ),
            DrawCommand::PushOpacityMask(_) => write!(f, "PushOpacityMask"),
            DrawCommand::PopOpacityMask => write!(f, "PopOpacityMask"),
        }
    }
}
