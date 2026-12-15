use std::fmt;

use super::{
    AlignmentZone,
    FontParser,
    FontParseError,
    Glyph,
    GlyphId,
    GlyphMetrics,
    HintAxis,
    Hinting,
    HintingConfig,
    HintingMode,
    RasterConfig,
    RasterQuality,
    SubpixelOffset,
};

const MAX_DIMENSION: usize = 4096;
const MAX_POINTS: usize = 8192;
const MAX_EDGES: usize = 32768;

const MAX_COMPOSITE_DEPTH: usize = 16;
const MAX_COMPONENTS: usize = 256;

// TrueType composite glyph flags.
const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;
const WE_HAVE_INSTRUCTIONS: u16 = 0x0100;
const SCALED_COMPONENT_OFFSET: u16 = 0x0800;
const UNSCALED_COMPONENT_OFFSET: u16 = 0x1000;

#[derive(Debug)]
pub enum RasterError {
    Parse(FontParseError),
    InvalidOutline,
    InvalidSize,
    UnsupportedComposite,
    LimitExceeded,
    InvalidCoverage,
    InvalidConfig,
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "{error}"),
            Self::InvalidOutline => write!(f, "Invalid glyph outline"),
            Self::InvalidSize => write!(f, "Invalid font size"),
            Self::UnsupportedComposite => {
                write!(f, "Unsupported composite glyph feature")
            }
            Self::LimitExceeded => {
                write!(f, "Rasterization limit exceeded")
            }
            Self::InvalidCoverage => write!(f, "Invalid glyph coverage"),
            Self::InvalidConfig => write!(f, "Invalid raster configuration"),
        }
    }
}

impl std::error::Error for RasterError {}

impl From<FontParseError> for RasterError {
    fn from(error: FontParseError) -> Self {
        Self::Parse(error)
    }
}

/// Punto vectorial de un contorno TrueType.
#[derive(Debug, Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
    on_curve: bool,
}

impl Point {
    fn midpoint(self, other: Self) -> Self {
        Self {
            x: (self.x + other.x) * 0.5,
            y: (self.y + other.y) * 0.5,
            on_curve: true,
        }
    }

    fn scaled(self, scale: f32) -> Self {
        Self {
            x: self.x * scale,
            y: self.y * scale,
            on_curve: self.on_curve,
        }
    }
}

/// Transformación afín en unidades de fuente.
#[derive(Debug, Clone, Copy)]
struct Transform {
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
    dx: f32,
    dy: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self { xx: 1.0, xy: 0.0, yx: 0.0, yy: 1.0, dx: 0.0, dy: 0.0 }
    }
}

impl Transform {
    fn apply(&self, point: Point) -> Point {
        Point {
            x: self.xx * point.x + self.xy * point.y + self.dx,
            y: self.yx * point.x + self.yy * point.y + self.dy,
            on_curve: point.on_curve,
        }
    }
}

/// Segmento lineal generado durante la rasterización.
#[derive(Debug, Clone, Copy)]
struct Edge {
    start: Point,
    end: Point,
}

/// Lector secuencial de contornos.
struct OutlineReader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> OutlineReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            position: 0,
        }
    }

    fn u8(&mut self) -> Result<u8, RasterError> {
        let value = self.data
            .get(self.position)
            .copied()
            .ok_or(RasterError::InvalidOutline)?;

        self.position += 1;

        Ok(value)
    }

    fn u16(&mut self) -> Result<u16, RasterError> {
        Ok(u16::from_be_bytes([
            self.u8()?,
            self.u8()?,
        ]))
    }

    fn i16(&mut self) -> Result<i16, RasterError> {
        Ok(self.u16()? as i16)
    }

    fn i8(&mut self) -> Result<i8, RasterError> {
        Ok(self.u8()? as i8)
    }

    fn f2dot14(&mut self) -> Result<f32, RasterError> {
        Ok(f32::from(self.i16()?) / 16384.0)
    }

    fn skip(&mut self, length: usize) -> Result<(), RasterError> {
        let end = self.position
            .checked_add(length)
            .ok_or(RasterError::InvalidOutline)?;

        if end > self.data.len() {
            return Err(RasterError::InvalidOutline);
        }

        self.position = end;

        Ok(())
    }
}

/// Rasterizador tipográfico de Kairux.
pub struct Rasterizer;

impl Rasterizer {
    /// Rasteriza un glifo a un tamaño específico.
    ///
    /// El tamaño y las métricas resultantes se expresan
    /// en píxeles físicos.
    ///
    /// Este método conserva el comportamiento histórico:
    /// equivale a `RasterQuality::Balanced` (4 × 4 muestras,
    /// tolerancia de curva de 0.125 px y profundidad 12),
    /// sin desplazamiento subpíxel y sin hinting.
    pub fn rasterize(
        parser: &FontParser<'_>,
        id: GlyphId,
        size: f32,
    ) -> Result<Glyph, RasterError> {
        Self::rasterize_with_config(
            parser,
            id,
            size,
            &RasterConfig::new(RasterQuality::Balanced),
            SubpixelOffset::ZERO,
            &HintingConfig::new(HintingMode::None),
        )
    }

