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

use crate::{BackendPreference, Frame, material::MaterialTheme, runtime::Runtime};

pub use crate::runtime::{AppConfig, Application};

/// Error type of the launch entry points (Phase M01):
/// the existing `io::Error` channel, named so application
/// signatures can write `fn main() -> Result<(), AppError>`.
pub type AppError = io::Error;

#[cfg(target_os = "linux")]
use crate::linux as native;
#[cfg(target_os = "macos")]
use crate::macos as native;
#[cfg(target_os = "windows")]
use crate::windows as native;

/// Loads the app configuration, selects the desktop host
/// and accepts `--ppm archivo.ppm` to export the first view.
/// This is the canonical root entry (`kairux::run_app`).
pub fn launch(application: impl Application) -> Result<(), AppError> {
    let config = application.config()?;
    launch_inner(config, application)
}

fn launch_inner(config: AppConfig, application: impl Application) -> Result<(), AppError> {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        None => run_with_config(config, application),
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
    ctx.finish(&root)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    frame.render(&root).map_err(io::Error::other)?;
    Ok(frame)
}

/// Opens the desktop host with a persistent runtime that
/// rebuilds the view after each accepted click (Phase
/// M01: canonical two-argument entry; `run_app` below is
/// its deprecated alias).
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn run_with_config(config: AppConfig, application: impl Application) -> Result<(), AppError> {
    let scale = config.scale();
    let runtime = Runtime::new(config, application)?;
    native::run(runtime, scale)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn run_with_config(_config: AppConfig, _application: impl Application) -> Result<(), AppError> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "run_with_config requiere un host de escritorio",
    ))
}

/// Deprecated alias of [`run_with_config`] (Phase M01,
/// API-02): the root `kairux::run_app` is [`launch`]; this
/// two-argument shape collided with it under one name.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[deprecated(
    since = "0.1.0",
    note = "use kairux::run_app (launch) or app::run_with_config"
)]
pub fn run_app(config: AppConfig, application: impl Application) -> Result<(), AppError> {
    run_with_config(config, application)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[deprecated(
    since = "0.1.0",
    note = "use kairux::run_app (launch) or app::run_with_config"
)]
pub fn run_app(config: AppConfig, application: impl Application) -> Result<(), AppError> {
    run_with_config(config, application)
}

/// Fluent launch adapter (Phase M01, §4): wraps an
/// existing `Application` plus configuration overrides
/// (title/theme/size/backend) without duplicating the
/// trait or the `Runtime`:
///
/// ```ignore
/// fn main() -> Result<(), AppError> {
///     App::new(Home).title("Kairux Application").theme(Theme::dark()).run()
/// }
/// ```
///
/// `run()` resolves the effective `AppConfig` (application
/// `config()` plus overrides) and enters the same launch
/// path as [`launch`] (including `--ppm`).
pub struct App<A: Application> {
    app: A,
    title: Option<String>,
    theme: Option<MaterialTheme>,
    dimensions: Option<(usize, usize)>,
    backend: Option<BackendPreference>,
}

impl<A: Application> App<A> {
    pub fn new(app: A) -> Self {
        Self {
            app,
            title: None,
            theme: None,
            dimensions: None,
            backend: None,
        }
    }

    /// Window title override (invalid titles with an
    /// interior NUL are ignored by `AppConfig`).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Root theme override.
    pub fn theme(mut self, theme: MaterialTheme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Logical window size override (invalid sizes are
    /// ignored by `AppConfig::with_dimensions`).
    pub fn size(mut self, width: usize, height: usize) -> Self {
        self.dimensions = Some((width, height));
        self
    }

    /// Backend preference override.
    pub fn backend(mut self, preference: BackendPreference) -> Self {
        self.backend = Some(preference);
        self
    }

    /// Effective configuration: the application's own
    /// `config()` with every set override applied. Exposed
    /// for headless composition and tests; launching goes
    /// through [`App::run`].
    pub fn config(&self) -> Result<AppConfig, AppError> {
        let mut config = self.app.config()?;
        if let Some(title) = &self.title {
            config = config.with_title(title.clone());
        }
        if let Some(theme) = &self.theme {
            config = config.with_theme(theme.clone());
        }
        if let Some((width, height)) = self.dimensions {
            config = config.with_dimensions(width, height);
        }
        if let Some(preference) = self.backend {
            config = config.with_backend_preference(preference);
        }
        Ok(config)
    }

    /// Launches the application (same path as [`launch`]).
    pub fn run(self) -> Result<(), AppError> {
        let config = self.config()?;
        launch_inner(config, self.app)
    }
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
    fn app_builder_resolves_config_overrides() {
        // Phase M01 entry contract: App wraps the existing
        // Application + AppConfig without duplicating them.
        use crate::prelude::*;

        struct NoopApp;
        impl Application for NoopApp {
            fn build(&self, _theme: &MaterialTheme) -> crate::View {
                crate::column([])
            }
        }

        let app = App::new(NoopApp)
            .title("Test Title")
            .size(320, 240)
            .backend(BackendPreference::Cpu);
        let config = app.config().unwrap();
        assert_eq!(config.title().to_str().unwrap(), "Test Title");
        assert_eq!(config.dimensions(), (320, 240));
        assert_eq!(config.backend_preference(), BackendPreference::Cpu);

        // Invalid sizes keep the configured dimensions:
        // last size() call wins as the override, and an
        // invalid override is dropped at resolution.
        let app = App::new(NoopApp).size(320, 240).size(0, 10);
        assert_eq!(app.config().unwrap().dimensions(), (640, 420));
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
