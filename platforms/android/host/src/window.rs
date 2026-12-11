//! Ventana nativa: propiedad de la referencia y presentación
//! del framebuffer propio en el formato del sistema.
//!
//! Invariante de presentación: `ANativeWindow_lock` devuelve
//! un búfer cuyo `stride` (en píxeles) puede ser mayor que el
//! ancho; se escribe solo dentro de `width` y cada fila se
//! lee del stride. Todo lock exitoso se cierra con
//! `unlockAndPost`, también ante formato inesperado.

use std::ffi::c_void;
#[cfg(target_os = "android")]
use std::io;

#[cfg(target_os = "android")]
use kairux::Frame;
use kairux::Color;

use super::ffi::*;

/// Referencia adquirida a una `ANativeWindow`.
///
/// Se adquiere en `onNativeWindowCreated` y se libera en
/// `onNativeWindowDestroyed` (al soltar la guarda), nunca
/// después de ese callback sin la referencia.
pub(super) struct NativeWindow {
    ptr: *mut c_void,
}

impl NativeWindow {
    pub(super) fn raw(&self) -> *mut c_void {
        self.ptr
    }

    #[cfg(target_os = "android")]
    pub(super) fn acquire(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: el framework entrega un puntero válido durante
        // el callback; acquire incrementa su conteo de referencias.
        unsafe { ANativeWindow_acquire(ptr) };
        Some(Self { ptr })
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn acquire(_ptr: *mut c_void) -> Option<Self> {
        None
    }

    #[cfg(target_os = "android")]
    pub(super) fn width(&self) -> i32 {
        // SAFETY: la guarda mantiene viva la ventana.
        unsafe { ANativeWindow_getWidth(self.ptr) }
    }

    #[cfg(target_os = "android")]
    pub(super) fn height(&self) -> i32 {
        // SAFETY: la guarda mantiene viva la ventana.
        unsafe { ANativeWindow_getHeight(self.ptr) }
    }
}

#[cfg(target_os = "android")]
impl Drop for NativeWindow {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: referencia adquirida en `acquire`, liberada una vez.
            unsafe { ANativeWindow_release(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Escribe una fila RGB24 → RGBA8888 opaco. El resto del
/// destino (padding de stride) no se toca.
pub(super) fn write_rgba_row(dst: &mut [u8], src: &[Color]) {
    for (dst, pixel) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.iter()) {
        dst.copy_from_slice(&[pixel.0, pixel.1, pixel.2, 255]);
    }
}

/// Densidad desde el valor DPI de `AConfiguration`:
/// 0 = por defecto (160), cualquier otro en 1..=1280 es
/// `dpi / 160`; el resto (incl. el centinela ANY=0xfffe) no
/// es una densidad utilizable.
pub(super) fn density_from_dpi(dpi: i32) -> Option<f32> {
    match dpi {
        0 => Some(1.0),
        1..=1280 => Some(dpi as f32 / 160.0),
        _ => None,
    }
}

/// Tiempos de una presentación (solo se miden si hay contadores).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PresentTimings {
    pub(super) lock: std::time::Duration,
    pub(super) convert: std::time::Duration,
    pub(super) unlock: std::time::Duration,
}

/// Contadores agregados de rendimiento (opt-in; desactivados en
/// funcionamiento normal: sin coste por frame). Guarda además
/// las últimas duraciones totales de presentación en un anillo
/// fijo para percentiles sin asignaciones por frame.
#[derive(Debug)]
pub(super) struct PerfCounters {
    pub(super) presents: u64,
    pub(super) tick_count: u64,
    pub(super) renders: u64,
    lock_ns: u64,
    convert_ns: u64,
    unlock_ns: u64,
    tick_ns: u64,
    render_ns: u64,
    present_totals_ns: [u64; 256],
    present_totals_next: usize,
    present_totals_stored: usize,
}

impl Default for PerfCounters {
    fn default() -> Self {
        Self {
            presents: 0,
            tick_count: 0,
            renders: 0,
            lock_ns: 0,
            convert_ns: 0,
            unlock_ns: 0,
            tick_ns: 0,
            render_ns: 0,
            present_totals_ns: [0; 256],
            present_totals_next: 0,
            present_totals_stored: 0,
        }
    }
}

/// Percentil (0..=100) sobre una muestra ordenada ascendente.
fn percentile(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (pct * sorted.len()).div_ceil(100).max(1).min(sorted.len());
    sorted[rank - 1]
}

impl PerfCounters {
    pub(super) fn record_present(&mut self, timings: PresentTimings) {
        self.presents += 1;
        self.lock_ns += timings.lock.as_nanos() as u64;
        self.convert_ns += timings.convert.as_nanos() as u64;
        self.unlock_ns += timings.unlock.as_nanos() as u64;
        let total = timings.lock.as_nanos() as u64
            + timings.convert.as_nanos() as u64
            + timings.unlock.as_nanos() as u64;
        self.present_totals_ns[self.present_totals_next] = total;
        self.present_totals_next = (self.present_totals_next + 1) % self.present_totals_ns.len();
        self.present_totals_stored = self
            .present_totals_stored
            .min(self.present_totals_ns.len() - 1)
            + 1;
    }

