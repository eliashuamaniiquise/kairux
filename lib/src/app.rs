//! Configuración y punto de entrada de una aplicación Kairux.
use std::{
    ffi::{CStr, CString},
    fs::File,
    io::{self, BufWriter},
    str::FromStr,
};

use crate::{ButtonId, FontFamily, Frame, View, material::MaterialTheme};

#[cfg(target_os = "linux")]
use crate::linux as native;
#[cfg(target_os = "macos")]
use crate::macos as native;
#[cfg(target_os = "windows")]
use crate::windows as native;

/// Configuración de arranque de una aplicación.
pub struct AppConfig {
    title: CString,
    width: usize,
    height: usize,
    scale: usize,
    theme: MaterialTheme,
}

impl AppConfig {
    pub fn title(&self) -> &CStr {
        &self.title
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn scale(&self) -> usize {
        self.scale
    }

    pub fn theme(&self) -> &MaterialTheme {
        &self.theme
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            title: c"K A I R U X".to_owned(),
            width: 640,
            height: 420,
            scale: 1,
            theme: MaterialTheme::light(),
        }
    }
}

impl FromStr for AppConfig {
    type Err = io::Error;

    fn from_str(contents: &str) -> io::Result<Self> {
        let mut config = Self::default();
        let mut dark = false;
        let mut font = FontFamily::default();
        let mut seen = std::collections::HashSet::new();

        for (index, line) in contents.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid = |message: &str| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("app.rc, línea {}: {message}", index + 1),
                )
            };
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| invalid("usa clave = valor"))?;
            let key = key.trim();
            let value = value.trim();
            if !seen.insert(key) {
                return Err(invalid("clave repetida"));
            }
            let dimension = || {
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| invalid("se requiere un entero positivo"))
            };
            match key {
                "title" => {
                    if value.is_empty() {
                        return Err(invalid("el título está vacío"));
                    }
                    config.title = CString::new(value)
                        .map_err(|_| invalid("el título contiene un carácter nulo"))?;
                }
                "width" => config.width = dimension()?,
                "height" => config.height = dimension()?,
                "scale" => config.scale = dimension()?,
                "theme" => match value {
                    "light" => dark = false,
                    "dark" => dark = true,
                    _ => return Err(invalid("theme admite light o dark")),
                },
                "font" => match value {
                    "roboto" => font = FontFamily::Roboto,
                    "noto" => font = FontFamily::Noto,
                    _ => return Err(invalid("font admite roboto o noto")),
                },
                _ => return Err(invalid("clave desconocida")),
            }
        }
        if [config.width, config.height].into_iter().any(|side| {
            side.checked_mul(config.scale)
                .is_none_or(|scaled| scaled > i16::MAX as usize)
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "app.rc: las dimensiones de la ventana con la escala aplicada exceden 32767 píxeles",
            ));
        }
        config.theme = if dark {
            MaterialTheme::dark()
        } else {
            MaterialTheme::light()
        }
        .with_font_family(font);
        Ok(config)
    }
}

/// Raíz de una aplicación. La implementación conserva el estado entre clics.
pub trait Application {
    /// Ajustes iniciales. Implementa este método si la app tiene valores propios.
    fn config(&self) -> io::Result<AppConfig> {
        Ok(AppConfig::default())
    }

    fn build(&self, theme: &MaterialTheme) -> View;

    fn on_click(&mut self, _id: ButtonId) {}
}

/// Punto de entrada breve. Carga la configuración de la app, selecciona el host
/// de escritorio y admite `--ppm archivo.ppm` para exportar la primera vista.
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
            let frame = render_app(&config, &application)?;
            frame.write_ppm(BufWriter::new(File::create(path)?))
        }
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "argumento desconocido; usa --ppm archivo.ppm",
        )),
    }
}

/// Renderiza el estado actual con el mismo tema y tamaño lógico usados al iniciar.
pub fn render_app(config: &AppConfig, application: &impl Application) -> io::Result<Frame> {
    let mut frame = Frame::new(config.width, config.height, config.theme.colors.surface)?;
    frame.render(&application.build(config.theme()));
    Ok(frame)
}

/// Abre el host de escritorio y vuelve a construir la vista después de cada clic.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn run_app(config: AppConfig, mut application: impl Application) -> io::Result<()> {
    let frame = Frame::new(config.width, config.height, config.theme.colors.surface)?;
    native::run(
        config.title(),
        frame,
        application.build(config.theme()),
        config.scale(),
        |id| {
            application.on_click(id);
            application.build(config.theme())
        },
    )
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

    #[test]
    fn reads_window_theme_and_font_from_app_rc() {
        let config: AppConfig =
            "# Proyecto\ntitle = Mi aplicación\nwidth = 320\nheight = 240\nscale = 2\ntheme = dark\nfont = noto"
                .parse()
                .unwrap();
        assert_eq!(config.title().to_str().unwrap(), "Mi aplicación");
        assert_eq!(config.dimensions(), (320, 240));
        assert_eq!(config.scale(), 2);
        assert_eq!(config.theme().typography.family, FontFamily::Noto);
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
        ] {
            assert!(invalid.parse::<AppConfig>().is_err(), "{invalid}");
        }
    }
}
