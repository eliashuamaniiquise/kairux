use std::collections::BTreeSet;

use super::{FontParser, FontParseError, GlyphId};

/// Lector seguro de tablas de posicionamiento.
pub(crate) struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub(crate) fn bytes(
        &self,
        offset: usize,
        length: usize,
    ) -> Option<&'a [u8]> {
        self.data.get(
            offset..offset.checked_add(length)?
        )
    }

    pub(crate) fn u16(&self, offset: usize) -> Option<u16> {
        let bytes = self.bytes(offset, 2)?;

        Some(u16::from_be_bytes([
            bytes[0],
            bytes[1],
        ]))
    }

    pub(crate) fn i16(&self, offset: usize) -> Option<i16> {
        Some(self.u16(offset)? as i16)
    }

    pub(crate) fn u32(&self, offset: usize) -> Option<u32> {
        let bytes = self.bytes(offset, 4)?;

        Some(u32::from_be_bytes([
            bytes[0],
            bytes[1],
            bytes[2],
            bytes[3],
        ]))
    }

    pub(crate) fn sub(&self, offset: usize) -> Option<Self> {
        Some(Self::new(self.data.get(offset..)?))
    }

    pub(crate) fn offset16(&self, position: usize) -> Option<Self> {
        let offset = usize::from(self.u16(position)?);

        self.sub(offset)
    }
}

/// Motor de ajustes tipográficos horizontales.
pub struct Kerning;