    pub(super) fn record_tick(&mut self, duration: std::time::Duration) {
        self.tick_count += 1;
        self.tick_ns += duration.as_nanos() as u64;
    }

    pub(super) fn record_render(&mut self, duration: std::time::Duration) {
        self.renders += 1;
        self.render_ns += duration.as_nanos() as u64;
    }

    /// Línea de resumen con medias y percentiles de presentación
    /// (asigna solo al resumir; nunca en el camino caliente).
    pub(super) fn summary(&self) -> String {
        let avg = |total: u64, count: u64| -> u64 {
            total.checked_div(count).unwrap_or(0)
        };
        let mut sorted = self.present_totals_ns[..self.present_totals_stored].to_vec();
        sorted.sort_unstable();
        format!(
            "perf presents={} lock_avg_us={} convert_avg_us={} unlock_avg_us={} \
             present_median_us={} present_p95_us={} present_p99_us={} present_samples={} \
             renders={} render_avg_us={} ticks={} tick_avg_us={}",
            self.presents,
            avg(self.lock_ns, self.presents) / 1000,
            avg(self.convert_ns, self.presents) / 1000,
            avg(self.unlock_ns, self.presents) / 1000,
            percentile(&sorted, 50) / 1000,
            percentile(&sorted, 95) / 1000,
            percentile(&sorted, 99) / 1000,
            sorted.len(),
            self.renders,
            avg(self.render_ns, self.renders) / 1000,
            self.tick_count,
            avg(self.tick_ns, self.tick_count) / 1000,
        )
    }
}

/// Rellena una fila del destino con un color RGBA opaco.
pub(super) fn fill_rgba_row(dst: &mut [u8], color: Color) {
    for chunk in dst.as_chunks_mut::<4>().0.iter_mut() {
        chunk.copy_from_slice(&[color.0, color.1, color.2, 255]);
    }
}

/// Densidad actual según la configuración del asset manager de
/// la actividad (solo Android; fuera devuelve `None`).
#[cfg(target_os = "android")]
pub(super) fn density_from_activity(activity: *const ANativeActivity) -> Option<f32> {
    if activity.is_null() {
        return None;
    }
    // SAFETY: activity y su asset_manager los posee el framework
    // durante toda la vida de la actividad; la configuración se
    // crea y se libera aquí mismo en este hilo.
    unsafe {
        let config = AConfiguration_new();
        if config.is_null() {
            return None;
        }
        AConfiguration_fromAssetManager(config, (*activity).asset_manager);
        let dpi = AConfiguration_getDensity(config);
        AConfiguration_delete(config);
        density_from_dpi(dpi)
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn density_from_activity(_activity: *const ANativeActivity) -> Option<f32> {
    None
}

/// Colocación del frame dentro de la ventana física completa.
#[derive(Clone, Copy)]
pub(super) struct PresentPlacement {
    pub(super) offset_x: i32,
    pub(super) offset_y: i32,
    pub(super) window_width: i32,
    pub(super) window_height: i32,
    pub(super) background: Color,
}

/// Presenta el framebuffer del `Frame` en la ventana nativa,
/// desplazado al origen físico del rectángulo de contenido.
///
/// La geometría de búferes se fija a las dimensiones completas
/// de la ventana; el frame (ya dimensionado al contenido) se
/// copia en `(offset_x, offset_y)` y el resto del búfer se
/// rellena con `background` para no dejar memoria sin
/// inicializar visible. Siempre desbloquea con posteo si el
/// lock tuvo éxito, también ante formato inesperado.
#[cfg(target_os = "android")]
pub(super) fn present(
    frame: &Frame,
    window: *mut c_void,
    placement: PresentPlacement,
    perf: Option<&mut PerfCounters>,
) -> io::Result<()> {
    let PresentPlacement {
        offset_x,
        offset_y,
        window_width,
        window_height,
        background,
    } = placement;
    use std::time::Instant;

    if window.is_null() || window_width <= 0 || window_height <= 0 || offset_x < 0 || offset_y < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ventana u offset nativos inválidos",
        ));
    }
    let (physical_width, physical_height) = frame.pixel_dimensions();
    let t0 = if perf.is_some() { Some(Instant::now()) } else { None };
    // SAFETY: la ventana está viva (guarda del host en el mismo hilo).
    let rc = unsafe {
        ANativeWindow_setBuffersGeometry(
            window,
            window_width,
            window_height,
            WINDOW_FORMAT_RGBA_8888,
        )
    };
    if rc != 0 {
        return Err(io::Error::other("ANativeWindow_setBuffersGeometry falló"));
    }

