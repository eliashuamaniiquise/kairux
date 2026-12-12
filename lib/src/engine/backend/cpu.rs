//! CPU backend: executes the DisplayList with Kairux's current
//! algorithms (Painter + Surface + FontManager), rewriting
//! none of them. The clip stack mirrors the compositor's
//! PushClip/PopClip; every primitive receives the effective
//! clip (stack top), just as when the compositor passed
//! explicit clips to `Painter`.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::Color;
use crate::typography::{FontManager, FontManagerError};

use super::super::commands::DrawCommand;
use super::super::painter::{Painter, TypographyPaint};
use super::super::raster;
use super::super::surface::{Clip, ClipRegion, EffectiveClip, Surface};
use super::RenderBackend;

/// Software backend over its own RGB `Surface`.
pub(in super::super) struct CpuBackend {
    surface: Surface,
    clip_stack: Vec<ClipRegion>,
    last_raster_duration: Duration,
}

impl CpuBackend {
    pub(in super::super) fn new(surface: Surface) -> Self {
        Self {
            surface,
            clip_stack: Vec::new(),
            last_raster_duration: Duration::ZERO,
        }
    }

    /// Effective clip (axis fold + rotated regions) for the
    /// next painter/vector operation.
    fn effective_clip(&self) -> EffectiveClip {
        EffectiveClip::from_stack(&self.clip_stack, self.surface.dimensions())
    }
}

