//! Kairux Widget Gallery — laboratorio de pruebas interactivo.
//!
//! Ejecutar en Linux (ventana propia):
//!   cargo run --release --example widget_gallery
//! Exportar la pantalla principal como PPM:
//!   cargo run --release --example widget_gallery -- --ppm target/gallery-overview.ppm
//!
//! La misma `GalleryApp` corre en Android (host de
//! `platforms/android`): una sola implementación compartida.

fn main() -> std::io::Result<()> {
    kairux::run_app(kairux::gallery::GalleryApp::new())
}
