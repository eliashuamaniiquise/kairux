#[cfg(any(target_os = "android", target_os = "ios"))]
use kairux::Color;
#[cfg(any(target_os = "android", target_os = "ios", test))]
use kairux::{ButtonId, Frame, View};

#[cfg(any(target_os = "android", target_os = "ios", test))]
mod school_ui;
#[cfg(any(target_os = "android", target_os = "ios", test))]
use school_ui::School;

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "ios")]
pub mod ios;

#[cfg(any(target_os = "android", target_os = "ios", test))]
pub struct Surface {
    school: School,
    tree: View,
    frame: Frame,
    drag: Option<Drag>,
    glide: Option<Glide>,
    reduce_motion: bool,
    insets: [usize; 4],
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
struct Drag {
    origin: (usize, usize),
    start_y: i32,
    last_y: i32,
    scrolling: bool,
    last_ms: u64,
    velocity: f64,
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
struct Glide {
    origin: (usize, usize),
    velocity: f64,
    remainder: f64,
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
impl Surface {
    fn new(dark: bool, selected: u64, reduce_motion: bool) -> std::io::Result<Self> {
        let school = School::new(dark, (selected != 0).then_some(ButtonId(selected)));
        let tree = school.view();
        let mut frame = Frame::new(1, 1, school.theme.colors.surface)?;
        frame.render(&tree);
        Ok(Self {
            school,
            tree,
            frame,
            drag: None,
            glide: None,
            reduce_motion,
            insets: [0; 4],
        })
    }

    fn rebuild(&mut self) {
        use kairux::widgets::{column, expanded, row, sized_box};
        let [left, top, right, bottom] = self.insets;
        let view = self.school.view();
        if self.insets == [0; 4] {
            self.tree = view;
            return;
        }
        let body = column([
            sized_box(None, Some(top), None),
            expanded(view),
            sized_box(None, Some(bottom), None),
        ])
        .stretch();
        self.tree = row([
            sized_box(Some(left), None, None),
            expanded(body),
            sized_box(Some(right), None, None),
        ])
        .stretch();
    }

    #[cfg(target_os = "android")]
    fn set_insets(&mut self, insets: [usize; 4]) -> bool {
        if self.insets == insets {
            return false;
        }
        self.insets = insets;
        self.rebuild();
        self.frame.render(&self.tree);
        true
    }

    fn resize(&mut self, width: usize, height: usize, density: usize) -> bool {
        let pixel_size = (
            width.saturating_mul(density),
            height.saturating_mul(density),
        );
        if self.frame.dimensions() != (width, height) || self.frame.pixel_dimensions() != pixel_size
        {
            if self
                .frame
                .resize_with_density(width, height, density)
                .is_err()
            {
                return false;
            }
            self.drag = None;
            self.glide = None;
            self.frame.render(&self.tree);
        }
        true
    }

    fn pointer(&mut self, phase: i32, x: i32, y: i32, time_ms: u64) -> bool {
        let position = (
            usize::try_from(x).unwrap_or(usize::MAX),
            usize::try_from(y).unwrap_or(usize::MAX),
        );
        let repaint = match phase {
            0 => {
                self.glide = None;
                self.drag = Some(Drag {
                    origin: position,
                    start_y: y,
                    last_y: y,
                    scrolling: false,
                    last_ms: time_ms,
                    velocity: 0.0,
                });
                self.frame.pointer_down(position.0, position.1)
            }
            1 => {
                let drag = self.drag.take();
                if let Some(drag) = &drag
                    && drag.scrolling
                    && time_ms.saturating_sub(drag.last_ms) < 90
                    && drag.velocity.abs() > 0.12
                {
                    self.glide = Some(Glide {
                        origin: drag.origin,
                        velocity: drag.velocity,
                        remainder: 0.0,
                    });
                }
                let tap = drag.is_some_and(|drag| !drag.scrolling && drag.start_y.abs_diff(y) < 8);
                if tap {
                    let was_pressed = self.frame.pressed_button().is_some();
                    if let Some(id) = self.frame.pointer_up(position.0, position.1)
                        && self.school.select(id)
                    {
                        if self.reduce_motion {
                            self.school.finish_transitions();
                        }
                        self.rebuild();
                    }
                    was_pressed
                } else {
                    self.frame.pointer_cancel()
                }
            }
            2 => {
                let Some(drag) = &mut self.drag else {
                    return false;
                };
                let mut cancelled = false;
                if !drag.scrolling && drag.start_y.abs_diff(y) >= 8 {
                    drag.scrolling = true;
                    cancelled = self.frame.pointer_cancel();
                }
                if drag.scrolling {
                    let delta = drag.last_y as isize - y as isize;
                    let elapsed = time_ms.saturating_sub(drag.last_ms).max(1) as f64;
                    let sample = (delta as f64 / elapsed).clamp(-3.0, 3.0);
                    drag.velocity = drag.velocity * 0.45 + sample * 0.55;
                    drag.last_y = y;
                    drag.last_ms = time_ms;
                    self.frame
                        .scroll_vertical(drag.origin.0, drag.origin.1, delta)
                        || cancelled
                } else {
                    false
                }
            }
            _ => {
                self.drag = None;
                self.glide = None;
                self.frame.pointer_cancel()
            }
        };
        if repaint {
            self.frame.render(&self.tree);
        }
        repaint
    }