impl RenderBackend for CpuBackend {
    fn name(&self) -> &'static str {
        "cpu"
    }

    fn begin_frame(&mut self) {
        self.clip_stack.clear();
    }

    fn execute(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> Result<(), FontManagerError> {
        let started = Instant::now();
        for command in commands {
            match command {
                DrawCommand::Clear(color) => self.surface.fill_all(*color),
                DrawCommand::FillRoundedRect { rect, top, bottom } => {
                    let clip = self.effective_clip().axis;
                    Painter::paint_surface(&mut self.surface, clip, *rect, (*top, *bottom));
                }
                DrawCommand::DrawShadow { rect, depth } => {
                    let clip = self.effective_clip().axis;
                    Painter::shadow(
                        &mut self.surface,
                        clip,
                        (rect.x, rect.y),
                        (rect.width, rect.height),
                        rect.radius,
                        *depth,
                    );
                }
                DrawCommand::DrawImage {
                    image,
                    rect,
                    opacity,
                } => {
                    let clip = self.effective_clip().axis;
                    Painter::draw_image(&mut self.surface, *image, clip, *rect, *opacity);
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
                } => {
                    let clip = self.effective_clip().axis;
                    Painter::draw_typography(
                        &mut self.surface,
                        fonts,
                        TypographyPaint {
                            x: *x,
                            y: *y,
                            value,
                            color: *color,
                            family,
                            style,
                            clip,
                            wrap: *wrap,
                            align: *align,
                            max_width: *max_width,
                        },
                    )?;
                }
                DrawCommand::DrawPath {
                    path,
                    transform,
                    paint,
                } => {
                    let effective = self.effective_clip();
                    raster::draw_path(&mut self.surface, path, *transform, paint, &effective);
                }
                DrawCommand::PushClip(clip) => self.clip_stack.push(ClipRegion::Axis(*clip)),
                DrawCommand::PushTransformedClip { rect, transform } => {
                    // Rotated clips keep their exact rect test
                    // (per-pixel in the rasterizer); a singular
                    // transform clips everything away.
                    match transform.inverse() {
                        Some(inverse) => {
                            let bounds = transform.map_rect(*rect);
                            self.clip_stack.push(ClipRegion::Transformed {
                                rect: *rect,
                                inverse,
                                bounds: Clip {
                                    left: bounds.x.floor().max(0.0) as usize,
                                    top: bounds.y.floor().max(0.0) as usize,
                                    right: bounds.right().ceil().max(0.0) as usize,
                                    bottom: bounds.bottom().ceil().max(0.0) as usize,
                                },
                            });
                        }
                        None => self.clip_stack.push(ClipRegion::Axis(Clip {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        })),
                    }
                }
                // Empty stack on a malformed list: ignored
                // (execution must not fail on a stray PopClip).
                DrawCommand::PopClip => {
                    self.clip_stack.pop();
                }
            }
        }
        self.last_raster_duration = started.elapsed();
        Ok(())
    }

    fn finish_frame(&mut self) {}

    fn last_raster_duration(&self) -> Duration {
        self.last_raster_duration
    }

    fn resize_with_density(&mut self, width: usize, height: usize, density: f32) -> io::Result<()> {
        self.surface.resize_with_density(width, height, density)
    }

    fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.surface
            .resize_physical_with_density(physical_width, physical_height, density)
    }

    fn dimensions(&self) -> (usize, usize) {
        self.surface.dimensions()
    }

    fn pixel_dimensions(&self) -> (usize, usize) {
        self.surface.pixel_dimensions()
    }

    fn density(&self) -> f32 {
        self.surface.density()
    }

    fn background_color(&self) -> Color {
        self.surface.background()
    }

    fn pixels(&self) -> Option<&[Color]> {
        Some(self.surface.pixels())
    }

    fn write_ppm(&self, output: &mut dyn Write) -> io::Result<()> {
        self.surface.write_ppm(output)
    }

    fn write_terminal(&self, output: &mut dyn Write) -> io::Result<()> {
        self.surface.write_terminal(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Paint, Transform2D};
    use crate::engine::commands::DrawCommand;
    use crate::engine::display_list::DisplayList;
    use crate::engine::painter::RoundedRect;
    use crate::typography::{FontFamily, TextStyle};

    fn backend(width: usize, height: usize) -> CpuBackend {
        CpuBackend::new(Surface::new(width, height, Color(0, 0, 0)).unwrap())
    }

    #[test]
    fn fill_respects_push_clip_bounds() {
        let mut backend = backend(20, 10);
        let mut fonts = FontManager::with_builtin_fonts().unwrap();
        let mut list = DisplayList::new();
        list.push(DrawCommand::PushClip(Clip {
            left: 2,
            top: 0,
            right: 10,
            bottom: 10,
        }));
        list.push(DrawCommand::FillRoundedRect {
            rect: RoundedRect {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
                radius: 0,
            },
            top: Color(255, 0, 0),
            bottom: Color(255, 0, 0),
        });
        list.push(DrawCommand::PopClip);
        backend.execute(list.commands(), &mut fonts).unwrap();
        // Inside the clip (2..10): red; outside: the black background.
        assert_eq!(backend.surface.pixels()[5 * 20 + 5], Color(255, 0, 0));
        assert_eq!(backend.surface.pixels()[5 * 20 + 1], Color(0, 0, 0));
        assert_eq!(backend.surface.pixels()[5 * 20 + 15], Color(0, 0, 0));
    }

    #[test]
    fn gradient_and_rounded_corners_execute() {
        let mut backend = backend(20, 10);
        let mut fonts = FontManager::with_builtin_fonts().unwrap();
        let mut list = DisplayList::new();
        list.push(DrawCommand::FillRoundedRect {
            rect: RoundedRect {
                x: 2,
                y: 2,
                width: 16,
                height: 6,
                radius: 3,
            },
            top: Color(200, 0, 0),
            bottom: Color(0, 0, 200),
        });
        backend.execute(list.commands(), &mut fonts).unwrap();
        let pixels = backend.surface.pixels();
        // Rounded corner outside the rect: still the background.
        assert_eq!(pixels[2 * 20 + 2], Color(0, 0, 0));
        // Upper center: near the top color; lower rows: gradient.
        assert_ne!(pixels[3 * 20 + 10], Color(0, 0, 0));
        assert_ne!(pixels[6 * 20 + 10], Color(0, 0, 0));
    }

    #[test]
    fn text_command_paints_glyph_coverage() {
        let mut backend = backend(120, 40);
        let mut fonts = FontManager::with_builtin_fonts().unwrap();
        let family = FontFamily::default();
        let mut list = DisplayList::new();
        list.push(DrawCommand::DrawText {
            x: 2,
            y: 2,
            value: "Hola",
            color: Color(255, 255, 255),
            family: &family,
            style: TextStyle::default(),
            wrap: crate::typography::TextWrap::None,
            align: crate::typography::TextAlign::Start,
            max_width: None,
        });
        backend.execute(list.commands(), &mut fonts).unwrap();
        assert!(
            backend
                .surface
                .pixels()
                .iter()
                .any(|&c| c != Color(0, 0, 0)),
            "text must paint coverage over the background"
        );
    }

    #[test]
    fn transformed_clip_rejects_pixels_outside_the_rotated_rect() {
        // Clip: local rect (-10,10)² rotated 45° around (20,15).
        // A full-surface DrawPath fill must only paint the
        // diamond, not its axis bounds' corners.
        let mut backend = backend(40, 30);
        let mut fonts = FontManager::with_builtin_fonts().unwrap();
        let transform = Transform2D::from_translation(20.0, 15.0)
            .concat(Transform2D::from_rotation(core::f32::consts::FRAC_PI_4));
        let mut path = crate::core::Path::new();
        path.add_rect(crate::core::Rect::new(-30.0, -30.0, 60.0, 60.0));
        let mut list = DisplayList::new();
        list.push(DrawCommand::Clear(Color(0, 0, 0)));
        list.push(DrawCommand::PushTransformedClip {
            rect: crate::core::Rect::new(-10.0, -10.0, 20.0, 20.0),
            transform,
        });
        list.push(DrawCommand::DrawPath {
            path,
            transform: Transform2D::IDENTITY,
            paint: Paint::solid(Color(255, 0, 0)),
        });
        list.push(DrawCommand::PopClip);
        backend.execute(list.commands(), &mut fonts).unwrap();
        let pixels = backend.surface.pixels();
        // Center of the diamond: painted.
        assert_eq!(pixels[15 * 40 + 20], Color(255, 0, 0));
        // Corner of the axis bounds, outside the rotated rect:
        // must stay black (this is what bounds-clipping got wrong).
        assert_eq!(pixels[4 * 40 + 9], Color(0, 0, 0));
        assert_eq!(pixels[15 * 40 + 36], Color(0, 0, 0));
    }

    #[test]
    fn empty_list_and_unbalanced_pop_are_noops() {
        let mut backend = backend(10, 10);
        let mut fonts = FontManager::with_builtin_fonts().unwrap();
        backend.execute(&[], &mut fonts).unwrap();
        backend
            .execute(&[DrawCommand::PopClip], &mut fonts)
            .unwrap();
        assert!(
            backend
                .surface
                .pixels()
                .iter()
                .all(|&c| c == Color(0, 0, 0))
        );
        assert_eq!(
            backend.last_raster_duration(),
            backend.last_raster_duration()
        );
    }
}
