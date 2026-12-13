//! Ventana nativa con Win32 y presentación del búfer RGB mediante GDI.
mod win32;

use std::{cell::RefCell, io, ptr, sync::OnceLock};

use crate::runtime::{Application, Event, EventOutcome, PointerButton, Runtime};
use crate::{Color, Frame};
use win32::*;

// La propiedad guarda el bitmap de la ventana durante el bucle de mensajes.
const BITMAP_PROPERTY: [u16; 12] = {
    const NAME: &[u8; 12] = b"Kairux.DIB1\0";
    let mut wide = [0; NAME.len()];
    let mut index = 0;
    while index < NAME.len() {
        wide[index] = NAME[index] as u16;
        index += 1;
    }
    wide
};
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

struct Bitmap {
    pixels: RefCell<Vec<u32>>,
    info: BitmapInfo,
    dest_width: i32,
    dest_height: i32,
}

impl Bitmap {
    fn new(frame: &Frame, scale: usize) -> io::Result<Self> {
        let (width, height) = frame.dimensions();
        let dest_width = scaled_extent(width, scale)?;
        let dest_height = scaled_extent(height, scale)?;
        let (pixel_width, pixel_height) = frame.pixel_dimensions();
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(frame.pixels().len())
            .map_err(io::Error::other)?;
        pixels.resize(frame.pixels().len(), 0);

        Ok(Self {
            pixels: RefCell::new(pixels),
            info: BitmapInfo {
                header: BitmapHeader {
                    size: size_of::<BitmapHeader>() as u32,
                    width: pixel_width as i32,
                    height: -(pixel_height as i32),
                    planes: 1,
                    bit_count: 32,
                    compression: BI_RGB,
                    size_image: 0,
                    x_pixels_per_meter: 0,
                    y_pixels_per_meter: 0,
                    colors_used: 0,
                    colors_important: 0,
                },
                colors: [0; 4],
            },
            dest_width,
            dest_height,
        })
    }

    fn update(&self, frame: &Frame) {
        for (pixel, &Color(red, green, blue)) in
            self.pixels.borrow_mut().iter_mut().zip(frame.pixels())
        {
            *pixel = u32::from_le_bytes([blue, green, red, 0]);
        }
    }

    fn paint(&self, hdc: Hdc) {
        // Win32 puede enviar mensajes síncronos. El callback solo lee el búfer.
        if let Ok(pixels) = self.pixels.try_borrow() {
            unsafe {
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    self.dest_width,
                    self.dest_height,
                    0,
                    0,
                    self.info.header.width,
                    -self.info.header.height,
                    pixels.as_ptr().cast(),
                    &self.info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }
    }
}

struct Window(Hwnd);

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                RemovePropW(self.0, BITMAP_PROPERTY.as_ptr());
                DestroyWindow(self.0);
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wparam: WParam,
    lparam: LParam,
) -> isize {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut paint = PaintStruct::default();
                let hdc = BeginPaint(hwnd, &mut paint);
                if !hdc.is_null() {
                    let bitmap = GetPropW(hwnd, BITMAP_PROPERTY.as_ptr()).cast::<Bitmap>();
                    // run conserva el bitmap hasta que la ventana elimina la propiedad.
                    if let Some(bitmap) = bitmap.as_ref() {
                        bitmap.paint(hdc);
                    }
                    EndPaint(hwnd, &paint);
                }
                0
            }
            WM_DESTROY => {
                if !GetPropW(hwnd, BITMAP_PROPERTY.as_ptr()).is_null() {
                    PostQuitMessage(0);
                }
                0
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, BITMAP_PROPERTY.as_ptr());
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn register_class(instance: Instance, name: &[u16]) -> io::Result<()> {
    static REGISTRATION: OnceLock<Result<(), i32>> = OnceLock::new();
    match *REGISTRATION.get_or_init(|| {
        let class = WindowClass {
            style: 0,
            proc: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: ptr::null_mut(),
            cursor: unsafe { LoadCursorW(ptr::null_mut(), ptr::without_provenance(IDC_ARROW)) },
            background: ptr::null_mut(),
            menu_name: ptr::null(),
            class_name: name.as_ptr(),
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
        } else {
            Ok(())
        }
    }) {
        Ok(()) => Ok(()),
        Err(code) => Err(io::Error::from_raw_os_error(code)),
    }
}

fn scaled_extent(extent: usize, scale: usize) -> io::Result<i32> {
    extent
        .checked_mul(scale)
        .filter(|&pixels| (1..=i16::MAX as usize).contains(&pixels))
        .map(|pixels| pixels as i32)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "dimensiones Win32 inválidas"))
}

fn pointer_position(position: LParam, scale: usize) -> (usize, usize) {
    // Win32 empaqueta X e Y como enteros de 16 bits con signo.
    let coordinate =
        |signed: i16| usize::try_from(signed).map_or(usize::MAX, |value| value / scale);
    (
        coordinate(position as i16),
        coordinate((position >> 16) as i16),
    )
}

/// Abre una ventana Win32 en el hilo de UI y procesa sus mensajes hasta el cierre.
/// Tras un clic, la aplicación puede actualizar su estado y devolver una nueva vista.
pub fn run<A: Application>(mut runtime: Runtime<A>, scale: usize) -> io::Result<()> {
    let title: Vec<_> = runtime
        .config()
        .title()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect();
    let class: Vec<_> = "Kairux.Surface.1".encode_utf16().chain([0]).collect();
    let bitmap = Bitmap::new(runtime.frame(), scale)?;
    bitmap.update(runtime.frame());

    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    if instance.is_null() {
        return Err(io::Error::last_os_error());
    }
    register_class(instance, &class)?;
    let mut rect = Rect {
        right: bitmap.dest_width,
        bottom: bitmap.dest_height,
        ..Rect::default()
    };
    if unsafe { AdjustWindowRectEx(&mut rect, STYLE, 0, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _window = Window(hwnd);
    let bitmap_ptr = ptr::from_ref(&bitmap).cast_mut().cast();
    if unsafe { SetPropW(hwnd, BITMAP_PROPERTY.as_ptr(), bitmap_ptr) } == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };

    let mut message = Message::default();
    loop {
        match unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } {
            -1 => return Err(io::Error::last_os_error()),
            0 => return Ok(()),
            _ => {}
        }
        let outcome = match (message.hwnd == hwnd, message.message) {
            (true, WM_LBUTTONDOWN) => {
                unsafe { SetCapture(hwnd) };
                let (x, y) = pointer_position(message.lparam, scale);
                runtime.dispatch(Event::PointerDown {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })
            }
            (true, WM_LBUTTONUP) => {
                let captured = unsafe { GetCapture() } == hwnd;
                let (x, y) = if captured {
                    unsafe { ReleaseCapture() };
                    pointer_position(message.lparam, scale)
                } else {
                    (usize::MAX, usize::MAX)
                };
                runtime.dispatch(Event::PointerUp {
                    button: PointerButton::Primary,
                    pointer: kairux::runtime::PointerId::PRIMARY,
                    device: kairux::runtime::PointerDevice::Mouse,
                    time_us: 0,
                    modifiers: Default::default(),
                    x,
                    y,
                })
            }
            _ => {
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                Ok(EventOutcome::default())
            }
        }?;
        let repaint = outcome.render_needed;
        if repaint {
            runtime.render()?;
            bitmap.update(runtime.frame());
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }
}
