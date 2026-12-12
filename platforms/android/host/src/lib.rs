//! Host gráfico Android de Kairux.
//!
//! `NativeActivity` carga esta biblioteca y llama a
//! `ANativeActivity_onCreate`, que instala un
//! `HostState<GalleryApp>` con la **Kairux Widget Gallery**
//! compartida (la misma aplicación que corre en Linux con el crate
//! `widget-gallery` del repo hermano `kairux-ejemplos`). La ventana,
//! la entrada táctica, el ciclo de vida y el scheduler viven en
//! los módulos `activity`/`window`/`input`; este
//! archivo solo aporta el punto de entrada. Otras aplicaciones
//! pueden reutilizar la instalación creando su `HostState` con
//! su propio `Application` vía `activity::install`.

// En escritorio el host no tiene punto de entrada: activity y
// callbacks quedan sin usar y se permiten aquí en vez de
// duplicar cfg por función. En Android no hay allow.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

mod activity;
mod ffi;
mod input;
mod jni_bridge;
mod window;

include!(concat!(env!("OUT_DIR"), "/host_app.rs"));

#[cfg(target_os = "android")]
use std::ffi::c_void;
#[cfg(target_os = "android")]
use std::panic::AssertUnwindSafe;

#[cfg(test)]
mod tests {
    use kairux::app::Application;
    use kairux::gallery::{GalleryApp, GalleryScreen, NAV_BACK_ID};
    use kairux::runtime::Runtime;
    use kairux::{ButtonId, CounterState, WidgetKey};

    fn click_button<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
        let (width, height) = runtime.dimensions();
        for y in 0..height {
            for x in 0..width {
                runtime.pointer_down(x, y);
                if runtime.pressed_button() == Some(id) {
                    assert!(runtime.pointer_up(x, y));
                    runtime.render().unwrap();
                    return;
                }
            }
        }
        panic!("botón {id:?} no encontrado en la galería");
    }

    #[test]
    fn gallery_navigation_and_local_counters_work_on_host() {
        let mut runtime = Runtime::from_application(GalleryApp::new()).unwrap();
        assert_eq!(runtime.application().screen(), GalleryScreen::Overview);
        assert_eq!(runtime.local_state_len(), 0, "Overview no retiene estados");

        click_button(
            &mut runtime,
            GalleryScreen::StateIdentity.nav_id(),
        );
        assert_eq!(
            runtime.application().screen(),
            GalleryScreen::StateIdentity
        );

        let key_a = WidgetKey::new("gallery-state", "a");
        click_button(&mut runtime, ButtonId(51));
        click_button(&mut runtime, ButtonId(51));
        assert_eq!(
            runtime.widget_state::<CounterState>(&key_a).map(|s| s.count()),
            Some(2)
        );
        assert_eq!(
            runtime
                .widget_state::<CounterState>(&WidgetKey::new("gallery-state", "b"))
                .map(|s| s.count()),
            Some(0)
        );

        // Volver libera los estados de la pantalla (GC documentada).
        click_button(&mut runtime, NAV_BACK_ID);
        assert_eq!(runtime.application().screen(), GalleryScreen::Overview);
        assert_eq!(runtime.local_state_len(), 0);
    }
}

/// Entrada que busca `NativeActivity` en esta biblioteca.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn ANativeActivity_onCreate(
    activity: *mut c_void,
    _saved_state: *mut c_void,
    _saved_state_size: usize,
) {
    let app = HostApp::new();
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        activity::install(activity.cast::<ffi::ANativeActivity>(), app);
    }));
}