    fn tick(&mut self, elapsed_ms: u32) -> bool {
        let animated = self.school.advance(elapsed_ms.clamp(1, 100));
        if animated {
            self.rebuild();
        }
        let mut scrolled = false;
        if let Some(mut glide) = self.glide.take() {
            let elapsed = f64::from(elapsed_ms.clamp(1, 32));
            let remaining = (-elapsed / 116.0).exp();
            let travel = glide.remainder + glide.velocity * 116.0 * (1.0 - remaining);
            let delta = travel.trunc() as isize;
            if delta != 0 {
                scrolled = self
                    .frame
                    .scroll_vertical(glide.origin.0, glide.origin.1, delta);
            }
            glide.remainder = travel - delta as f64;
            glide.velocity *= remaining;
            if (delta == 0 || scrolled) && glide.velocity.abs() >= 0.035 {
                self.glide = Some(glide);
            }
        }
        if animated || scrolled {
            self.frame.render(&self.tree);
        }
        animated || scrolled || self.glide.is_some()
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn rgba(&self, output: &mut [u8], stride: usize) -> bool {
        let (width, height) = self.frame.pixel_dimensions();
        let Some(bytes_per_row) = width.checked_mul(4) else {
            return false;
        };
        if stride < bytes_per_row
            || height
                .checked_mul(stride)
                .is_none_or(|count| count > output.len())
        {
            return false;
        }
        for (source, dest) in self
            .frame
            .pixels()
            .chunks_exact(width)
            .zip(output.chunks_exact_mut(stride))
        {
            for (&Color(red, green, blue), pixel) in source.iter().zip(dest.as_chunks_mut::<4>().0)
            {
                *pixel = [red, green, blue, 255];
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(width: usize, height: usize) -> Box<Surface> {
        let mut surface = Box::new(Surface::new(false, 0, false).unwrap());
        assert!(surface.resize(width, height, 1));
        surface
    }

    #[test]
    fn tap_paints_pressed_state_before_opening_record() {
        let mut app = surface(376, 870);
        let tonal = app.school.theme.colors.primary_container;
        let palette_pixel = |app: &Surface, row: usize| app.frame.pixels()[row * 376 + 180];
        let y = (0..870)
            .find(|&row| palette_pixel(&app, row) == tonal)
            .unwrap()
            + 5;
        assert_eq!(palette_pixel(&app, y), tonal);
        assert!(app.pointer(0, 180, y as i32, 200));
        assert_ne!(palette_pixel(&app, y), tonal);
        assert_eq!(app.school.selection(), None);
        assert!(app.pointer(1, 180, y as i32, 240));
        assert_eq!(app.school.selection(), Some(ButtonId(1)));
    }

    #[test]
    fn swipe_glides_and_a_new_touch_stops_it() {
        let mut app = surface(376, 580);
        app.pointer(0, 160, 470, 100);
        assert!(app.pointer(2, 160, 435, 130));
        assert!(app.pointer(2, 160, 395, 150));
        app.pointer(1, 160, 395, 156);
        let before = app.frame.pixels().to_vec();
        assert!(app.tick(16));
        assert_ne!(app.frame.pixels(), before);
        assert_eq!(app.school.selection(), None);
        app.pointer(0, 160, 310, 180);
        assert!(!app.tick(16));
    }
}
