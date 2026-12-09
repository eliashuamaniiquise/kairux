//! Presentación nativa mediante X11, con un visual TrueColor.
mod x11;

use std::{ffi::CStr, io, ptr};

use crate::{ButtonId, Color, Frame, View};
use x11::*;

const WHEEL_STEP: isize = 18;

struct Connection(*mut Display);

impl Drop for Connection {
    fn drop(&mut self) {
        // El cierre libera también las ventanas y recursos X11 de esta conexión.
        unsafe { XCloseDisplay(self.0) };
    }
}

struct Image {
    raw: *mut XImage,
    width: c_uint,
    height: c_uint,
}

impl Drop for Image {
    fn drop(&mut self) {
        // XDestroyImage libera la imagen y el búfer obtenido con calloc.
        unsafe { XDestroyImage(self.raw) };
    }
}

fn scaled_extent(extent: usize, scale: usize) -> io::Result<c_uint> {
    extent
        .checked_mul(scale)
        .filter(|&pixels| (1..=i16::MAX as usize).contains(&pixels))
        .map(|pixels| pixels as c_uint)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "dimensiones X11 inválidas"))
}

fn channel(value: u8, mask: c_ulong) -> c_ulong {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = (mask >> shift) as u128;
    ((((u128::from(value) * max + 127) / 255) as c_ulong) << shift) & mask
}

fn pixel(Color(red, green, blue): Color, visual: &Visual) -> c_ulong {
    channel(red, visual.red_mask)
        | channel(green, visual.green_mask)
        | channel(blue, visual.blue_mask)
}

impl Image {
    fn new(
        display: *mut Display,
        visual: *mut Visual,
        depth: c_int,
        width: c_uint,
        height: c_uint,
    ) -> io::Result<Self> {
        // X11 admite hasta 32 bits por píxel. Con alineación de 32 bits,
        // cuatro bytes por píxel también cubren el relleno de cada fila.
        let data = unsafe { calloc(width as usize * height as usize, 4) };
        if data.is_null() {
            return Err(io::Error::other("no se pudo reservar la imagen X11"));
        }
        let image = unsafe {
            XCreateImage(
                display,
                visual,
                depth as c_uint,
                Z_PIXMAP,
                0,
                data.cast(),
                width,
                height,
                32,
                0,
            )
        };
        if image.is_null() {
            unsafe { free(data) };
            return Err(io::Error::other("no se pudo crear la imagen X11"));
        }
        Ok(Self {
            raw: image,
            width,
            height,
        })
    }

    fn update(&self, frame: &Frame, scale: usize, visual: &Visual) {
        let (width, _) = frame.dimensions();
        let (physical_width, _) = frame.pixel_dimensions();
        let density = physical_width / width;
        if density != 1 {
            for y in 0..self.height as usize {
                let source_y = y * density / scale;
                let row = &frame.pixels()[source_y * physical_width..][..physical_width];
                for x in 0..self.width as usize {
                    let color = row[x * density / scale];
                    unsafe { XPutPixel(self.raw, x as c_int, y as c_int, pixel(color, visual)) };
                }
            }
            return;
        }
        for (y, row) in frame.pixels().chunks_exact(width).enumerate() {
            for (x, &color) in row.iter().enumerate() {
                let value = pixel(color, visual);
                let left = x * scale;
                let top = y * scale;
                let right = (left + scale).min(self.width as usize);
                let bottom = (top + scale).min(self.height as usize);
                for py in top..bottom {
                    for px in left..right {
                        unsafe { XPutPixel(self.raw, px as c_int, py as c_int, value) };
                    }
                }
            }
        }
    }
}

