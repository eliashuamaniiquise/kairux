#[path = "../../lib/src/typography/mod.rs"]
pub mod typography;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::{Duration, Instant};

use typography::{
    FontFamily, FontManager, FontStyle, FontWeight, Gamma, GammaMode, HintingConfig,
    HintingMode, LayoutConfig, ManagedLayout, RasterQuality, SubpixelOffset, TextStyle,
    TextWrap,
};

const WIDTH: i32 = 1280;
const HEIGHT: i32 = 2300;

type Color = [u8; 3];

const BACKGROUND: Color = [18, 22, 28];
const LABEL: Color = [150, 165, 185];
const TEXT: Color = [235, 240, 245];
const ACCENT: Color = [90, 220, 185];
const WARM: Color = [255, 190, 90];
const DARK_TEXT: Color = [25, 30, 38];
const LIGHT_PANEL: Color = [232, 235, 238];

/// Modo de colocación de cada glifo dentro de la página.
///
/// `Subpixel` es el camino integrado: el glifo se rasteriza con
/// `position.offset` y se dibuja en la posicion entera
/// `position.x`/`position.y` mas el bearing. La fraccion ya esta
/// dentro de la cobertura, asi que sumarla otra vez desplaza el
/// glifo dos veces.
///
/// `Integer` rasteriza con fase cero y redondea la posicion del
/// layout al pixel entero mas cercano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Positioning {
    Integer,
    Subpixel,
}

/// Tiempo y volumen de rasterizacion medidos durante el dibujo.
#[derive(Debug, Default)]
struct Perf {
    glyph_time: Duration,
    requests: usize,
    covered_pixels: usize,
}

impl Perf {
    fn delta_since(&self, since: &Perf) -> (Duration, usize) {
        (
            self.glyph_time.saturating_sub(since.glyph_time),
            self.requests - since.requests,
        )
    }
}

struct Canvas {
    pixels: Vec<Color>,
}

impl Canvas {
    fn new(background: Color) -> Self {
        Self {
            pixels: vec![background; WIDTH as usize * HEIGHT as usize],
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: Color, coverage: u8, mode: GammaMode) {
        if x < 0 || y < 0 || x >= WIDTH || y >= HEIGHT {
            return;
        }

        let index = y as usize * WIDTH as usize + x as usize;
        self.pixels[index] = Gamma::blend_rgb(self.pixels[index], color, coverage, mode);
    }

    fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        for row in y..y + height {
            for column in x..x + width {
                if column < 0 || row < 0 || column >= WIDTH || row >= HEIGHT {
                    continue;
                }
                self.pixels[row as usize * WIDTH as usize + column as usize] = color;
            }
        }
    }

    /// Dibuja un layout ya compuesto respetando la fase subpixel
    /// cuantizada de cada glifo y el tamano fisico del layout
    /// (logico x densidad). La gamma la aporta el FontManager.
    fn draw_managed(
        &mut self,
        manager: &mut FontManager,
        managed: &ManagedLayout,
        origin_x: i32,
        origin_y: i32,
        color: Color,
        positioning: Positioning,
        perf: &mut Perf,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let gamma = manager.gamma_mode();

        for line in &managed.layout.lines {
            for positioned in &line.glyphs {
                let offset = match positioning {
                    Positioning::Subpixel => positioned.position.offset,
                    Positioning::Integer => SubpixelOffset::ZERO,
                };

                let started = Instant::now();
                let glyph = manager.glyph_at(
                    managed.font_id,
                    positioned.id,
                    managed.layout.font_size,
                    offset,
                )?;
                perf.glyph_time += started.elapsed();
                perf.requests += 1;
                perf.covered_pixels += glyph.width() * glyph.height();

                let (pen_x, baseline) = match positioning {
                    Positioning::Subpixel => (positioned.position.x, positioned.position.y),
                    Positioning::Integer => {
                        (positioned.x.round() as i32, positioned.y.round() as i32)
                    }
                };

                let draw_x = origin_x + pen_x + glyph.metrics().bearing_x;
                let draw_y = origin_y + baseline - glyph.metrics().bearing_y;

                for row in 0..glyph.height() {
                    for column in 0..glyph.width() {
                        self.blend(
                            draw_x + column as i32,
                            draw_y + row as i32,
                            color,
                            glyph.coverage()[row * glyph.width() + column],
                            gamma,
                        );
                    }
                }
            }
        }

        Ok(())
    }

