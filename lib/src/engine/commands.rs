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
pub(super) enum DrawCommand {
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
    /// `transform` maps the rect's layout-space geometry into
    /// device space (identity for untransformed subtrees).
    DrawImage {
        image: RgbImage,
        rect: RoundedRect,
        opacity: u8,
        transform: Transform2D,
    },
    /// Whole text run at a logical position; the backend
    /// shapes it with `FontManager` (shared metrics and cache).
    /// `transform` maps layout-space glyph geometry into
    /// device space (identity for untransformed subtrees).
    DrawText {
        x: i128,
        y: i128,
        value: String,
        color: Color,
        family: FontFamily,
        style: TextStyle,
        wrap: TextWrap,
        align: TextAlign,
        max_width: Option<f32>,
        transform: Transform2D,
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

impl core::fmt::Debug for DrawCommand {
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
                ..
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

/// Owned counterpart of `DrawCommand` (06C.1): every
/// borrowed reference (`&str`, `&FontFamily`) becomes an
/// owned `String`/`FontFamily`; everything else already
/// owned (`Path`, `Paint`, `RgbImage` over static bytes)
/// is cloned cheaply. A retained list built from these
/// outlives the View tree that produced it — no unsafe,
/// no self-referential storage.
#[derive(Clone)]
#[allow(dead_code)] // retained execution arrives with segment reuse (06C follow-up); the store itself is live (retention + accounting).
pub(super) enum OwnedDrawCommand {
    Clear(Color),
    FillRoundedRect {
        rect: RoundedRect,
        top: Color,
        bottom: Color,
    },
    DrawShadow {
        rect: RoundedRect,
        depth: u8,
    },
    DrawImage {
        image: RgbImage,
        rect: RoundedRect,
        opacity: u8,
        transform: Transform2D,
    },
    DrawText {
        x: i128,
        y: i128,
        value: String,
        color: Color,
        family: FontFamily,
        style: TextStyle,
        wrap: TextWrap,
        align: TextAlign,
        max_width: Option<f32>,
        transform: Transform2D,
    },
    DrawPath {
        path: Path,
        transform: Transform2D,
        paint: Paint,
    },
    PushClip(Clip),
    PushTransformedClip {
        rect: crate::core::Rect,
        transform: Transform2D,
    },
    PopClip,
    BeginLayer {
        options: LayerOptions,
        bounds: Option<Rect>,
    },
    EndLayer,
    DrawBackdropBlur {
        rect: Rect,
        sigma: f32,
        opacity: u8,
    },
    PushOpacityMask(OpacityMask),
    PopOpacityMask,
}

#[allow(dead_code)]
impl OwnedDrawCommand {
    pub(super) fn from_borrowed(command: &DrawCommand) -> Self {
        match command {
            DrawCommand::Clear(color) => Self::Clear(*color),
            DrawCommand::FillRoundedRect { rect, top, bottom } => Self::FillRoundedRect {
                rect: *rect,
                top: *top,
                bottom: *bottom,
            },
            DrawCommand::DrawShadow { rect, depth } => Self::DrawShadow {
                rect: *rect,
                depth: *depth,
            },
            DrawCommand::DrawImage {
                image,
                rect,
                opacity,
                transform,
            } => Self::DrawImage {
                image: *image,
                rect: *rect,
                opacity: *opacity,
                transform: *transform,
            },
            DrawCommand::DrawText {
                x,
                y,
                value,
                color,
                family,
                style,
                wrap,
                align,
                max_width,
                transform,
            } => Self::DrawText {
                x: *x,
                y: *y,
                value: (*value).to_string(),
                color: *color,
                family: (*family).clone(),
                style: *style,
                wrap: *wrap,
                align: *align,
                max_width: *max_width,
                transform: *transform,
            },
            DrawCommand::DrawPath {
                path,
                transform,
                paint,
            } => Self::DrawPath {
                path: path.clone(),
                transform: *transform,
                paint: paint.clone(),
            },
            DrawCommand::PushClip(clip) => Self::PushClip(*clip),
            DrawCommand::PushTransformedClip { rect, transform } => Self::PushTransformedClip {
                rect: *rect,
                transform: *transform,
            },
            DrawCommand::PopClip => Self::PopClip,
            DrawCommand::BeginLayer { options, bounds } => Self::BeginLayer {
                options: *options,
                bounds: *bounds,
            },
            DrawCommand::EndLayer => Self::EndLayer,
            DrawCommand::DrawBackdropBlur {
                rect,
                sigma,
                opacity,
            } => Self::DrawBackdropBlur {
                rect: *rect,
                sigma: *sigma,
                opacity: *opacity,
            },
            DrawCommand::PushOpacityMask(mask) => Self::PushOpacityMask(mask.clone()),
            DrawCommand::PopOpacityMask => Self::PopOpacityMask,
        }
    }

    /// Borrowing view for backend execution (zero-copy).
    pub(super) fn as_borrowed(&self) -> DrawCommand {
        match self {
            Self::Clear(color) => DrawCommand::Clear(*color),
            Self::FillRoundedRect { rect, top, bottom } => DrawCommand::FillRoundedRect {
                rect: *rect,
                top: *top,
                bottom: *bottom,
            },
            Self::DrawShadow { rect, depth } => DrawCommand::DrawShadow {
                rect: *rect,
                depth: *depth,
            },
            Self::DrawImage {
                image,
                rect,
                opacity,
                transform,
            } => DrawCommand::DrawImage {
                image: *image,
                rect: *rect,
                opacity: *opacity,
                transform: *transform,
            },
            Self::DrawText {
                x,
                y,
                value,
                color,
                family,
                style,
                wrap,
                align,
                max_width,
                transform,
            } => DrawCommand::DrawText {
                x: *x,
                y: *y,
                value: value.clone(),
                color: *color,
                family: family.clone(),
                style: *style,
                wrap: *wrap,
                align: *align,
                max_width: *max_width,
                transform: *transform,
            },
            Self::DrawPath {
                path,
                transform,
                paint,
            } => DrawCommand::DrawPath {
                path: path.clone(),
                transform: *transform,
                paint: paint.clone(),
            },
            Self::PushClip(clip) => DrawCommand::PushClip(*clip),
            Self::PushTransformedClip { rect, transform } => DrawCommand::PushTransformedClip {
                rect: *rect,
                transform: *transform,
            },
            Self::PopClip => DrawCommand::PopClip,
            Self::BeginLayer { options, bounds } => DrawCommand::BeginLayer {
                options: *options,
                bounds: *bounds,
            },
            Self::EndLayer => DrawCommand::EndLayer,
            Self::DrawBackdropBlur {
                rect,
                sigma,
                opacity,
            } => DrawCommand::DrawBackdropBlur {
                rect: *rect,
                sigma: *sigma,
                opacity: *opacity,
            },
            Self::PushOpacityMask(mask) => DrawCommand::PushOpacityMask(mask.clone()),
            Self::PopOpacityMask => DrawCommand::PopOpacityMask,
        }
    }

    /// Approximate retained bytes (text + path verbs +
    /// fixed payload) for budget accounting.
    pub(super) fn retained_bytes(&self) -> usize {
        match self {
            Self::DrawText { value, .. } => 96 + value.len(),
            Self::DrawPath { path, .. } => 96 + path.verbs().len() * 24,
            Self::PushOpacityMask(crate::core::OpacityMask::Path(path, _)) => {
                96 + path.verbs().len() * 24
            }
            Self::PushOpacityMask(_) => 160,
            _ => 64,
        }
    }

    /// Translates device-space geometry by (dx, dy).
    /// Returns false (without mutating semantics the
    /// caller must discard) if an axis clip would leave
    /// the non-negative plane.
    pub(super) fn translated(&mut self, dx: i32, dy: i32) -> bool {
        match self {
            Self::Clear(_) | Self::PopClip | Self::EndLayer | Self::PopOpacityMask => true,
            Self::FillRoundedRect { rect, .. } | Self::DrawShadow { rect, .. } => {
                rect.x += dx as i128;
                rect.y += dy as i128;
                true
            }
            Self::DrawImage { rect, .. } => {
                rect.x += dx as i128;
                rect.y += dy as i128;
                true
            }
            Self::DrawText { x, y, .. } => {
                *x += dx as i128;
                *y += dy as i128;
                true
            }
            Self::DrawPath { transform, .. } => {
                transform.e += dx as f32;
                transform.f += dy as f32;
                true
            }
            Self::PushClip(clip) => {
                let nx = clip.left as i64 + dx as i64;
                let ny = clip.top as i64 + dy as i64;
                let nx2 = clip.right as i64 + dx as i64;
                let ny2 = clip.bottom as i64 + dy as i64;
                if nx < 0 || ny < 0 || nx2 < 0 || ny2 < 0 {
                    return false;
                }
                clip.left = nx as usize;
                clip.top = ny as usize;
                clip.right = nx2 as usize;
                clip.bottom = ny2 as usize;
                true
            }
            Self::PushTransformedClip { transform, .. } => {
                transform.e += dx as f32;
                transform.f += dy as f32;
                true
            }
            Self::BeginLayer { bounds, .. } => {
                if let Some(bounds) = bounds {
                    bounds.x += dx as f32;
                    bounds.y += dy as f32;
                }
                true
            }
            Self::DrawBackdropBlur { rect, .. } => {
                rect.x += dx as f32;
                rect.y += dy as f32;
                true
            }
            Self::PushOpacityMask(_) => true,
        }
    }
}

/// Content hash over a command range (06C layer cache
/// key): mixes every field that can change rasterized
/// output. Returns `(hash, eligible)`; eligibility is
/// false when the range contains backdrop blur (reads
/// the destination — retained content would go stale).
/// Used by the Vulkan layer cache; CPU builds keep it for
/// API parity (retention accounting does not hash).
#[allow(dead_code)]
pub(super) fn hash_commands(commands: &[DrawCommand]) -> (u64, bool) {
    use std::hash::{Hash, Hasher};
    fn mix<H: Hasher>(h: &mut H, v: impl Hash) {
        v.hash(h);
    }
    fn point<H: Hasher>(h: &mut H, p: crate::core::Point) {
        mix(h, p.x.to_bits());
        mix(h, p.y.to_bits());
    }
    fn path<H: Hasher>(h: &mut H, path: &Path) {
        mix(h, path.verbs().len());
        for verb in path.verbs() {
            match verb {
                crate::core::PathVerb::MoveTo(p) => {
                    mix(h, 0u8);
                    point(h, *p);
                }
                crate::core::PathVerb::LineTo(p) => {
                    mix(h, 1u8);
                    point(h, *p);
                }
                crate::core::PathVerb::QuadTo { control, end } => {
                    mix(h, 2u8);
                    point(h, *control);
                    point(h, *end);
                }
                crate::core::PathVerb::CubicTo {
                    control1,
                    control2,
                    end,
                } => {
                    mix(h, 3u8);
                    point(h, *control1);
                    point(h, *control2);
                    point(h, *end);
                }
                crate::core::PathVerb::Close => mix(h, 4u8),
            }
        }
    }
    fn paint<H: Hasher>(h: &mut H, paint: &Paint) {
        match &paint.brush {
            crate::core::Brush::Solid(c) => {
                mix(h, 0u8);
                mix(h, (c.0, c.1, c.2));
            }
            crate::core::Brush::LinearGradient {
                from,
                to,
                top,
                bottom,
            } => {
                mix(h, 1u8);
                point(h, *from);
                point(h, *to);
                mix(h, (top.0, top.1, top.2));
                mix(h, (bottom.0, bottom.1, bottom.2));
            }
            crate::core::Brush::LinearGradientMulti { from, to, stops } => {
                mix(h, 2u8);
                point(h, *from);
                point(h, *to);
                mix(h, stops.len());
                for s in stops {
                    mix(h, (s.color.0, s.color.1, s.color.2, s.alpha));
                    mix(h, s.position.to_bits());
                }
            }
            crate::core::Brush::RadialGradient {
                center,
                radius,
                stops,
            } => {
                mix(h, 3u8);
                point(h, *center);
                mix(h, radius.to_bits());
                mix(h, stops.len());
                for s in stops {
                    mix(h, (s.color.0, s.color.1, s.color.2, s.alpha));
                    mix(h, s.position.to_bits());
                }
            }
        }
        mix(h, std::mem::discriminant(&paint.style));
        mix(h, paint.stroke_width.to_bits());
        // Every field that changes rasterization must be
        // hashed (Phase M00.1, REN-02): this hash is the
        // GPU retained-layer identity, so omissions were
        // silent false hits with stale pixels.
        mix(h, paint.opacity);
        mix(h, std::mem::discriminant(&paint.blend_mode));
        mix(h, std::mem::discriminant(&paint.fill_rule));
        mix(h, std::mem::discriminant(&paint.cap));
        mix(h, std::mem::discriminant(&paint.join));
        mix(h, paint.miter_limit.to_bits());
    }
    fn rect_mix<H: Hasher>(h: &mut H, r: &RoundedRect) {
        mix(h, r.x);
        mix(h, r.y);
        mix(h, r.width);
        mix(h, r.height);
        mix(h, r.radius);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut eligible = true;
    for command in commands {
        match command {
            DrawCommand::Clear(c) => {
                mix(&mut hasher, 0u8);
                mix(&mut hasher, (c.0, c.1, c.2));
            }
            DrawCommand::FillRoundedRect { rect, top, bottom } => {
                mix(&mut hasher, 1u8);
                rect_mix(&mut hasher, rect);
                mix(&mut hasher, (top.0, top.1, top.2));
                mix(&mut hasher, (bottom.0, bottom.1, bottom.2));
            }
            DrawCommand::DrawShadow { rect, depth } => {
                mix(&mut hasher, 2u8);
                rect_mix(&mut hasher, rect);
                mix(&mut hasher, *depth);
            }
            DrawCommand::DrawImage {
                image,
                rect,
                opacity,
                transform,
            } => {
                mix(&mut hasher, 3u8);
                mix(&mut hasher, image.pixels.as_ptr() as usize);
                mix(&mut hasher, image.pixels.len());
                mix(&mut hasher, (image.width, image.height));
                rect_mix(&mut hasher, rect);
                mix(&mut hasher, *opacity);
                mix(&mut hasher, transform.a.to_bits());
                mix(&mut hasher, transform.b.to_bits());
                mix(&mut hasher, transform.c.to_bits());
                mix(&mut hasher, transform.d.to_bits());
                mix(&mut hasher, transform.e.to_bits());
                mix(&mut hasher, transform.f.to_bits());
            }
            DrawCommand::DrawText {
                x,
                y,
                value,
                color,
                family,
                style,
                wrap,
                align,
                max_width,
                transform,
            } => {
                mix(&mut hasher, 4u8);
                mix(&mut hasher, *x);
                mix(&mut hasher, *y);
                mix(&mut hasher, value.as_str());
                mix(&mut hasher, (color.0, color.1, color.2));
                match family {
                    FontFamily::Roboto => mix(&mut hasher, 0u8),
                    FontFamily::Custom(name) => {
                        mix(&mut hasher, 1u8);
                        name.as_ref().hash(&mut hasher);
                    }
                }
                mix(&mut hasher, style.size.to_bits());
                mix(&mut hasher, style.weight.value());
                mix(&mut hasher, std::mem::discriminant(&style.style));
                mix(&mut hasher, std::mem::discriminant(&style.width));
                mix(&mut hasher, style.letter_spacing.to_bits());
                mix(&mut hasher, style.line_height.map(|v| v.to_bits()));
                mix(&mut hasher, std::mem::discriminant(wrap));
                mix(&mut hasher, std::mem::discriminant(align));
                mix(&mut hasher, max_width.map(|v| v.to_bits()));
                mix(&mut hasher, transform.a.to_bits());
                mix(&mut hasher, transform.b.to_bits());
                mix(&mut hasher, transform.c.to_bits());
                mix(&mut hasher, transform.d.to_bits());
                mix(&mut hasher, transform.e.to_bits());
                mix(&mut hasher, transform.f.to_bits());
            }
            DrawCommand::DrawPath {
                path: p,
                transform,
                paint: pt,
            } => {
                mix(&mut hasher, 5u8);
                path(&mut hasher, p);
                mix(&mut hasher, transform.a.to_bits());
                mix(&mut hasher, transform.b.to_bits());
                mix(&mut hasher, transform.c.to_bits());
                mix(&mut hasher, transform.d.to_bits());
                mix(&mut hasher, transform.e.to_bits());
                mix(&mut hasher, transform.f.to_bits());
                paint(&mut hasher, pt);
            }
            DrawCommand::PushClip(clip) => {
                mix(&mut hasher, 6u8);
                mix(&mut hasher, (clip.left, clip.top, clip.right, clip.bottom));
            }
            DrawCommand::PushTransformedClip { rect, transform } => {
                mix(&mut hasher, 7u8);
                mix(&mut hasher, (rect.x.to_bits(), rect.y.to_bits()));
                mix(&mut hasher, (rect.width.to_bits(), rect.height.to_bits()));
                mix(&mut hasher, transform.a.to_bits());
                mix(&mut hasher, transform.b.to_bits());
                mix(&mut hasher, transform.c.to_bits());
                mix(&mut hasher, transform.d.to_bits());
                mix(&mut hasher, transform.e.to_bits());
                mix(&mut hasher, transform.f.to_bits());
            }
            DrawCommand::PopClip => mix(&mut hasher, 8u8),
            DrawCommand::BeginLayer { options, bounds } => {
                mix(&mut hasher, 9u8);
                mix(&mut hasher, options.opacity);
                mix(&mut hasher, std::mem::discriminant(&options.blend_mode));
                match &options.filter {
                    None => mix(&mut hasher, 0u8),
                    Some(crate::core::ImageFilter::GaussianBlur { sigma }) => {
                        mix(&mut hasher, 1u8);
                        mix(&mut hasher, sigma.to_bits());
                    }
                    Some(crate::core::ImageFilter::DropShadow {
                        color,
                        offset,
                        blur_sigma,
                        spread,
                    }) => {
                        mix(&mut hasher, 2u8);
                        mix(&mut hasher, (color.r, color.g, color.b, color.a));
                        mix(&mut hasher, offset.x.to_bits());
                        mix(&mut hasher, offset.y.to_bits());
                        mix(&mut hasher, blur_sigma.to_bits());
                        mix(&mut hasher, spread.to_bits());
                    }
                }
                match bounds {
                    None => mix(&mut hasher, 0u8),
                    Some(b) => {
                        mix(&mut hasher, 1u8);
                        mix(&mut hasher, (b.x.to_bits(), b.y.to_bits()));
                        mix(&mut hasher, (b.width.to_bits(), b.height.to_bits()));
                    }
                }
            }
            DrawCommand::EndLayer => mix(&mut hasher, 10u8),
            DrawCommand::DrawBackdropBlur { .. } => {
                eligible = false;
                mix(&mut hasher, 11u8);
            }
            DrawCommand::PushOpacityMask(mask) => {
                mix(&mut hasher, 12u8);
                match mask {
                    crate::core::OpacityMask::Gradient(p) => {
                        mix(&mut hasher, 0u8);
                        paint(&mut hasher, p);
                    }
                    crate::core::OpacityMask::Path(p, t) => {
                        mix(&mut hasher, 1u8);
                        path(&mut hasher, p);
                        // Full linear transform (REN-02):
                        // a–d scale/shear the mask path just
                        // as e/f translate it.
                        mix(&mut hasher, t.a.to_bits());
                        mix(&mut hasher, t.b.to_bits());
                        mix(&mut hasher, t.c.to_bits());
                        mix(&mut hasher, t.d.to_bits());
                        mix(&mut hasher, t.e.to_bits());
                        mix(&mut hasher, t.f.to_bits());
                    }
                }
            }
            DrawCommand::PopOpacityMask => mix(&mut hasher, 13u8),
        }
    }
    (hasher.finish(), eligible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{BlendMode, StrokeCap, StrokeJoin, Transform2D};
    use crate::{Color, FillRule, Paint, Path, Point};

    fn triangle_path() -> Path {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.line_to(Point::new(10.0, 0.0));
        path.line_to(Point::new(5.0, 8.0));
        path.close();
        path
    }

    fn draw_with(paint: Paint) -> Vec<DrawCommand> {
        vec![DrawCommand::DrawPath {
            path: triangle_path(),
            transform: Transform2D::IDENTITY,
            paint,
        }]
    }

    /// REN-02 (M00.1): every raster-relevant Paint field
    /// must change the retained-command hash; previously
    /// opacity/blend/fill/cap/join/miter collided.
    #[test]
    fn hash_commands_distinguishes_paint_fields() {
        let base = Paint {
            brush: crate::core::Brush::Solid(Color(200, 30, 30)),
            ..Paint::default()
        };
        let (base_hash, _) = hash_commands(&draw_with(base.clone()));
        let variants: Vec<Paint> = vec![
            Paint {
                opacity: 128,
                ..base.clone()
            },
            Paint {
                blend_mode: BlendMode::Multiply,
                ..base.clone()
            },
            Paint {
                fill_rule: FillRule::EvenOdd,
                ..base.clone()
            },
            Paint {
                cap: StrokeCap::Round,
                ..base.clone()
            },
            Paint {
                join: StrokeJoin::Round,
                ..base.clone()
            },
            Paint {
                miter_limit: 9.0,
                ..base.clone()
            },
        ];
        for variant in variants {
            let (hash, _) = hash_commands(&draw_with(variant));
            assert_ne!(hash, base_hash);
        }
        // Identical commands still hash identically.
        let (again, _) = hash_commands(&draw_with(base));
        assert_eq!(again, base_hash);
    }

    #[test]
    fn hash_commands_distinguishes_mask_linear_transform() {
        let paint = Paint {
            brush: crate::core::Brush::Solid(Color(0, 0, 0)),
            ..Default::default()
        };
        let path = triangle_path();
        let scaled = Transform2D {
            a: 2.0,
            ..Transform2D::IDENTITY
        };
        let (h1, _) = hash_commands(&[
            DrawCommand::PushOpacityMask(crate::core::OpacityMask::Path(
                path.clone(),
                Transform2D::IDENTITY,
            )),
            DrawCommand::DrawPath {
                path,
                transform: Transform2D::IDENTITY,
                paint,
            },
        ]);
        let (h2, _) = hash_commands(&[
            DrawCommand::PushOpacityMask(crate::core::OpacityMask::Path(triangle_path(), scaled)),
            DrawCommand::DrawPath {
                path: triangle_path(),
                transform: Transform2D::IDENTITY,
                paint: Paint::default(),
            },
        ]);
        assert_ne!(h1, h2);
    }
}