/// Muestra un búfer en una ventana X11 y ejecuta el bucle de eventos hasta su cierre.
/// Redimensionar vuelve a componer el árbol actual con el nuevo espacio disponible.
/// Tras un clic, la aplicación puede actualizar su estado y devolver una nueva vista.
pub fn run(
    title: &CStr,
    mut frame: Frame,
    mut root: View,
    scale: usize,
    mut on_click: impl FnMut(ButtonId) -> View,
) -> io::Result<()> {
    let (width, height) = frame.dimensions();
    let width = scaled_extent(width, scale)?;
    let height = scaled_extent(height, scale)?;
    let display = unsafe { XOpenDisplay(ptr::null()) };
    if display.is_null() {
        return Err(io::Error::other(
            "no se pudo abrir el servidor X11; revisa DISPLAY",
        ));
    }
    let _connection = Connection(display);

    // Todos estos recursos pertenecen a la conexión y al screen predeterminado.
    let screen = unsafe { XDefaultScreen(display) };
    let visual_ptr = unsafe { XDefaultVisual(display, screen) };
    let visual = unsafe { visual_ptr.as_ref() }
        .filter(|visual| visual.class == TRUE_COLOR)
        .ok_or_else(|| io::Error::other("Kairux requiere un visual X11 TrueColor"))?;
    let depth = unsafe { XDefaultDepth(display, screen) };
    let gc = unsafe { XDefaultGC(display, screen) };
    let mut delete = unsafe { XInternAtom(display, c"WM_DELETE_WINDOW".as_ptr(), 0) };
    let protocols = unsafe { XInternAtom(display, c"WM_PROTOCOLS".as_ptr(), 0) };

    frame.render(&root);
    let mut image = Image::new(display, visual_ptr, depth, width, height)?;
    image.update(&frame, scale, visual);
    let window = unsafe {
        XCreateSimpleWindow(
            display,
            XRootWindow(display, screen),
            0,
            0,
            width,
            height,
            0,
            0,
            pixel(frame.background(), visual),
        )
    };

    let present = |image: &Image| unsafe {
        XPutImage(
            display,
            window,
            gc,
            image.raw,
            0,
            0,
            0,
            0,
            image.width,
            image.height,
        );
        XFlush(display);
    };

    let (natural_width, natural_height) = Frame::intrinsic_size(&root);
    let mut size_hints = SizeHints::minimum(
        natural_width.saturating_mul(scale).clamp(1, width as usize) as c_int,
        natural_height
            .saturating_mul(scale)
            .clamp(1, height as usize) as c_int,
    );
    unsafe {
        XStoreName(display, window, title.as_ptr());
        XSetWMNormalHints(display, window, &mut size_hints);
        if XSetWMProtocols(display, window, &mut delete, 1) == 0 {
            return Err(io::Error::other(
                "no se pudo registrar el cierre de la ventana X11",
            ));
        }
        XSelectInput(display, window, WINDOW_EVENTS);
        XMapWindow(display, window);
    }

    let mut event = XEvent { pad: [0; 24] };
    loop {
        // XNextEvent inicializa el miembro activo de la unión para cada tipo.
        unsafe { XNextEvent(display, &mut event) };
        let kind = unsafe { event.kind };
        match kind {
            EXPOSE => present(&image),
            CONFIGURE_NOTIFY => {
                let config = unsafe { event.configure };
                if config.window != window
                    || !(1..=u16::MAX as c_int).contains(&config.width)
                    || !(1..=u16::MAX as c_int).contains(&config.height)
                {
                    continue;
                }
                let width = config.width as c_uint;
                let height = config.height as c_uint;
                if (width, height) == (image.width, image.height) {
                    continue;
                }
                let next_image = Image::new(display, visual_ptr, depth, width, height)?;
                frame.resize(
                    (width as usize).div_ceil(scale),
                    (height as usize).div_ceil(scale),
                )?;
                frame.render(&root);
                next_image.update(&frame, scale, visual);
                image = next_image;
                present(&image);
            }
            BUTTON_PRESS | BUTTON_RELEASE => {
                let pointer = unsafe { event.button };
                // Una liberación fuera de la ventana también cancela la pulsación.
                let logical = |value, extent| {
                    usize::try_from(value)
                        .ok()
                        .filter(|&value| value < extent as usize)
                        .map_or(usize::MAX, |value| value / scale)
                };
                let x = logical(pointer.x, image.width);
                let y = logical(pointer.y, image.height);
                let repaint = match (kind, pointer.button) {
                    (BUTTON_PRESS, PRIMARY_BUTTON) => frame.pointer_down(x, y),
                    (BUTTON_RELEASE, PRIMARY_BUTTON) => {
                        let was_pressed = frame.pressed_button().is_some();
                        if let Some(id) = frame.pointer_up(x, y) {
                            root = on_click(id);
                        }
                        was_pressed
                    }
                    (BUTTON_PRESS, WHEEL_UP | WHEEL_DOWN) => {
                        let delta = if pointer.button == WHEEL_UP {
                            -WHEEL_STEP
                        } else {
                            WHEEL_STEP
                        };
                        frame.scroll_vertical(x, y, delta)
                    }
                    _ => false,
                };
                if repaint {
                    frame.render(&root);
                    image.update(&frame, scale, visual);
                    present(&image);
                }
            }
            CLIENT_MESSAGE => {
                let message = unsafe { event.client };
                if message.window == window
                    && message.message_type == protocols
                    && message.format == 32
                    && message.data[0] as c_ulong == delete
                {
                    return Ok(());
                }
            }
            DESTROY_NOTIFY => return Ok(()),
            _ => {}
        }
    }
}