impl Kerning {
    /// Obtiene el ajuste entre dos glifos,
    /// expresado en unidades originales de la fuente.
    pub fn adjustment(
        parser: &FontParser<'_>,
        left: GlyphId,
        right: GlyphId,
    ) -> Result<i32, FontParseError> {
        // TYP-03: resolve each pair once per font (the GPOS
        // feature/lookup scan dominated small-text spacing).
        let cache = parser.kern_cache();
        if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&(left.0, right.0)) {
            return Ok(*hit);
        }
        let value = Self::adjustment_uncached(parser, left, right)?;
        {
            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= 100_000 {
                cache.clear();
            }
            cache.insert((left.0, right.0), value);
        }
        Ok(value)
    }

    fn adjustment_uncached(
        parser: &FontParser<'_>,
        left: GlyphId,
        right: GlyphId,
    ) -> Result<i32, FontParseError> {
        if left.0 >= parser.metrics().glyph_count
            || right.0 >= parser.metrics().glyph_count
        {
            return Err(FontParseError::InvalidGlyph);
        }

        // Priorizar los ajustes OpenType modernos.
        match parser.table(*b"GPOS") {
            Ok(data) => {
                if let Some(value) =
                    Self::gpos_adjustment(data, left, right)
                        .ok_or(FontParseError::InvalidTable)?
                {
                    return Ok(value);
                }
            }

            Err(FontParseError::MissingTable(_)) => {}

            Err(error) => return Err(error),
        }

        // Utilizar kern como mecanismo alternativo.
        match parser.table(*b"kern") {
            Ok(data) => {
                Self::kern_adjustment(data, left, right)
                    .ok_or(FontParseError::InvalidTable)
            }

            Err(FontParseError::MissingTable(_)) => Ok(0),

            Err(error) => Err(error),
        }
    }

    /// Obtiene el ajuste expresado en píxeles.
    pub fn pixels(
        parser: &FontParser<'_>,
        left: GlyphId,
        right: GlyphId,
        size: f32,
    ) -> Result<f32, FontParseError> {
        let adjustment =
            Self::adjustment(parser, left, right)?;

        Ok(adjustment as f32 * parser.scale(size))
    }

    // -------------------------------------------------
    // KERN TABLE
    // -------------------------------------------------

    fn kern_adjustment(
        data: &[u8],
        left: GlyphId,
        right: GlyphId,
    ) -> Option<i32> {
        let reader = Reader::new(data);

        // OpenType kern version 0.
        if reader.u16(0)? != 0 {
            return Some(0);
        }

        let count = usize::from(reader.u16(2)?);

        let mut offset = 4;
        let mut adjustment = 0_i32;

        for _ in 0..count {
            let length =
                usize::from(reader.u16(offset + 2)?);

            if length < 6 {
                return None;
            }

            let coverage = reader.u16(offset + 4)?;
            let format = coverage >> 8;

            let horizontal = coverage & 0x0001 != 0;
            let minimum = coverage & 0x0002 != 0;
            let cross_stream = coverage & 0x0004 != 0;
            let replace = coverage & 0x0008 != 0;

            let table = Reader::new(
                reader.bytes(offset, length)?
            );

            if format == 0
                && horizontal
                && !minimum
                && !cross_stream
                && let Some(value) = Self::kern_format0(&table, left, right)?
            {
                if replace {
                    adjustment = i32::from(value);
                } else {
                    adjustment = adjustment
                        .checked_add(i32::from(value))?;
                }
            }

            offset = offset.checked_add(length)?;
        }

        Some(adjustment)
    }

    fn kern_format0(
        table: &Reader<'_>,
        left: GlyphId,
        right: GlyphId,
    ) -> Option<Option<i16>> {
        let count = usize::from(table.u16(6)?);

        table.bytes(14, count.checked_mul(6)?)?;

        let target =
            (u32::from(left.0) << 16)
            | u32::from(right.0);

        let mut low = 0;
        let mut high = count;

        while low < high {
            let middle = low + (high - low) / 2;
            let position = 14 + middle * 6;

            let key = table.u32(position)?;

            match key.cmp(&target) {
                std::cmp::Ordering::Less => {
                    low = middle + 1;
                }

                std::cmp::Ordering::Greater => {
                    high = middle;
                }

                std::cmp::Ordering::Equal => {
                    return Some(Some(
                        table.i16(position + 4)?
                    ));
                }
            }
        }

        Some(None)
    }

    // -------------------------------------------------
    // GPOS TABLE
    // -------------------------------------------------

    fn gpos_adjustment(
        data: &[u8],
        left: GlyphId,
        right: GlyphId,
    ) -> Option<Option<i32>> {
        let reader = Reader::new(data);

        if reader.u16(0)? != 1 {
            return Some(None);
        }

        let features = reader.offset16(6)?;
        let lookups = reader.offset16(8)?;

        let feature_count =
            usize::from(features.u16(0)?);

        let mut selected = BTreeSet::new();

        // Seleccionar los lookups de la característica kern.
        for index in 0..feature_count {
            let position = 2 + index * 6;

            if features.bytes(position, 4)? != b"kern" {
                continue;
            }

            let feature =
                features.offset16(position + 4)?;

            let lookup_count =
                usize::from(feature.u16(2)?);

            for lookup in 0..lookup_count {
                let id = feature.u16(4 + lookup * 2)?;

                selected.insert(id);
            }
        }

        if selected.is_empty() {
            return Some(None);
        }

        let lookup_count = lookups.u16(0)?;

        let mut adjustment = 0_i32;
        let mut supported = false;

        for id in selected {
            if id >= lookup_count {
                return None;
            }

            let lookup = lookups.offset16(
                2 + usize::from(id) * 2
            )?;

            let lookup_type = lookup.u16(0)?;
            let lookup_flags = lookup.u16(2)?;
            let subtable_count =
                usize::from(lookup.u16(4)?);

            const IGNORE_MARKS: u16 = 0x0008;
            
            // Permitir lookups con IGNORE_MARKS para pares
            // de caracteres base consecutivos.
            if lookup_flags & !IGNORE_MARKS != 0 {
                continue;
            }

            for index in 0..subtable_count {
                let subtable =
                    lookup.offset16(6 + index * 2)?;

                let pair_table = match lookup_type {
                    2 => subtable,

                    // Extension positioning.
                    9 => {
                        if subtable.u16(0)? != 1
                            || subtable.u16(2)? != 2
                        {
                            continue;
                        }

                        subtable.sub(
                            subtable.u32(4)? as usize
                        )?
                    }

                    _ => continue,
                };

                if !matches!(pair_table.u16(0)?, 1 | 2) {
                    continue;
                }

                let format1 = pair_table.u16(4)?;
                let format2 = pair_table.u16(6)?;

                // Validar los bits definidos para ValueRecord.
                if (format1 | format2) & !0x00FF != 0 {
                    continue;
                }
                
                // Esta implementación obtiene el XAdvance
                // del primer glifo.
                if format1 & 0x0004 == 0 {
                    continue;
                }

                supported = true;

                if let Some(value) =
                    Self::pair_adjustment(
                        &pair_table,
                        left,
                        right,
                    )?
                {
                    adjustment = adjustment
                        .checked_add(i32::from(value))?;

                    // Primer subtable aplicable del lookup.
                    break;
                }
            }
        }

        if supported {
            Some(Some(adjustment))
        } else {
            Some(None)
        }
    }

    fn pair_adjustment(
        table: &Reader<'_>,
        left: GlyphId,
        right: GlyphId,
    ) -> Option<Option<i16>> {
        let coverage = table.offset16(2)?;

        let index = match Self::coverage_index(
            &coverage,
            left.0,
        )? {
            Some(index) => index,
            None => return Some(None),
        };

        let value_format1 = table.u16(4)?;
        let value_format2 = table.u16(6)?;

        if (value_format1 | value_format2) & !0x00FF != 0 {
            return None;
        }
        
        if value_format1 & 0x0004 == 0 {
            return Some(None);
        }

        let size1 = Self::value_size(value_format1);
        let size2 = Self::value_size(value_format2);

        match table.u16(0)? {
            // Pares individuales.
            1 => {
                let pair_count =
                    usize::from(table.u16(8)?);

                if index >= pair_count {
                    return None;
                }

                let pairs =
                    table.offset16(10 + index * 2)?;

                let count =
                    usize::from(pairs.u16(0)?);

                let record_size = 2 + size1 + size2;

                pairs.bytes(
                    2,
                    count.checked_mul(record_size)?,
                )?;

                let mut low = 0;
                let mut high = count;

                while low < high {
                    let middle = low + (high - low) / 2;

                    let position =
                        2 + middle * record_size;

                    let glyph = pairs.u16(position)?;

                    match glyph.cmp(&right.0) {
                        std::cmp::Ordering::Less => {
                            low = middle + 1;
                        }

                        std::cmp::Ordering::Greater => {
                            high = middle;
                        }

                        std::cmp::Ordering::Equal => {
                            return Some(Some(
                                Self::x_advance(
                                    &pairs,
                                    position + 2,
                                    value_format1,
                                )?
                            ));
                        }
                    }
                }

                Some(None)
            }

            // Pares definidos mediante clases.
            2 => {
                let class1_table = table.offset16(8)?;
                let class2_table = table.offset16(10)?;

                let class1 =
                    Self::class_id(&class1_table, left.0)?;

                let class2 =
                    Self::class_id(&class2_table, right.0)?;

                let count1 = table.u16(12)?;
                let count2 = table.u16(14)?;

                if class1 >= count1 || class2 >= count2 {
                    return None;
                }

                let record_size = size1 + size2;

                let index = usize::from(class1)
                    .checked_mul(usize::from(count2))?
                    .checked_add(usize::from(class2))?;

                let position = 16_usize.checked_add(
                    index.checked_mul(record_size)?
                )?;

                table.bytes(position, record_size)?;

                Some(Some(
                    Self::x_advance(
                        table,
                        position,
                        value_format1,
                    )?
                ))
            }

            _ => Some(None),
        }
    }

    // -------------------------------------------------
    // OPENTYPE COMMON TABLES
    // -------------------------------------------------

    fn value_size(format: u16) -> usize {
        format.count_ones() as usize * 2
    }

    fn x_advance(
        table: &Reader<'_>,
        position: usize,
        format: u16,
    ) -> Option<i16> {
        if format & 0x0004 == 0 {
            return Some(0);
        }

        let offset =
            (format & 0x0003).count_ones() as usize * 2;

        table.i16(position.checked_add(offset)?)
    }

    /// Busca un glifo en una tabla Coverage.
    fn coverage_index(
        table: &Reader<'_>,
        glyph: u16,
    ) -> Option<Option<usize>> {
        let count = usize::from(table.u16(2)?);

        match table.u16(0)? {
            1 => {
                table.bytes(4, count.checked_mul(2)?)?;

                for index in 0..count {
                    if table.u16(4 + index * 2)? == glyph {
                        return Some(Some(index));
                    }
                }

                Some(None)
            }

            2 => {
                table.bytes(4, count.checked_mul(6)?)?;

                for index in 0..count {
                    let position = 4 + index * 6;

                    let start = table.u16(position)?;
                    let end = table.u16(position + 2)?;

                    let coverage =
                        table.u16(position + 4)?;

                    if start > end {
                        return None;
                    }

                    if glyph >= start && glyph <= end {
                        return Some(Some(
                            usize::from(coverage)
                                + usize::from(glyph - start)
                        ));
                    }
                }

                Some(None)
            }

            _ => None,
        }
    }

    /// Obtiene la clase OpenType de un glifo.
    fn class_id(
        table: &Reader<'_>,
        glyph: u16,
    ) -> Option<u16> {
        match table.u16(0)? {
            1 => {
                let start = table.u16(2)?;
                let count = table.u16(4)?;

                table.bytes(
                    6,
                    usize::from(count) * 2,
                )?;

                if glyph < start {
                    return Some(0);
                }

                let index = glyph - start;

                if index >= count {
                    return Some(0);
                }

                table.u16(
                    6 + usize::from(index) * 2
                )
            }

            2 => {
                let count =
                    usize::from(table.u16(2)?);

                table.bytes(4, count.checked_mul(6)?)?;

                for index in 0..count {
                    let position = 4 + index * 6;

                    let start = table.u16(position)?;
                    let end = table.u16(position + 2)?;
                    let class = table.u16(position + 4)?;

                    if start > end {
                        return None;
                    }

                    if glyph >= start && glyph <= end {
                        return Some(class);
                    }
                }

                Some(0)
            }

            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::typography::{
        Font,
        FontFamily,
    };

    fn roboto() -> Font {
        Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Regular.ttf"
            ).as_slice(),
        )
    }

    #[test]
    fn kerning_av_pair() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();

        let left = parser.glyph_id('A')
            .unwrap()
            .unwrap();

        let right = parser.glyph_id('V')
            .unwrap()
            .unwrap();

        let value = Kerning::adjustment(
            &parser,
            left,
            right,
        ).unwrap();

        println!("AV kerning: {value}");

        assert!(value < 0);
    }

    #[test]
    fn kerning_common_pairs() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();

        let pairs = [
            ('A', 'V'),
            ('V', 'A'),
            ('T', 'o'),
            ('W', 'A'),
            ('Y', 'o'),
        ];

        let mut adjusted = 0;

        for (left, right) in pairs {
            let left_id = parser.glyph_id(left)
                .unwrap()
                .unwrap();

            let right_id = parser.glyph_id(right)
                .unwrap()
                .unwrap();

            let value = Kerning::adjustment(
                &parser,
                left_id,
                right_id,
            ).unwrap();

            println!("{left}{right}: {value}");

            if value != 0 {
                adjusted += 1;
            }
        }

        assert!(adjusted > 0);
    }

    #[test]
    fn kerning_scales_with_font_size() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();

        let left = parser.glyph_id('A')
            .unwrap()
            .unwrap();

        let right = parser.glyph_id('V')
            .unwrap()
            .unwrap();

        let small = Kerning::pixels(
            &parser,
            left,
            right,
            16.0,
        ).unwrap();

        let large = Kerning::pixels(
            &parser,
            left,
            right,
            32.0,
        ).unwrap();

        assert!(small < 0.0);
        assert!((large - small * 2.0).abs() < 0.001);
    }

    #[test]
    fn invalid_glyph_id() {
        let font = roboto();
        let parser = FontParser::parse(&font).unwrap();

        let result = Kerning::adjustment(
            &parser,
            GlyphId(u16::MAX),
            GlyphId(1),
        );

        assert!(result.is_err());
    }

    #[test]
    fn legacy_kern_format0() {
        // Tabla kern sintética:
        // glifo 1 + glifo 2 = ajuste -40.
        let data = [
            0, 0, 0, 1,
            0, 0, 0, 20, 0, 1,
            0, 1, 0, 6, 0, 0, 0, 0,
            0, 1, 0, 2, 255, 216,
        ];

        let result = Kerning::kern_adjustment(
            &data,
            GlyphId(1),
            GlyphId(2),
        );

        assert_eq!(result, Some(-40));
    }

    #[test]
    fn missing_legacy_pair() {
        let data = [
            0, 0, 0, 1,
            0, 0, 0, 20, 0, 1,
            0, 1, 0, 6, 0, 0, 0, 0,
            0, 1, 0, 2, 255, 216,
        ];

        let result = Kerning::kern_adjustment(
            &data,
            GlyphId(3),
            GlyphId(4),
        );

        assert_eq!(result, Some(0));
    }

    #[test]
    fn reject_truncated_table() {
        let data = [0, 0, 0, 1];

        assert!(
            Kerning::kern_adjustment(
                &data,
                GlyphId(1),
                GlyphId(2),
            ).is_none()
        );
    }

    #[test]
    fn coverage_format1() {
        let data = [
            0, 1,
            0, 3,
            0, 10,
            0, 20,
            0, 30,
        ];

        let reader = Reader::new(&data);

        assert_eq!(
            Kerning::coverage_index(&reader, 20),
            Some(Some(1)),
        );

        assert_eq!(
            Kerning::coverage_index(&reader, 40),
            Some(None),
        );
    }

    #[test]
    fn class_definition_format1() {
        let data = [
            0, 1,
            0, 10,
            0, 3,
            0, 1,
            0, 2,
            0, 3,
        ];

        let reader = Reader::new(&data);

        assert_eq!(
            Kerning::class_id(&reader, 11),
            Some(2),
        );

        assert_eq!(
            Kerning::class_id(&reader, 99),
            Some(0),
        );
    }

    #[test]
    fn gpos_pair_format1() {
        let data = [
            0, 1,       // Format
            0, 12,      // Coverage offset
            0, 4,       // ValueFormat1: XAdvance
            0, 0,       // ValueFormat2
            0, 1,       // PairSetCount
            0, 18,      // PairSetOffset

            0, 1,       // Coverage format
            0, 1,       // Glyph count
            0, 10,      // First glyph

            0, 1,       // PairValueCount
            0, 20,      // Second glyph
            255, 206,   // Adjustment: -50
        ];

        let table = Reader::new(&data);

        assert_eq!(
            Kerning::pair_adjustment(
                &table,
                GlyphId(10),
                GlyphId(20),
            ),
            Some(Some(-50)),
        );
    }

    #[test]
    fn gpos_pair_format2() {
        let data = [
            0, 2,       // Format
            0, 24,      // Coverage offset
            0, 4,       // ValueFormat1
            0, 0,       // ValueFormat2
            0, 30,      // ClassDef1
            0, 38,      // ClassDef2
            0, 2,       // Class1Count
            0, 2,       // Class2Count

            0, 0,       // Class 0, 0
            0, 0,       // Class 0, 1
            0, 0,       // Class 1, 0
            255, 196,   // Class 1, 1: -60

            0, 1,       // Coverage format
            0, 1,       // Count
            0, 10,      // Glyph

            0, 1,       // ClassDef1 format
            0, 10,      // Start glyph
            0, 1,       // Count
            0, 1,       // Class

            0, 1,       // ClassDef2 format
            0, 20,      // Start glyph
            0, 1,       // Count
            0, 1,       // Class
        ];

        let table = Reader::new(&data);

        assert_eq!(
            Kerning::pair_adjustment(
                &table,
                GlyphId(10),
                GlyphId(20),
            ),
            Some(Some(-60)),
        );
    }
}
