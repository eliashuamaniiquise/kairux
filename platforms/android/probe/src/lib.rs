//! Biblioteca nativa de diagnóstico de empaquetado Android.
//!
//! **No es el host gráfico de Kairux.** Solo demuestra que una
//! `cdylib` Rust enlazada contra el crate `kairux` carga en el
//! teléfono, exporta el símbolo que busca `NativeActivity` y
//! puede ejecutar el motor en memoria (frame + render) dentro
//! del proceso de la actividad. No crea ventanas, no presenta
//! píxeles ni procesa entrada real: eso es la Fase 7.6.3+.
//!
//! Contrato FFI contrastado con el header oficial del NDK
//! (`android/native_activity.h`):
//! `void ANativeActivity_onCreate(ANativeActivity*, void*,
//! size_t)`. No se copia ninguna definición de estructura:
//! los parámetros opacos son `*mut c_void`. El cuerpo va
//! envuelto en `catch_unwind` para que ningún panic de Rust
//! cruce la frontera `extern "C"` (unwinding hacia código C
//! sería UB); cualquier fallo queda absorbido y la actividad
//! termina sin contenido, que es el comportamiento honesto
//! de un diagnóstico, no de una aplicación funcional.

use std::ffi::c_void;
use std::panic::AssertUnwindSafe;

use kairux::{
    Frame,
    material::MaterialTheme,
    widgets::column,
};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_print(prio: i32, tag: *const std::ffi::c_char, fmt: *const std::ffi::c_char, ...) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn ANativeActivity_onCreate(
    _activity: *mut c_void,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    // SAFETY: literales C estáticos; el log es diagnóstico de entrada.
    unsafe {
        __android_log_print(
            4,
            c"kairux-probe".as_ptr(),
            c"probe ANativeActivity_onCreate".as_ptr(),
        );
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let theme = MaterialTheme::light();
        let mut frame = Frame::new(393, 873, theme.colors.surface)?;
        frame.resize_physical_with_density(1080, 2400, 2.75)?;
        let view = column([theme.text("Kairux probe")]);
        frame.render(&view)?;
        Ok::<(), Box<dyn std::error::Error>>(())
    }));
}