    let mut buffer = ANativeWindowBuffer::default();
    // SAFETY: out_buffer apunta a almacenamiento local válido
    // durante la llamada; lock devuelve 0 solo con búfer usable.
    let rc = unsafe { ANativeWindow_lock(window, &mut buffer, std::ptr::null_mut()) };
    let t1 = if perf.is_some() { Some(Instant::now()) } else { None };
    if rc != 0 {
        return Err(io::Error::other("ANativeWindow_lock falló"));
    }

    // Desde aquí hay que desbloquear siempre, haya error o no.
    let mut result: io::Result<()> = Ok(());
    let stride = buffer.stride;
    let height = buffer.height;
    let byte_len = checked_byte_len(stride, height);
    let geometry_ok = buffer.format == WINDOW_FORMAT_RGBA_8888
        && !buffer.bits.is_null()
        && buffer.width > 0
        && height > 0
        && stride >= buffer.width;
    if !geometry_ok || byte_len.is_none() {
        result = Err(io::Error::other(
            "formato o geometría de ANativeWindow inesperados",
        ));
    } else if let Some(byte_len) = byte_len {
        let buffer_w = buffer.width as usize;
        let buffer_h = height as usize;
        let stride_bytes = stride as usize * 4;
        let off_x = offset_x as usize;
        let off_y = offset_y as usize;
        let cols = physical_width.min(buffer_w.saturating_sub(off_x));
        let rows = physical_height.min(buffer_h.saturating_sub(off_y));
        // SAFETY: lock exitoso garantiza `byte_len` bytes
        // escribibles en `bits` (stride × height píxeles RGBA).
        let slice =
            unsafe { std::slice::from_raw_parts_mut(buffer.bits as *mut u8, byte_len) };
        for y in 0..buffer_h {
            let row = &mut slice[y * stride_bytes..(y + 1) * stride_bytes];
            fill_rgba_row(row, background);
            if y >= off_y && y < off_y + rows {
                let src_y = y - off_y;
                let dst = &mut row[off_x * 4..off_x * 4 + cols * 4];
                let src = &frame.pixels()[src_y * physical_width..src_y * physical_width + cols];
                write_rgba_row(dst, src);
            }
        }
    }
    let t2 = if perf.is_some() { Some(Instant::now()) } else { None };