    fn draw_text(
        &mut self,
        manager: &mut FontManager,
        text: &str,
        style: &TextStyle,
        config: &LayoutConfig,
        origin_x: i32,
        origin_y: i32,
        color: Color,
        positioning: Positioning,
        perf: &mut Perf,
    ) -> Result<ManagedLayout, Box<dyn std::error::Error>> {
        let managed = manager.layout(&FontFamily::Roboto, text, style, config)?;
        self.draw_managed(
            manager, &managed, origin_x, origin_y, color, positioning, perf,
        )?;
        Ok(managed)
    }

    /// Etiqueta de seccion dibujada con el propio motor.
    /// Devuelve la altura logica consumida.
    fn label(
        &mut self,
        manager: &mut FontManager,
        text: &str,
        origin_x: i32,
        origin_y: i32,
        perf: &mut Perf,
    ) -> Result<i32, Box<dyn std::error::Error>> {
        let managed = self.draw_text(
            manager,
            text,
            &TextStyle::new(13.0),
            &LayoutConfig::new().wrap(TextWrap::None).kerning(false),
            origin_x,
            origin_y,
            LABEL,
            Positioning::Subpixel,
            perf,
        )?;

        Ok(managed.layout.height.ceil() as i32)
    }

    fn save(&self, path: &str) -> std::io::Result<()> {
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);

        write!(writer, "P6\n{WIDTH} {HEIGHT}\n255\n")?;

        for pixel in &self.pixels {
            writer.write_all(pixel)?;
        }

        writer.flush()
    }
}