    /// Rasteriza un glifo con una configuración explícita.
    ///
    /// `size` se expresa en píxeles físicos. La geometría se
    /// escala desde las unidades de la fuente (Y positiva hacia
    /// arriba, origen en el origen del glifo sobre la línea
    /// base), se aplica el hinting geométrico si está activo
    /// para ese tamaño, se traslada una sola vez por
    /// `offset` y después se aplana y supermuestrea.
    ///
    /// `offset` sigue la convención de `SubpixelPosition`:
    /// píxeles físicos de pantalla, +x a la derecha y +y hacia
    /// abajo. Al trasladar al sistema TrueType (Y hacia arriba)
    /// el signo de Y se niega; invertirlo colocaría la línea
    /// base 2·frac por encima de su posición cuantizada.
    ///
    /// El llamador debe dibujar el glifo en la posición entera
    /// `pen + bearing`: la fase subpíxel ya está incorporada en
    /// la cobertura y en los bearings, por lo que no debe
    /// sumarse de nuevo. `advance_x` nunca cambia por la
    /// calidad, el hinting ni la fase subpíxel: coincide con el
    /// avance del layout y del kerning.
    pub fn rasterize_with_config(
        parser: &FontParser<'_>,
        id: GlyphId,
        size: f32,
        config: &RasterConfig,
        offset: SubpixelOffset,
        hinting: &HintingConfig,
    ) -> Result<Glyph, RasterError> {
        if !size.is_finite()
            || size <= 0.0
            || size > MAX_DIMENSION as f32
        {
            return Err(RasterError::InvalidSize);
        }

        // `RasterConfig` solo puede construirse mediante los
        // niveles de `RasterQuality`, pero se valida el contrato
        // antes de usar los valores derivados.
        if config.samples() == 0
            || config.samples() > 16
            || !config.curve_tolerance().is_finite()
            || config.curve_tolerance() <= 0.0
            || !hinting.is_valid()
        {
            return Err(RasterError::InvalidConfig);
        }

        let scale = parser.scale(size);
        let horizontal = parser.horizontal_metrics(id)?;

        let advance_x =
            f32::from(horizontal.advance_width) * scale;

        let mut visited = Vec::new();
        let mut component_count = 0;
        let contours = Self::read_glyph_contours(
            parser, id, &mut visited, &mut component_count,
        )?;

        let mut scaled_contours: Vec<Vec<Point>> = contours
            .into_iter()
            .map(|contour| {
                contour
                    .into_iter()
                    .map(|point| point.scaled(scale))
                    .collect()
            })
            .collect();

        // 1) Hinting en el espacio del glifo, antes de la fase
        //    subpíxel: las variantes de un mismo glifo comparten
        //    el ajuste y solo difieren en su traslación.
        if hinting.is_enabled(size) {
            Self::apply_hinting(&mut scaled_contours, parser, scale, size, hinting);
        }

        // 2) Fase subpíxel, aplicada una única vez. `offset`
        //    viene de la posición física de pantalla (+y hacia
        //    abajo, igual que `SubpixelPosition`); el sistema
        //    TrueType usa +y hacia arriba, así que se niega.
        let shift_x = offset.x();
        let shift_y = -offset.y();
        if shift_x != 0.0 || shift_y != 0.0 {
            for contour in &mut scaled_contours {
                for point in contour {
                    point.x += shift_x;
                    point.y += shift_y;
                }
            }
        }

        let mut edges = Vec::new();

        for contour in &scaled_contours {
            Self::flatten_contour(
                contour,
                &mut edges,
                config.curve_tolerance(),
                config.max_curve_depth(),
            )?;
        }

        if edges.is_empty() {
            return Self::empty_glyph(id, advance_x);
        }

        let (left, bottom, right, top) =
            Self::bounds(&edges);

        if [left, bottom, right, top].iter().any(|v| !v.is_finite() || v.abs() > 1_000_000.0) {
            return Err(RasterError::LimitExceeded);
        }
        let width = (right - left) as usize;
        let height = (top - bottom) as usize;

        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(RasterError::LimitExceeded);
        }

        width
            .checked_mul(height)
            .ok_or(RasterError::LimitExceeded)?;

        let coverage = Self::generate_coverage(
            &edges,
            left,
            top,
            width,
            height,
            config.samples(),
        );

        let metrics = GlyphMetrics {
            width,
            height,
            bearing_x: left as i32,
            bearing_y: top as i32,
            advance_x,
            advance_y: 0.0,
        };