    // SAFETY: pareja del lock exitoso anterior, en este hilo.
    let rc = unsafe { ANativeWindow_unlockAndPost(window) };
    if result.is_ok() && rc != 0 {
        result = Err(io::Error::other("ANativeWindow_unlockAndPost falló"));
    }
    if let (Some(counters), Some(start), Some(locked), Some(converted)) =
        (perf, t0, t1, t2)
    {
        let done = Instant::now();
        counters.record_present(PresentTimings {
            lock: locked.saturating_duration_since(start),
            convert: converted.saturating_duration_since(locked),
            unlock: done.saturating_duration_since(converted),
        });
        if counters.presents % 60 == 0 {
            log_info(&counters.summary());
        }
    }
    result
}

#[cfg(target_os = "android")]
fn checked_byte_len(stride: i32, height: i32) -> Option<usize> {
    (stride as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_row_conversion_preserves_stride_padding() {
        let mut dst = vec![0xEEu8; 5 * 4];
        let src = [Color(1, 2, 3), Color(250, 251, 252), Color(9, 9, 9)];
        write_rgba_row(&mut dst, &src);
        assert_eq!(&dst[0..4], &[1, 2, 3, 255]);
        assert_eq!(&dst[4..8], &[250, 251, 252, 255]);
        assert_eq!(&dst[8..12], &[9, 9, 9, 255]);
        assert!(
            dst[12..].iter().all(|&b| b == 0xEE),
            "stride padding must stay untouched"
        );
    }

    #[test]
    fn rgba_row_with_shorter_source_writes_nothing_extra() {
        let mut dst = vec![7u8; 4];
        write_rgba_row(&mut dst, &[]);
        assert_eq!(dst, vec![7; 4]);
    }

    #[test]
    fn perf_counters_aggregate_and_summarize() {
        let mut counters = PerfCounters::default();
        assert!(counters.summary().contains("presents=0"));
        counters.record_present(PresentTimings {
            lock: std::time::Duration::from_micros(10),
            convert: std::time::Duration::from_micros(30),
            unlock: std::time::Duration::from_micros(20),
        });
        counters.record_present(PresentTimings {
            lock: std::time::Duration::from_micros(30),
            convert: std::time::Duration::from_micros(10),
            unlock: std::time::Duration::from_micros(40),
        });
        counters.record_tick(std::time::Duration::from_micros(5));
        counters.record_render(std::time::Duration::from_micros(40));
        let summary = counters.summary();
        assert!(summary.contains("presents=2"), "{summary}");
        assert!(summary.contains("lock_avg_us=20"), "{summary}");
        assert!(summary.contains("convert_avg_us=20"), "{summary}");
        assert!(summary.contains("unlock_avg_us=30"), "{summary}");
        assert!(summary.contains("present_samples=2"), "{summary}");
        assert!(summary.contains("renders=1"), "{summary}");
        assert!(summary.contains("render_avg_us=40"), "{summary}");
        assert!(summary.contains("ticks=1"), "{summary}");
        assert!(summary.contains("tick_avg_us=5"), "{summary}");
        // Percentiles sobre totales 60us y 80us.
        assert_eq!(percentile(&[], 95), 0);
        assert_eq!(percentile(&[60_000, 80_000], 50), 60_000);
        assert_eq!(percentile(&[60_000, 80_000], 95), 80_000);
        assert_eq!(percentile(&[60_000, 80_000], 99), 80_000);
    }

    #[test]
    fn density_mapping_from_dpi() {
        assert_eq!(density_from_dpi(0), Some(1.0));
        assert_eq!(density_from_dpi(160), Some(1.0));
        assert_eq!(density_from_dpi(440), Some(2.75));
        assert_eq!(density_from_dpi(120), Some(0.75));
        assert_eq!(density_from_dpi(1280), Some(8.0));
        assert_eq!(density_from_dpi(1281), None);
        assert_eq!(density_from_dpi(0xfffe), None);
        assert_eq!(density_from_dpi(-5), None);
    }
}
