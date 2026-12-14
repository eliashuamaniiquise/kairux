//! Color representations for the alpha-composition model.
//!
//! Three related types, all deliberately compatible with the
//! existing opaque `Color` (whose constructors and `mix`
//! semantics are unchanged):
//!
//! - [`Color`] — opaque RGB8, the framebuffer/host format.
//! - [`ColorA`] — straight (non-premultiplied) RGBA8: color
//!   channels independent of alpha. This is the user-facing
//!   translucent color (widget styles, gradient stops).
//! - [`Premultiplied`] — RGB stored scaled by alpha
//!   (`c * a / 255`, rounded), the form source-over
//!   composition is exact in and the form RGBA surfaces
//!   store internally.
//!
//! Alpha factors are kept distinct end to end and never
//! applied twice: geometric coverage (from the rasterizer),
//! paint/global opacity, and the color's own alpha are three
//! separate multipliers that meet exactly once, in
//! [`Color::composite_over`].
//!
//! Color space policy (Phase 03): plain sRGB encoded values,
//! no ICC management and no linear-light conversion — the same
//! space the existing gamma-aware text blending already uses
//! for coverage. Interpolations (gradients, mixes) happen in
//! this space; premultiplication is the only space where
//! alpha is folded in.

/// Opaque RGB color, 8 bits per channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    /// Mixes two RGB colors with a coverage of 0 to 255.
    pub fn mix(self, overlay: Self, coverage: u8) -> Self {
        let coverage = u16::from(coverage);
        let channel = |from, to| {
            ((u16::from(from) * (255 - coverage) + u16::from(to) * coverage + 127) / 255) as u8
        };
        Self(
            channel(self.0, overlay.0),
            channel(self.1, overlay.1),
            channel(self.2, overlay.2),
        )
    }

    /// This color as straight RGBA with the given alpha.
    pub fn with_alpha(self, alpha: u8) -> ColorA {
        ColorA {
            r: self.0,
            g: self.1,
            b: self.2,
            a: alpha,
        }
    }

    /// Source-over composite of a translucent source onto this
    /// opaque destination. `coverage` is the geometric pixel
    /// coverage (0..255) and `opacity` the paint's global
    /// opacity (0..255): the effective alpha
    /// `coverage × opacity × source.alpha` (rounded once to a
    /// byte) is then applied with the same rounding as `mix`.
    /// Alpha 0 (any factor) returns `self` untouched; full
    /// factors return exactly the source's RGB.
    pub fn composite_over(self, source: ColorA, coverage: u8, opacity: u8) -> Color {
        let effective = (u32::from(coverage) * u32::from(opacity) * u32::from(source.a)
            + (255 * 255) / 2)
            / (255 * 255);
        self.mix(source.rgb(), effective as u8)
    }
}

/// Straight (non-premultiplied) RGBA color, 8 bits per channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorA {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl From<Color> for ColorA {
    /// Opaque conversion: alpha becomes 255 (API-24
    /// compatibility shim for setters accepting `ColorA`).
    fn from(color: Color) -> Self {
        Self {
            r: color.0,
            g: color.1,
            b: color.2,
            a: 255,
        }
    }
}

impl ColorA {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// The opaque RGB triple (alpha dropped).
    pub fn rgb(self) -> Color {
        Color(self.r, self.g, self.b)
    }

    pub fn is_opaque(self) -> bool {
        self.a == 255
    }

    pub fn is_transparent(self) -> bool {
        self.a == 0
    }

    /// Scales this color's alpha (global opacity on top of the
    /// color's own alpha), rounding to the nearest byte.
    pub fn with_opacity(self, opacity: u8) -> ColorA {
        let a = (u32::from(self.a) * u32::from(opacity) + 127) / 255;
        ColorA { a: a as u8, ..self }
    }

    /// Premultiplies: each channel becomes `round(c * a / 255)`.
    pub fn premultiplied(self) -> Premultiplied {
        let scale = |c: u8| ((u32::from(c) * u32::from(self.a) + 127) / 255) as u8;
        Premultiplied {
            r: scale(self.r),
            g: scale(self.g),
            b: scale(self.b),
            a: self.a,
        }
    }
}