fn no_wrap() -> LayoutConfig {
    LayoutConfig::new().wrap(TextWrap::None)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut manager = FontManager::with_builtin_fonts()?;
    let mut canvas = Canvas::new(BACKGROUND);
    let mut perf = Perf::default();

    let x = 48;
    let mut cursor: i32 = 24;

    // ---------------------------------------------------------
    // Calidad de rasterizacion: mismo texto, mismo tamano.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Raster quality - same text and size (32 px)", x, cursor, &mut perf)?;
    cursor += 4;

    for quality in [
        RasterQuality::Low,
        RasterQuality::Balanced,
        RasterQuality::High,
        RasterQuality::Ultra,
    ] {
        let samples = quality.samples();
        let label = format!(
            "Quality {} ({}x{} supersampling, tolerance {} px)",
            quality.name(),
            samples,
            samples,
            quality.curve_tolerance()
        );
        cursor += canvas.label(&mut manager, &label, x, cursor, &mut perf)?;
        cursor += 2;

        manager.set_quality(quality);
        let before = Perf {
            glyph_time: perf.glyph_time,
            requests: perf.requests,
            covered_pixels: perf.covered_pixels,
        };
        let managed = canvas.draw_text(
            &mut manager,
            "Kairux Ag 0123",
            &TextStyle::new(32.0),
            &no_wrap(),
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        let (elapsed, requests) = perf.delta_since(&before);
        let stats = manager.cache_stats();
        println!(
            "quality {:8} font_size={:.1} glyph_time={:?} requests={} entries={} misses={}",
            quality.name(),
            managed.layout.font_size,
            elapsed,
            requests,
            stats.entries,
            stats.misses
        );
        cursor += managed.layout.height.ceil() as i32 + 10;
    }

    // ---------------------------------------------------------
    // Tamanos logicos 10..64 con calidad fija.
    // ---------------------------------------------------------
    manager.set_quality(RasterQuality::Balanced);
    manager.set_hinting_config(HintingConfig::new(HintingMode::None))?;

    cursor += canvas.label(&mut manager, "Logical sizes - Balanced quality, no hinting", x, cursor, &mut perf)?;
    cursor += 4;

    for size in [10.0, 12.0, 14.0, 16.0, 24.0, 32.0, 64.0] {
        let label = format!("Size {size:.0} px");
        cursor += canvas.label(&mut manager, &label, x, cursor, &mut perf)?;
        cursor += 2;

        let managed = canvas.draw_text(
            &mut manager,
            "Agk 0123",
            &TextStyle::new(size),
            &no_wrap(),
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        cursor += managed.layout.height.ceil() as i32 + 8;
    }

    // ---------------------------------------------------------
    // Posicionamiento entero frente a subpixel.
    // Mismo layout: solo cambia la cuantizacion del origen.
    // ---------------------------------------------------------
    manager.set_quality(RasterQuality::High);

    cursor += canvas.label(&mut manager, "Integer positioning (phase zero, rounded pen)", x, cursor, &mut perf)?;
    cursor += 2;
    let managed = canvas.draw_text(
        &mut manager,
        "Kairux AV0123 subpixel",
        &TextStyle::new(24.0),
        &no_wrap(),
        x,
        cursor,
        TEXT,
        Positioning::Integer,
        &mut perf,
    )?;
    cursor += managed.layout.height.ceil() as i32 + 8;

    cursor += canvas.label(&mut manager, "Subpixel positioning (quantized offset baked into glyph)", x, cursor, &mut perf)?;
    cursor += 2;
    let managed = canvas.draw_text(
        &mut manager,
        "Kairux AV0123 subpixel",
        &TextStyle::new(24.0),
        &no_wrap(),
        x,
        cursor,
        TEXT,
        Positioning::Subpixel,
        &mut perf,
    )?;
    cursor += managed.layout.height.ceil() as i32 + 8;

    // ---------------------------------------------------------
    // Composicion sRGB frente a lineal, sobre los mismos
    // glifos: la gamma no forma parte de la clave de cache.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Compositing gamma - same glyphs, same coverage", x, cursor, &mut perf)?;
    cursor += 4;

    let stats_before = manager.cache_stats();
    for mode in [GammaMode::Srgb, GammaMode::Linear] {
        let name = match mode {
            GammaMode::Srgb => "Gamma sRGB (direct channel mix)",
            GammaMode::Linear => "Gamma linear (light-linear blend)",
        };
        cursor += canvas.label(&mut manager, name, x, cursor, &mut perf)?;
        cursor += 2;

        manager.set_gamma_mode(mode);
        let managed = canvas.draw_text(
            &mut manager,
            "Kairux gamma 50%",
            &TextStyle::new(32.0),
            &no_wrap(),
            x,
            cursor,
            WARM,
            Positioning::Subpixel,
            &mut perf,
        )?;
        cursor += managed.layout.height.ceil() as i32 + 8;
    }
    println!(
        "gamma rows: cache entries before={} after={} hits={}",
        stats_before.entries,
        manager.cache_stats().entries,
        manager.cache_stats().hits - stats_before.hits
    );

    // ---------------------------------------------------------
    // Hinting geometrico activado y desactivado a 12 px.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Hinting at 12 px - same advance, geometry snapped", x, cursor, &mut perf)?;
    cursor += 4;

    for (name, hinting) in [
        ("Hinting off", HintingConfig::new(HintingMode::None)),
        (
            "Hinting Light (strength 1.0)",
            HintingConfig::new(HintingMode::Light).with_strength(1.0),
        ),
    ] {
        cursor += canvas.label(&mut manager, name, x, cursor, &mut perf)?;
        cursor += 2;

        manager.set_hinting_config(hinting)?;
        let managed = canvas.draw_text(
            &mut manager,
            "Kairux HHH III hinting",
            &TextStyle::new(12.0),
            &no_wrap(),
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        cursor += managed.layout.height.ceil() as i32 + 8;
    }
    manager.set_hinting_config(HintingConfig::new(HintingMode::None))?;

    // ---------------------------------------------------------
    // Kerning activado y desactivado.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Kerning on/off at 40 px - watch the total width", x, cursor, &mut perf)?;
    cursor += 4;

    for kerning in [true, false] {
        let name = if kerning { "Kerning on" } else { "Kerning off" };
        cursor += canvas.label(&mut manager, name, x, cursor, &mut perf)?;
        cursor += 2;

        let config = no_wrap().kerning(kerning);
        let managed = canvas.draw_text(
            &mut manager,
            "AVAVAV To WA Yo",
            &TextStyle::new(40.0),
            &config,
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        println!("kerning {kerning}: physical width = {:.2} px", managed.layout.width);
        cursor += managed.layout.height.ceil() as i32 + 8;
    }

    // ---------------------------------------------------------
    // Caracteres acentuados y pesos tipograficos.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Accented characters", x, cursor, &mut perf)?;
    cursor += 2;
    let managed = canvas.draw_text(
        &mut manager,
        "áéíóú ÁÉÍÓÚ ñÑ üÜ ¿¡",
        &TextStyle::new(32.0),
        &no_wrap(),
        x,
        cursor,
        ACCENT,
        Positioning::Subpixel,
        &mut perf,
    )?;
    cursor += managed.layout.height.ceil() as i32 + 8;

    cursor += canvas.label(&mut manager, "Weights and styles - same text and size (28 px)", x, cursor, &mut perf)?;
    cursor += 4;

    for (name, style) in [
        ("Regular", TextStyle::new(28.0)),
        ("Medium", TextStyle::new(28.0).weight(FontWeight::Medium)),
        ("Bold", TextStyle::new(28.0).weight(FontWeight::Bold)),
        ("Italic", TextStyle::new(28.0).style(FontStyle::Italic)),
        (
            "Bold italic",
            TextStyle::new(28.0)
                .weight(FontWeight::Bold)
                .style(FontStyle::Italic),
        ),
    ] {
        cursor += canvas.label(&mut manager, name, x, cursor, &mut perf)?;
        cursor += 2;

        let managed = canvas.draw_text(
            &mut manager,
            "Diseño ágil ñandú 123",
            &style,
            &no_wrap(),
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        cursor += managed.layout.height.ceil() as i32 + 8;
    }

    // ---------------------------------------------------------
    // Fondos claro y oscuro con el mismo texto.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Backgrounds - same text and size (32 px)", x, cursor, &mut perf)?;
    cursor += 4;

    let managed = canvas.draw_text(
        &mut manager,
        "Kairux on dark background",
        &TextStyle::new(32.0),
        &no_wrap(),
        x,
        cursor,
        TEXT,
        Positioning::Subpixel,
        &mut perf,
    )?;
    cursor += managed.layout.height.ceil() as i32 + 8;

    {
        cursor += canvas.label(&mut manager, "Light panel", x, cursor, &mut perf)?;
        cursor += 4;
        let panel_height = 58;
        canvas.fill_rect(x - 12, cursor - 4, 760, panel_height, LIGHT_PANEL);
        let managed = canvas.draw_text(
            &mut manager,
            "Kairux on light background",
            &TextStyle::new(32.0),
            &no_wrap(),
            x,
            cursor + 2,
            DARK_TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        println!(
            "light panel: physical font_size={:.1} width={:.2}",
            managed.layout.font_size, managed.layout.width
        );
        cursor += panel_height + 8;
    }

    // ---------------------------------------------------------
    // Densidad fisica 1x y 2x: mismo tamano logico (16 px).
    // La densidad multiplica el tamano fisico rasterizado;
    // el ancho logico se conserva.
    // ---------------------------------------------------------
    cursor += canvas.label(&mut manager, "Density - same logical size (16 px), different physical pixels", x, cursor, &mut perf)?;
    cursor += 4;

    for density in [1.0, 2.0] {
        let label = format!("Density {density:.0}x");
        cursor += canvas.label(&mut manager, &label, x, cursor, &mut perf)?;
        cursor += 2;

        let config = no_wrap().density(density);
        let managed = canvas.draw_text(
            &mut manager,
            "Kairux density 16",
            &TextStyle::new(16.0),
            &config,
            x,
            cursor,
            TEXT,
            Positioning::Subpixel,
            &mut perf,
        )?;
        println!(
            "density {density:.0}x: physical font_size={:.1} physical width={:.2} logical width={:.2}",
            managed.layout.font_size,
            managed.layout.width,
            managed.layout.logical_width()
        );
        cursor += managed.layout.height.ceil() as i32 + 8;
    }

    if cursor >= HEIGHT {
        return Err(format!("visual canvas overflow: cursor {cursor} >= height {HEIGHT}").into());
    }

    canvas.save("target/typography-visual.ppm")?;

    let stats = manager.cache_stats();
    println!("Typography visual comparison generated: target/typography-visual.ppm ({WIDTH}x{HEIGHT}, cursor={cursor})");
    println!(
        "Rasterization: requests={} glyph_time={:?} covered_pixels={}",
        perf.requests, perf.glyph_time, perf.covered_pixels
    );
    println!("Cache hits: {}", stats.hits);
    println!("Cache misses: {}", stats.misses);
    println!("Cache entries: {}", stats.entries);
    println!("Cache memory (estimated by GlyphCache): {} bytes", stats.used_bytes);
    println!("Cache budget: {} bytes", stats.max_bytes);
    println!("Cache hit rate: {:.2}%", stats.hit_rate() * 100.0);
    println!("Canvas memory: {} bytes", canvas.pixels.len() * std::mem::size_of::<Color>());

    Ok(())
}