        Glyph::new(id, metrics, coverage)
            .ok_or(RasterError::InvalidCoverage)
    }

    /// Ajusta geométricamente los puntos escalados a zonas de
    /// alineación cercanas.
    ///
    /// Las zonas verticales son la línea base, el ascender y el
    /// descender de la fuente, y los extremos superior e
    /// inferior del propio glifo (alturas de capitales, x-height,
    /// descendentes y trazos planos). Las horizontales son los
    /// extremos izquierdo y derecho; solo se aplican cuando el
    /// modo admite ese eje (`Light` conserva el eje X).
    /// `Hinting::align_coordinate` aplica la intensidad efectiva
    /// según tamaño y modo, y descarta `advance_x`: el avance
    /// del layout no se modifica.
    fn apply_hinting(
        contours: &mut [Vec<Point>],
        parser: &FontParser<'_>,
        scale: f32,
        size: f32,
        hinting: &HintingConfig,
    ) {
        let mut left = f32::INFINITY;
        let mut bottom = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let mut top = f32::NEG_INFINITY;

        for point in contours.iter().flatten() {
            left = left.min(point.x);
            bottom = bottom.min(point.y);
            right = right.max(point.x);
            top = top.max(point.y);
        }

        if !left.is_finite()
            || !bottom.is_finite()
            || !right.is_finite()
            || !top.is_finite()
        {
            return;
        }

        let metrics = parser.metrics();
        let ascender = f32::from(metrics.ascender) * scale;
        let descender = f32::from(metrics.descender) * scale;

        let mut vertical_zones =
            Hinting::vertical_zones(ascender, descender, None, None);

        for position in [top, bottom] {
            if let Some(zone) = AlignmentZone::snapped(position) {
                vertical_zones.push(zone);
            }
        }

        let mut horizontal_zones = Vec::with_capacity(2);

        for position in [left, right] {
            if let Some(zone) = AlignmentZone::snapped(position) {
                horizontal_zones.push(zone);
            }
        }

        for point in contours.iter_mut().flatten() {
            point.y = Hinting::align_coordinate(
                point.y,
                HintAxis::Vertical,
                size,
                &vertical_zones,
                hinting,
            );
            point.x = Hinting::align_coordinate(
                point.x,
                HintAxis::Horizontal,
                size,
                &horizontal_zones,
                hinting,
            );
        }
    }

    fn empty_glyph(
        id: GlyphId,
        advance_x: f32,
    ) -> Result<Glyph, RasterError> {
        let metrics = GlyphMetrics {
            advance_x,
            ..GlyphMetrics::default()
        };

        Glyph::new(id, metrics, Vec::<u8>::new())
            .ok_or(RasterError::InvalidCoverage)
    }

    /// Lee contornos simples o compuestos, con límites y detección de ciclos.
    fn read_glyph_contours(
        parser: &FontParser<'_>,
        id: GlyphId,
        visited: &mut Vec<GlyphId>,
        component_count: &mut usize,
    ) -> Result<Vec<Vec<Point>>, RasterError> {
        if visited.len() >= MAX_COMPOSITE_DEPTH || *component_count >= MAX_COMPONENTS {
            return Err(RasterError::LimitExceeded);
        }
        if visited.contains(&id) {
            return Err(RasterError::InvalidOutline);
        }
        *component_count += 1;
        let data = parser.glyph_data(id)?;
        if data.is_empty() {
            return Ok(Vec::new());
        }
        let mut reader = OutlineReader::new(data);
        let count = reader.i16()?;
        if count >= 0 {
            return Self::read_contours(data);
        }
        if count != -1 {
            return Err(RasterError::InvalidOutline);
        }
        visited.push(id);
        let result = Self::read_composite(parser, data, visited, component_count);
        visited.pop();
        result
    }

    /// Une los contornos de los componentes en unidades de fuente.
    fn read_composite(
        parser: &FontParser<'_>,
        data: &[u8],
        visited: &mut Vec<GlyphId>,
        component_count: &mut usize,
    ) -> Result<Vec<Vec<Point>>, RasterError> {
        let mut reader = OutlineReader::new(data);
        reader.skip(10)?;
        let mut contours: Vec<Vec<Point>> = Vec::new();
        let mut total_points = 0_usize;
        let mut has_instructions = false;

        loop {
            let flags = reader.u16()?;
            let glyph_id = GlyphId(reader.u16()?);
            let words = flags & ARG_1_AND_2_ARE_WORDS != 0;
            let xy_values = flags & ARGS_ARE_XY_VALUES != 0;
            let (arg1, arg2) = match (words, xy_values) {
                (true, true) => (i32::from(reader.i16()?), i32::from(reader.i16()?)),
                (false, true) => (i32::from(reader.i8()?), i32::from(reader.i8()?)),
                (true, false) => (i32::from(reader.u16()?), i32::from(reader.u16()?)),
                (false, false) => (i32::from(reader.u8()?), i32::from(reader.u8()?)),
            };
            let mut transform = Transform::default();
            match flags & (WE_HAVE_A_SCALE | WE_HAVE_AN_X_AND_Y_SCALE | WE_HAVE_A_TWO_BY_TWO) {
                0 => {}
                WE_HAVE_A_SCALE => {
                    let scale = reader.f2dot14()?;
                    transform.xx = scale;
                    transform.yy = scale;
                }
                WE_HAVE_AN_X_AND_Y_SCALE => {
                    transform.xx = reader.f2dot14()?;
                    transform.yy = reader.f2dot14()?;
                }
                WE_HAVE_A_TWO_BY_TWO => {
                    transform.xx = reader.f2dot14()?;
                    transform.yx = reader.f2dot14()?;
                    transform.xy = reader.f2dot14()?;
                    transform.yy = reader.f2dot14()?;
                }
                _ => return Err(RasterError::InvalidOutline),
            }
            let scaled_offset = flags & SCALED_COMPONENT_OFFSET != 0;
            let unscaled_offset = flags & UNSCALED_COMPONENT_OFFSET != 0;
            if scaled_offset && unscaled_offset {
                return Err(RasterError::InvalidOutline);
            }
            let mut component = Self::read_glyph_contours(
                parser, glyph_id, visited, component_count,
            )?;
            let points: usize = component.iter().map(Vec::len).sum();
            total_points = total_points.checked_add(points)
                .ok_or(RasterError::LimitExceeded)?;
            if total_points > MAX_POINTS {
                return Err(RasterError::LimitExceeded);
            }
            if xy_values {
                let x = arg1 as f32;
                let y = arg2 as f32;
                if scaled_offset {
                    transform.dx = transform.xx * x + transform.xy * y;
                    transform.dy = transform.yx * x + transform.yy * y;
                } else {
                    transform.dx = x;
                    transform.dy = y;
                }
            } else {
                let parent = contours.iter().flatten().nth(arg1 as usize)
                    .copied().ok_or(RasterError::InvalidOutline)?;
                let child = component.iter().flatten().nth(arg2 as usize)
                    .copied().ok_or(RasterError::InvalidOutline)?;
                let child = transform.apply(child);
                transform.dx = parent.x - child.x;
                transform.dy = parent.y - child.y;
            }
            for contour in &mut component {
                for point in contour {
                    *point = transform.apply(*point);
                    if !point.x.is_finite() || !point.y.is_finite() {
                        return Err(RasterError::InvalidOutline);
                    }
                }
            }
            contours.extend(component);
            has_instructions |= flags & WE_HAVE_INSTRUCTIONS != 0;
            if flags & MORE_COMPONENTS == 0 {
                break;
            }
        }
        if has_instructions {
            let length = usize::from(reader.u16()?);
            reader.skip(length)?;
        }
        Ok(contours)
    }

    /// Interpreta los contornos simples de la tabla glyf.
    fn read_contours(
        data: &[u8],
    ) -> Result<Vec<Vec<Point>>, RasterError> {
        let mut reader = OutlineReader::new(data);

        let contour_count = reader.i16()?;

        if contour_count < 0 {
            return Err(RasterError::InvalidOutline);
        }

        // Ignorar bounding box original.
        reader.skip(8)?;

        if contour_count == 0 {
            return Ok(Vec::new());
        }

        let contour_count = contour_count as usize;

        if contour_count > MAX_POINTS {
            return Err(RasterError::LimitExceeded);
        }

        let mut endpoints = Vec::with_capacity(contour_count);

        for _ in 0..contour_count {
            endpoints.push(usize::from(reader.u16()?));
        }

        if endpoints.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(RasterError::InvalidOutline);
        }

        let point_count = endpoints
            .last()
            .copied()
            .ok_or(RasterError::InvalidOutline)? + 1;

        if point_count > MAX_POINTS {
            return Err(RasterError::LimitExceeded);
        }

        // Ignorar instrucciones de hinting por ahora.
        let instruction_length = usize::from(reader.u16()?);

        reader.skip(instruction_length)?;

        let mut flags = Vec::with_capacity(point_count);

        while flags.len() < point_count {
            let flag = reader.u8()?;

            flags.push(flag);

            // REPEAT_FLAG
            if flag & 0x08 != 0 {
                let repeat = usize::from(reader.u8()?);

                if flags.len() + repeat > point_count {
                    return Err(RasterError::InvalidOutline);
                }

                flags.extend(
                    std::iter::repeat_n(flag, repeat)
                );
            }
        }

        let xs = Self::read_coordinates(
            &mut reader,
            &flags,
            0x02,
            0x10,
        )?;

        let ys = Self::read_coordinates(
            &mut reader,
            &flags,
            0x04,
            0x20,
        )?;

        let points: Vec<Point> = (0..point_count)
            .map(|index| Point {
                x: xs[index] as f32,
                y: ys[index] as f32,
                on_curve: flags[index] & 0x01 != 0,
            })
            .collect();

        let mut contours = Vec::new();
        let mut start = 0;

        for end in endpoints {
            let contour = points
                .get(start..=end)
                .ok_or(RasterError::InvalidOutline)?;

            contours.push(contour.to_vec());

            start = end + 1;
        }

        Ok(contours)
    }

    /// Decodifica coordenadas diferenciales TrueType.
    fn read_coordinates(
        reader: &mut OutlineReader<'_>,
        flags: &[u8],
        short_flag: u8,
        same_flag: u8,
    ) -> Result<Vec<i32>, RasterError> {
        let mut coordinates = Vec::with_capacity(flags.len());

        let mut current = 0_i32;

        for &flag in flags {
            let delta = if flag & short_flag != 0 {
                let value = i32::from(reader.u8()?);

                if flag & same_flag != 0 {
                    value
                } else {
                    -value
                }
            } else if flag & same_flag != 0 {
                0
            } else {
                i32::from(reader.i16()?)
            };

            current = current
                .checked_add(delta)
                .ok_or(RasterError::InvalidOutline)?;

            if i16::try_from(current).is_err() {
                return Err(RasterError::InvalidOutline);
            }

            coordinates.push(current);
        }

        Ok(coordinates)
    }

    /// Convierte un contorno TrueType en segmentos.
    fn flatten_contour(
        points: &[Point],
        edges: &mut Vec<Edge>,
        tolerance: f32,
        max_depth: usize,
    ) -> Result<(), RasterError> {
        if points.is_empty() {
            return Ok(());
        }

        let first = points[0];
        let last = points[points.len() - 1];

        let (start, sequence) = if first.on_curve {
            (first, &points[1..])
        } else if last.on_curve {
            (last, &points[..points.len() - 1])
        } else {
            (last.midpoint(first), points)
        };

        let mut current = start;
        let mut control: Option<Point> = None;

        for &point in sequence {
            if point.on_curve {
                if let Some(previous) = control.take() {
                    Self::quadratic(
                        current,
                        previous,
                        point,
                        edges,
                        tolerance,
                        max_depth,
                    )?;
                } else {
                    Self::push_edge(current, point, edges)?;
                }

                current = point;
            } else if let Some(previous) = control {
                let middle = previous.midpoint(point);

                Self::quadratic(
                    current,
                    previous,
                    middle,
                    edges,
                    tolerance,
                    max_depth,
                )?;

                current = middle;
                control = Some(point);
            } else {
                control = Some(point);
            }
        }

        if let Some(point) = control {
            Self::quadratic(current, point, start, edges, tolerance, max_depth)?;
        } else {
            Self::push_edge(current, start, edges)?;
        }

        Ok(())
    }

    fn push_edge(
        start: Point,
        end: Point,
        edges: &mut Vec<Edge>,
    ) -> Result<(), RasterError> {
        if start.x == end.x && start.y == end.y {
            return Ok(());
        }

        if edges.len() >= MAX_EDGES {
            return Err(RasterError::LimitExceeded);
        }

        edges.push(Edge { start, end });

        Ok(())
    }

    /// Aproxima adaptativamente una curva cuadrática.
    fn quadratic(
        start: Point,
        control: Point,
        end: Point,
        edges: &mut Vec<Edge>,
        tolerance: f32,
        max_depth: usize,
    ) -> Result<(), RasterError> {
        Self::subdivide(start, control, end, edges, tolerance, max_depth, 0)
    }

    fn subdivide(
        start: Point,
        control: Point,
        end: Point,
        edges: &mut Vec<Edge>,
        tolerance: f32,
        max_depth: usize,
        depth: usize,
    ) -> Result<(), RasterError> {
        let dx = start.x - 2.0 * control.x + end.x;
        let dy = start.y - 2.0 * control.y + end.y;

        // La desviación máxima entre la curva y su cuerda es
        // 0.25 * |(dx, dy)|. Subdividir hasta que no supere la
        // tolerancia configurada, expresada en píxeles físicos:
        // flatness <= (4 * tolerance)^2.
        let flatness = dx * dx + dy * dy;
        let limit = (4.0 * tolerance) * (4.0 * tolerance);

        if flatness <= limit || depth >= max_depth {
            return Self::push_edge(start, end, edges);
        }

        let a = start.midpoint(control);
        let b = control.midpoint(end);
        let middle = a.midpoint(b);

        Self::subdivide(start, a, middle, edges, tolerance, max_depth, depth + 1)?;

        Self::subdivide(middle, b, end, edges, tolerance, max_depth, depth + 1)
    }

    fn bounds(edges: &[Edge]) -> (f32, f32, f32, f32) {
        let mut left = f32::INFINITY;
        let mut bottom = f32::INFINITY;

        let mut right = f32::NEG_INFINITY;
        let mut top = f32::NEG_INFINITY;

        for edge in edges {
            for point in [edge.start, edge.end] {
                left = left.min(point.x);
                bottom = bottom.min(point.y);

                right = right.max(point.x);
                top = top.max(point.y);
            }
        }

        (
            left.floor(),
            bottom.floor(),
            right.ceil(),
            top.ceil(),
        )
    }

    /// Genera una máscara mediante supermuestreo.
    ///
    /// `samples_per_axis` llega a 16 (256 muestras por píxel),
    /// por lo que el acumulador es `u32`: un `u8` desbordaría
    /// al contar la muestra 256. El eje Y tipográfico (positivo
    /// hacia arriba) se invierte aquí: la fila 0 de la máscara
    /// es la superior y `top` es el borde superior.
    fn generate_coverage(
        edges: &[Edge],
        left: f32,
        top: f32,
        width: usize,
        height: usize,
        samples_per_axis: usize,
    ) -> Vec<u8> {
        let mut counts = vec![0_u32; width * height];
        let samples = u32::try_from(samples_per_axis * samples_per_axis)
            .unwrap_or(u32::MAX);

        let mut intersections = Vec::new();

        for y in 0..height {
            for sy in 0..samples_per_axis {
                let py = top - y as f32
                    - (sy as f32 + 0.5) / samples_per_axis as f32;

                intersections.clear();

                for edge in edges {
                    let a = edge.start;
                    let b = edge.end;

                    let direction = if a.y <= py && b.y > py {
                        1_i32
                    } else if b.y <= py && a.y > py {
                        -1_i32
                    } else {
                        continue;
                    };

                    let t = (py - a.y) / (b.y - a.y);
                    let x = a.x + t * (b.x - a.x);

                    intersections.push((x, direction));
                }

                intersections.sort_unstable_by(
                    |a, b| a.0.total_cmp(&b.0)
                );

                let mut index = 0;
                let mut winding = 0_i32;

                for x in 0..width {
                    for sx in 0..samples_per_axis {
                        let px = left + x as f32
                            + (sx as f32 + 0.5)
                                / samples_per_axis as f32;

                        while index < intersections.len()
                            && intersections[index].0 <= px
                        {
                            winding += intersections[index].1;
                            index += 1;
                        }

                        // Non-zero winding rule.
                        if winding != 0 {
                            counts[y * width + x] += 1;
                        }
                    }
                }
            }
        }

        counts.into_iter()
            .map(|count| {
                ((count * 255 + samples / 2) / samples) as u8
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typography::{Font, FontFamily};

    fn roboto() -> Font {
        Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Regular.ttf"
            ).as_slice(),
        )
    }

    #[test]
    fn rasterize_letter() {
        let font = roboto();

        let parser = FontParser::parse(&font).unwrap();

        let id = parser
            .glyph_id('A')
            .unwrap()
            .unwrap();

        let glyph = Rasterizer::rasterize(
            &parser,
            id,
            32.0,
        ).unwrap();

        assert!(glyph.width() > 0);
        assert!(glyph.height() > 0);
        assert!(glyph.advance_x() > 0.0);

        assert_eq!(
            glyph.coverage().len(),
            glyph.width() * glyph.height(),
        );

        assert!(
            glyph.coverage().iter().any(|&value| value > 0)
        );
    }

    #[test]
    fn rasterize_space() {
        let font = roboto();

        let parser = FontParser::parse(&font).unwrap();

        let id = parser
            .glyph_id(' ')
            .unwrap()
            .unwrap();

        let glyph = Rasterizer::rasterize(
            &parser,
            id,
            16.0,
        ).unwrap();

        assert!(glyph.is_empty());
        assert!(glyph.advance_x() > 0.0);
    }

    #[test]
    fn reject_invalid_size() {
        let font = roboto();

        let parser = FontParser::parse(&font).unwrap();

        let id = parser
            .glyph_id('A')
            .unwrap()
            .unwrap();

        assert!(
            Rasterizer::rasterize(&parser, id, 0.0).is_err()
        );

        assert!(
            Rasterizer::rasterize(&parser, id, f32::NAN)
                .is_err()
        );
    }

    #[test]
    fn rasterize_accented_characters() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        for character in "áéíóúÁÉÍÓÚñÑüÜ".chars() {
            let id = parser.glyph_id(character).unwrap().unwrap();
            let glyph = Rasterizer::rasterize(&parser, id, 32.0)
                .unwrap_or_else(|error| panic!("Failed to rasterize {character}: {error}"));
            assert!(glyph.width() > 0 && glyph.height() > 0);
            assert!(glyph.advance_x() > 0.0);
            assert_eq!(glyph.coverage().len(), glyph.width() * glyph.height());
            assert!(glyph.coverage().iter().any(|&value| value > 0));
            println!("{character} => {}x{}", glyph.width(), glyph.height());
        }
    }

    #[test]
    fn accent_increases_glyph_height() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let base = parser.glyph_id('a').unwrap().unwrap();
        let accented = parser.glyph_id('á').unwrap().unwrap();
        let base = Rasterizer::rasterize(&parser, base, 48.0).unwrap();
        let accented = Rasterizer::rasterize(&parser, accented, 48.0).unwrap();
        assert!(accented.height() > base.height());
    }

    #[test]
    fn composite_self_reference_is_rejected_not_hung() {
        // II.9H: a composite glyph whose first component refers
        // to itself must fail with a typed error (visited-set
        // cycle guard), never recurse forever or panic.
        const ROBOTO: &[u8] = include_bytes!("../../assets/fonts/Roboto/static/Roboto-Regular.ttf");
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let mut target: Option<(GlyphId, usize)> = None;
        for index in 0..parser.metrics().glyph_count {
            let id = GlyphId(index);
            let data = parser.glyph_data(id).unwrap();
            if data.len() >= 12 && i16::from_be_bytes([data[0], data[1]]) == -1 {
                // Font copies bytes into its Arc on construction;
                // offsets are relative to that allocation, which
                // preserves indices of the source bytes verbatim.
                let offset = (data.as_ptr() as usize) - (font.data().as_ptr() as usize);
                target = Some((id, offset));
                break;
            }
        }
        let (id, offset) = target.expect("roboto has composite glyphs");
        let mut mutated = ROBOTO.to_vec();
        // First component record: flags(2) at +10, glyphIndex(2) at +12.
        mutated[offset + 12..offset + 14].copy_from_slice(&(id.0 as u16).to_be_bytes());
        let font2 = crate::typography::Font::new(crate::typography::FontFamily::Roboto, mutated.as_slice());
        let parser2 = FontParser::parse(&font2).unwrap();
        assert!(
            Rasterizer::rasterize(&parser2, id, 24.0).is_err(),
            "self-referencing composite must be a typed error"
        );
    }

    #[test]
    fn composite_glyph_multiple_sizes() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('ñ').unwrap().unwrap();
        for size in [12.0, 16.0, 24.0, 32.0, 64.0] {
            let glyph = Rasterizer::rasterize(&parser, id, size).unwrap();
            assert_eq!(glyph.coverage().len(), glyph.width() * glyph.height());
            assert!(glyph.advance_x() > 0.0);
            assert!(glyph.coverage().iter().any(|&value| value > 0));
        }
    }

    #[test]
    fn rasterize_actual_composite_glyphs() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let mut tested = 0;
        for index in 0..parser.metrics().glyph_count {
            let id = GlyphId(index);
            let data = parser.glyph_data(id).unwrap();
            if data.len() < 10 || i16::from_be_bytes([data[0], data[1]]) != -1 {
                continue;
            }
            let glyph = Rasterizer::rasterize(&parser, id, 24.0)
                .unwrap_or_else(|error| panic!("Composite glyph {index}: {error}"));
            assert_eq!(glyph.coverage().len(), glyph.width() * glyph.height());
            tested += 1;
        }
        println!("Composite glyphs tested: {tested}");
        assert!(tested > 0);
    }

    fn configured(
        parser: &FontParser<'_>,
        id: GlyphId,
        size: f32,
        quality: RasterQuality,
        offset: SubpixelOffset,
        hinting: &HintingConfig,
    ) -> Glyph {
        Rasterizer::rasterize_with_config(
            parser, id, size, &RasterConfig::new(quality), offset, hinting,
        )
        .unwrap()
    }

    fn assert_same_glyph(a: &Glyph, b: &Glyph) {
        assert_eq!(a.coverage(), b.coverage());
        assert_eq!(a.width(), b.width());
        assert_eq!(a.height(), b.height());
        assert_eq!(a.metrics().bearing_x, b.metrics().bearing_x);
        assert_eq!(a.metrics().bearing_y, b.metrics().bearing_y);
        assert_eq!(a.advance_x(), b.advance_x());
    }

    #[test]
    fn rasterize_preserves_legacy_balanced_output() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('O').unwrap().unwrap();
        let legacy = Rasterizer::rasterize(&parser, id, 32.0).unwrap();
        let balanced = configured(
            &parser, id, 32.0, RasterQuality::Balanced,
            SubpixelOffset::ZERO, &HintingConfig::new(HintingMode::None),
        );
        assert_same_glyph(&legacy, &balanced);
    }

    #[test]
    fn quality_levels_change_coverage_without_changing_advance() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('O').unwrap().unwrap();
        let none = HintingConfig::new(HintingMode::None);
        let low = configured(&parser, id, 32.0, RasterQuality::Low, SubpixelOffset::ZERO, &none);
        let ultra = configured(&parser, id, 32.0, RasterQuality::Ultra, SubpixelOffset::ZERO, &none);
        assert_ne!(low.coverage(), ultra.coverage());
        assert_eq!(low.advance_x(), ultra.advance_x());
        assert_eq!(low.coverage().len(), low.width() * low.height());
        assert_eq!(ultra.coverage().len(), ultra.width() * ultra.height());
        // Interior totalmente cubierto: con 16x16 = 256 muestras un
        // acumulador u8 desbordaría a 0 en vez de producir 255.
        assert_eq!(ultra.coverage().iter().max(), Some(&255));
    }

    #[test]
    fn subpixel_offsets_shift_coverage_once() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('A').unwrap().unwrap();
        let none = HintingConfig::new(HintingMode::None);
        let base = configured(&parser, id, 24.0, RasterQuality::High, SubpixelOffset::ZERO, &none);
        for offset in [
            SubpixelOffset::new(2, 0).unwrap(),
            SubpixelOffset::new(0, 2).unwrap(),
            SubpixelOffset::new(3, 1).unwrap(),
        ] {
            let shifted = configured(&parser, id, 24.0, RasterQuality::High, offset, &none);
            assert_ne!(base.coverage(), shifted.coverage(), "offset {offset:?}");
            assert_eq!(base.advance_x(), shifted.advance_x());
            assert_eq!(shifted.coverage().len(), shifted.width() * shifted.height());
            // El desplazamiento es menor que un píxel, así que las
            // dimensiones solo pueden variar en un píxel de borde.
            assert!(shifted.width().abs_diff(base.width()) <= 1);
            assert!(shifted.height().abs_diff(base.height()) <= 1);
            assert!(shifted.metrics().bearing_x.abs_diff(base.metrics().bearing_x) <= 1);
            assert!(shifted.metrics().bearing_y.abs_diff(base.metrics().bearing_y) <= 1);
        }
    }

    #[test]
    fn subpixel_y_moves_down_on_screen() {
        // `SubpixelOffset::y` es hacia abajo en pantalla (la
        // misma convención que `SubpixelPosition` y el layout).
        // En coordenadas TrueType (Y hacia arriba) eso es una
        // traslación negativa. Si el signo se invirtiera, la
        // línea base quedaría 2 * 0.75 px por encima: para la
        // 'H' de Roboto a 24 px el bearing_y bajaría de 18 a 17
        // y la fila inferior (el vástago apoyado en la línea
        // base menos 0.75 px) conservaría ~3/4 de cobertura.
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('H').unwrap().unwrap();
        let none = HintingConfig::new(HintingMode::None);
        let base = configured(&parser, id, 24.0, RasterQuality::High, SubpixelOffset::ZERO, &none);
        let shifted_down = configured(
            &parser, id, 24.0, RasterQuality::High,
            SubpixelOffset::new(0, 3).unwrap(), &none,
        );

        assert!(
            shifted_down.metrics().bearing_y < base.metrics().bearing_y,
            "screen-down shift must lower the TrueType bearing_y: {} !< {}",
            shifted_down.metrics().bearing_y,
            base.metrics().bearing_y,
        );

        let width = shifted_down.width();
        let bottom_row = &shifted_down.coverage()
            [(shifted_down.height() - 1) * width..shifted_down.height() * width];
        let bottom_max = *bottom_row.iter().max().unwrap_or(&0);
        assert!(
            bottom_max > 128 && bottom_max < 255,
            "baseline stem should keep ~3/4 coverage in the lowest band, got {bottom_max}"
        );
        assert_eq!(base.advance_x(), shifted_down.advance_x());
    }

    #[test]
    fn hinting_preserves_advance_and_is_normalized_at_large_sizes() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('H').unwrap().unwrap();
        let none = HintingConfig::new(HintingMode::None);
        let light = HintingConfig::new(HintingMode::Light);
        let plain = configured(&parser, id, 12.0, RasterQuality::High, SubpixelOffset::ZERO, &none);
        let hinted = configured(&parser, id, 12.0, RasterQuality::High, SubpixelOffset::ZERO, &light);
        assert_eq!(plain.advance_x(), hinted.advance_x());
        assert_eq!(hinted.coverage().len(), hinted.width() * hinted.height());
        assert!(hinted.coverage().iter().any(|&value| value > 0));

        // Por encima de max_size el hinting no está activo y el
        // resultado coincide con None (misma normalización que
        // aplica HintingKey en el caché).
        let strong = HintingConfig::new(HintingMode::Strong);
        let large_none = configured(&parser, id, 32.0, RasterQuality::High, SubpixelOffset::ZERO, &none);
        let large_strong = configured(&parser, id, 32.0, RasterQuality::High, SubpixelOffset::ZERO, &strong);
        assert_same_glyph(&large_none, &large_strong);
    }

    #[test]
    fn reject_invalid_hinting_config() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('A').unwrap().unwrap();
        let bad = HintingConfig::new(HintingMode::Light).with_strength(f32::NAN);
        let result = Rasterizer::rasterize_with_config(
            &parser, id, 16.0, &RasterConfig::default(),
            SubpixelOffset::ZERO, &bad,
        );
        assert!(matches!(result, Err(RasterError::InvalidConfig)));
    }

    #[test]
    fn composite_glyph_with_config_subpixel_and_hinting() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();
        let id = parser.glyph_id('ñ').unwrap().unwrap();
        let hinting = HintingConfig::new(HintingMode::Normal);
        let glyph = configured(
            &parser, id, 16.0, RasterQuality::Ultra,
            SubpixelOffset::new(1, 2).unwrap(), &hinting,
        );
        assert_eq!(glyph.coverage().len(), glyph.width() * glyph.height());
        assert!(glyph.advance_x() > 0.0);
        assert!(glyph.coverage().iter().any(|&value| value > 0));
    }
}