/// Premultiplied RGBA: channels already scaled by alpha
/// (each `<= a` when built via helpers). The form source-over
/// composition is exact and associative in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)] // byte order r,g,b,a is load-bearing for SIMD span kernels (KPA-06A)
pub struct Premultiplied {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// How a premultiplied source combines with a premultiplied
/// destination. `SourceOver` is the default everywhere (it is
/// the only mode the pre-Phase-04 engine knew). All modes are
/// evaluated in premultiplied space with a single rounding per
/// channel; `Multiply`/`Screen` use the separable compositing
/// equations (W3C), never per-channel RGB operations ignoring
/// alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    /// `src + dst × (1 − αs)`.
    #[default]
    SourceOver,
    /// Source replaces destination outright (`αo = αs`).
    Source,
    /// Destination over source (`src` only where `dst` is clear).
    DestinationOver,
    /// Source kept only where destination is opaque.
    SourceIn,
    /// Destination kept only where source is opaque.
    DestinationIn,
    /// Separable multiply of straight colors.
    Multiply,
    /// Separable screen of straight colors.
    Screen,
}

impl Premultiplied {
    /// Blends `self` (source) with `dst` under `mode`.
    pub fn blend(self, mode: BlendMode, dst: Premultiplied) -> Premultiplied {
        match mode {
            BlendMode::SourceOver => self.source_over(dst),
            BlendMode::Source => self,
            BlendMode::DestinationOver => dst.source_over(self),
            // Porter-Duff "in": premultiplied channels scale by
            // the other side's alpha (rounded once via `scaled`).
            BlendMode::SourceIn => self.scaled(dst.a),
            BlendMode::DestinationIn => dst.scaled(self.a),
            BlendMode::Multiply | BlendMode::Screen => {
                let straight = |p: Premultiplied| {
                    if p.a == 0 {
                        (0.0, 0.0, 0.0)
                    } else {
                        let a = f32::from(p.a);
                        (f32::from(p.r) / a, f32::from(p.g) / a, f32::from(p.b) / a)
                    }
                };
                let (cs, cb) = (straight(self), straight(dst));
                let (sa, ba) = (f32::from(self.a) / 255.0, f32::from(dst.a) / 255.0);
                let blend_channel = |s: f32, d: f32| match mode {
                    BlendMode::Multiply => s * d,
                    _ => 1.0 - (1.0 - s) * (1.0 - d),
                };
                let ao = sa + ba - sa * ba;
                // Premultiplied contribution (αo × Co) directly:
                // αs(1−αb)Cs + αsαb·B + (1−αs)αbCb.
                let premult = |s: f32, d: f32| {
                    (sa * (1.0 - ba) * s + sa * ba * blend_channel(s, d) + (1.0 - sa) * ba * d)
                        .clamp(0.0, 1.0)
                };
                let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                Premultiplied {
                    r: byte(premult(cs.0, cb.0)),
                    g: byte(premult(cs.1, cb.1)),
                    b: byte(premult(cs.2, cb.2)),
                    a: byte(ao),
                }
            }
        }
    }
    /// Builds with channels clamped to `a` (the invariant).
    pub fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r.min(a),
            g: g.min(a),
            b: b.min(a),
            a,
        }
    }

    pub const TRANSPARENT: Premultiplied = Premultiplied {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// From a straight color, premultiplying with rounding.
    pub fn from_color_a(color: ColorA) -> Self {
        color.premultiplied()
    }

    /// From an opaque color (alpha 255): identical channels.
    pub fn from_rgb(color: Color) -> Self {
        Self {
            r: color.0,
            g: color.1,
            b: color.2,
            a: 255,
        }
    }

    /// Scales every channel (alpha included) by `factor`
    /// (0..255, rounded once). Used to fold geometric coverage
    /// and global opacity into a premultiplied source.
    pub fn scaled(self, factor: u8) -> Premultiplied {
        let scale = |c: u8| ((u32::from(c) * u32::from(factor) + 127) / 255) as u8;
        Premultiplied {
            r: scale(self.r),
            g: scale(self.g),
            b: scale(self.b),
            a: scale(self.a),
        }
    }

    /// Back to straight alpha; alpha 0 maps to transparent
    /// black (RGB is unrecoverable there by definition).
    pub fn to_color_a(self) -> ColorA {
        if self.a == 0 {
            return ColorA::default();
        }
        let unscale = |c: u8| {
            (((u32::from(c) * 255) + u32::from(self.a) / 2) / u32::from(self.a)).min(255) as u8
        };
        ColorA {
            r: unscale(self.r),
            g: unscale(self.g),
            b: unscale(self.b),
            a: self.a,
        }
    }

    /// Source-over: `self` over `dst`, in premultiplied space.
    /// `out = src + dst × (1 − src_alpha)` per channel, alpha
    /// included, with a single rounding per channel.
    pub fn source_over(self, dst: Premultiplied) -> Premultiplied {
        let inv = 255 - u32::from(self.a);
        let channel = |s: u8, d: u8| ((u32::from(s) * 255 + u32::from(d) * inv + 127) / 255) as u8;
        let a = channel(self.a, dst.a);
        Premultiplied {
            r: channel(self.r, dst.r).min(a),
            g: channel(self.g, dst.g).min(a),
            b: channel(self.b, dst.b).min(a),
            a,
        }
    }

    /// Composite this (premultiplied) source over an opaque
    /// RGB destination, returning the resulting opaque color.
    pub fn over_opaque(self, dst: Color) -> Color {
        self.source_over(Premultiplied::from_rgb(dst))
            .to_color_a()
            .rgb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_endpoints_and_midpoint() {
        let bg = Color(10, 20, 30);
        let fg = Color(200, 210, 220);
        assert_eq!(bg.mix(fg, 0), bg);
        assert_eq!(bg.mix(fg, 255), fg);
        assert_eq!(
            Color(0, 0, 0).mix(Color(255, 255, 255), 128),
            Color(128, 128, 128)
        );
        assert_eq!(bg.mix(bg, 77), bg);
    }

    #[test]
    fn premultiply_roundtrips_within_one_step() {
        let color = ColorA::new(200, 100, 50, 128);
        let pm = color.premultiplied();
        // round(200*128/255)=100, round(100*128/255)=50, round(50*128/255)=25
        assert_eq!(pm, Premultiplied::new(100, 50, 25, 128));
        let back = pm.to_color_a();
        // Unpremultiplication recovers within ±2 per channel.
        assert!((i32::from(back.r) - 200).abs() <= 2);
        assert!((i32::from(back.g) - 100).abs() <= 2);
        assert!((i32::from(back.b) - 50).abs() <= 2);
        assert_eq!(back.a, 128);
        // Alpha extremes are exact.
        assert_eq!(
            ColorA::new(9, 8, 7, 255).premultiplied().to_color_a(),
            ColorA::new(9, 8, 7, 255)
        );
        assert_eq!(
            ColorA::new(9, 8, 7, 0).premultiplied(),
            Premultiplied::TRANSPARENT
        );
        assert_eq!(Premultiplied::TRANSPARENT.to_color_a(), ColorA::default());
    }

    #[test]
    fn premultiplied_new_clamps_channels_to_alpha() {
        assert_eq!(
            Premultiplied::new(200, 100, 50, 80),
            Premultiplied {
                r: 80,
                g: 80,
                b: 50,
                a: 80
            }
        );
    }

    #[test]
    fn source_over_opaque_endpoints_and_midpoint() {
        let dst = Color(0, 0, 0);
        let src = Premultiplied::from_color_a(ColorA::new(255, 255, 255, 128));
        // Half-transparent white over black lands on mid gray.
        assert_eq!(src.over_opaque(dst), Color(128, 128, 128));
        // Transparent source leaves the destination untouched;
        // opaque source replaces it entirely.
        assert_eq!(
            Premultiplied::TRANSPARENT.over_opaque(Color(10, 20, 30)),
            Color(10, 20, 30)
        );
        assert_eq!(
            Premultiplied::from_rgb(Color(1, 2, 3)).over_opaque(Color(250, 251, 252)),
            Color(1, 2, 3)
        );
    }

    #[test]
    fn source_over_chains_premultiplied_layers() {
        // Two 50% white layers over black: 128 then 192 (approaches
        // white geometrically, never overshoots).
        let layer = Premultiplied::from_color_a(ColorA::new(255, 255, 255, 128));
        let once = layer.over_opaque(Color(0, 0, 0));
        assert_eq!(once, Color(128, 128, 128));
        let twice = layer.source_over(Premultiplied::from_rgb(once));
        assert_eq!(twice.to_color_a().rgb(), Color(192, 192, 192));
        assert_eq!(twice.a, 255);
    }

    #[test]
    fn composite_over_factors_combine_once() {
        let bg = Color(0, 0, 0);
        let src = ColorA::new(255, 255, 255, 255);
        // Full coverage + full opacity = pure source.
        assert_eq!(bg.composite_over(src, 255, 255), Color(255, 255, 255));
        // Zero coverage or zero opacity: destination untouched.
        assert_eq!(bg.composite_over(src, 0, 255), bg);
        assert_eq!(bg.composite_over(src, 255, 0), bg);
        // Half coverage only: 128 gray. Color alpha 128 only: also
        // ~128. Both halves: quarter ~64 — each factor applied once.
        assert_eq!(bg.composite_over(src, 128, 255), Color(128, 128, 128));
        let half_alpha = ColorA::new(255, 255, 255, 128);
        assert_eq!(
            bg.composite_over(half_alpha, 255, 255),
            Color(128, 128, 128)
        );
        let both = bg.composite_over(half_alpha, 128, 255);
        assert!((64..=65).contains(&both.0), "got {both:?}");
        // Global opacity on a premultiplied value scales alpha too.
        assert_eq!(src.with_opacity(128).a, 128);
        assert_eq!(
            Premultiplied::from_rgb(Color(255, 255, 255)).scaled(128).a,
            128
        );
    }

    #[test]
    fn blend_modes_opaque_cases() {
        let white = Premultiplied::from_rgb(Color(255, 255, 255));
        let black = Premultiplied::from_rgb(Color(0, 0, 0));
        let red = Premultiplied::from_rgb(Color(255, 0, 0));
        let gray = Premultiplied::from_rgb(Color(128, 128, 128));
        // Multiply: white is identity, black absorbs, gray×gray ≈ 64.
        assert_eq!(red.blend(BlendMode::Multiply, white), red);
        assert_eq!(red.blend(BlendMode::Multiply, black), black);
        let gg = gray.blend(BlendMode::Multiply, gray);
        assert!((63..=65).contains(&gg.r), "gray multiply = {}", gg.r);
        // Screen: black is identity, white absorbs.
        assert_eq!(red.blend(BlendMode::Screen, black), red);
        assert_eq!(red.blend(BlendMode::Screen, white), white);
        // Source replaces; DestinationOver on opaque dst keeps dst.
        assert_eq!(red.blend(BlendMode::Source, gray), red);
        assert_eq!(red.blend(BlendMode::DestinationOver, gray), gray);
        // SourceOver opaque source replaces too.
        assert_eq!(red.blend(BlendMode::SourceOver, gray), red);
        assert_eq!(BlendMode::default(), BlendMode::SourceOver);
    }

    #[test]
    fn blend_modes_alpha_cases() {
        let half_red = ColorA::new(255, 0, 0, 128).premultiplied();
        let opaque_blue = Premultiplied::from_rgb(Color(0, 0, 255));
        // Source: alpha is the source's alone.
        assert_eq!(half_red.blend(BlendMode::Source, opaque_blue), half_red);
        // SourceIn over opaque: alpha halves, color stays red premult.
        let si = half_red.blend(BlendMode::SourceIn, opaque_blue);
        assert_eq!(si.a, 128);
        assert!(si.r > 120, "source-in keeps red: {si:?}");
        // SourceIn over transparent: nothing survives.
        assert_eq!(
            half_red.blend(BlendMode::SourceIn, Premultiplied::TRANSPARENT),
            Premultiplied::TRANSPARENT
        );
        // DestinationIn by an opaque source keeps the destination.
        assert_eq!(
            opaque_blue.blend(BlendMode::DestinationIn, half_red),
            half_red
        );
        // Transparent source is identity for SourceOver/Multiply/Screen.
        let clear = Premultiplied::TRANSPARENT;
        assert_eq!(clear.blend(BlendMode::SourceOver, half_red), half_red);
        assert_eq!(clear.blend(BlendMode::Multiply, half_red), half_red);
        assert_eq!(clear.blend(BlendMode::Screen, half_red), half_red);
        // DestinationOver with transparent dst = source.
        assert_eq!(half_red.blend(BlendMode::DestinationOver, clear), half_red);
        // Multiply of half-red over opaque blue (separable): the
        // result stays opaque (αb=1 ⇒ αo=1); red is multiplied
        // away (blue has no red) and half the blue survives via
        // the (1−αs) term.
        let m = half_red.blend(BlendMode::Multiply, opaque_blue);
        assert_eq!(m.a, 255);
        assert_eq!(m.r, 0, "multiply kills the red channel: {m:?}");
        assert!((126..=128).contains(&m.b), "half blue survives: {m:?}");
    }

    #[test]
    fn color_with_alpha_and_rgb_roundtrip() {
        let color = Color(12, 34, 56);
        assert_eq!(color.with_alpha(200), ColorA::new(12, 34, 56, 200));
        assert_eq!(color.with_alpha(200).rgb(), color);
        assert!(color.with_alpha(255).is_opaque());
        assert!(color.with_alpha(0).is_transparent());
    }
}
