//! Punto de entrada de escritorio de una aplicación Kairux.
//!
//! La configuración y el contrato `Application` viven en
//! `runtime`; este módulo solo selecciona el host nativo y
//! adapta los argumentos de proceso (`--ppm`) al camino común
//! de construcción y renderizado del `Runtime`.

use std::{
    fs::File,
    io::{self, BufWriter},
};

use crate::{Frame, runtime::Runtime};

pub use crate::runtime::{AppConfig, Application};

#[cfg(target_os = "linux")]
use crate::linux as native;
#[cfg(target_os = "macos")]
use crate::macos as native;
#[cfg(target_os = "windows")]
use crate::windows as native;

/// Carga la configuración de la app, selecciona el host de
/// escritorio y admite `--ppm archivo.ppm` para exportar la primera vista.
pub fn launch(application: impl Application) -> io::Result<()> {
    let config = application.config()?;
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        None => run_app(config, application),
        Some(flag) if flag == "--ppm" => {
            let path = args
                .next()
                .filter(|_| args.next().is_none())
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "usa --ppm archivo.ppm")
                })?;
            let runtime = Runtime::new(config, application)?;
            runtime
                .frame()
                .write_ppm(BufWriter::new(File::create(path)?))
        }
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "argumento desconocido; usa --ppm archivo.ppm",
        )),
    }
}

/// Renderiza el estado actual con el mismo tema y tamaño lógico usados al iniciar.
/// Para aplicaciones con estado local usa un almacén efímero:
/// sirve para previsualizar/exportar, no sustituye al `Runtime`.
pub fn render_app(config: &AppConfig, application: &impl Application) -> io::Result<Frame> {
    let (width, height) = config.dimensions();
    let mut frame = Frame::new(width, height, config.theme().colors.surface)?;
    let mut store = crate::widgets::StateStore::default();
    let mut ctx = crate::widgets::BuildContext::new(&mut store);
    ctx.set_theme(config.theme().clone());
    let root = application.build_with_context(config.theme(), &mut ctx);
    ctx.finish()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    frame.render(&root).map_err(io::Error::other)?;
    Ok(frame)
}

/// Abre el host de escritorio con un runtime persistente que
/// reconstruye la vista después de cada clic aceptado.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn run_app(config: AppConfig, application: impl Application) -> io::Result<()> {
    let scale = config.scale();
    let runtime = Runtime::new(config, application)?;
    native::run(runtime, scale)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn run_app(_config: AppConfig, _application: impl Application) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "run_app requiere un host de escritorio",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontFamily, material::MaterialTheme};

    #[test]
    fn reads_window_theme_and_font_from_app_rc() {
        let config: AppConfig =
            "# Proyecto\ntitle = Mi aplicación\nwidth = 320\nheight = 240\nscale = 2\ntheme = dark\nfont = roboto"
                .parse()
                .unwrap();
        assert_eq!(config.title().to_str().unwrap(), "Mi aplicación");
        assert_eq!(config.dimensions(), (320, 240));
        assert_eq!(config.scale(), 2);
        assert_eq!(config.theme().typography.family, FontFamily::Roboto);
        assert_eq!(
            config.theme().colors.surface,
            MaterialTheme::dark().colors.surface
        );
    }

    #[test]
    fn rejects_config_entries_that_the_host_cannot_use() {
        for invalid in [
            "width = 0",
            "height = 320\nheight = 240",
            "theme = opaque",
            "scale = 100",
            "color = blue",
            // Solo Roboto está integrada en el motor actual.
            "font = noto",
        ] {
            assert!(invalid.parse::<AppConfig>().is_err(), "{invalid}");
        }
    }
}
