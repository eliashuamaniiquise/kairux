/// Roles tipográficos disponibles con máscaras de cobertura a 1× y 2×.
#[derive(Clone, Copy)]
pub enum TextStyle {
    Small,
    Body,
    Label,
    Name,
    Heading,
    Figure,
}

/// Familias proporcionales integradas. Noto combina Sans con Serif en títulos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontFamily {
    #[default]
    Roboto,
    Noto,
}

const EXTRA: &str = "áéíóúüñÁÉÍÓÚÜÑ¿¡º·—";
const GLYPHS: usize = 114;
const RECORD: usize = 12;
const KERNING: usize = 1 + GLYPHS * RECORD;
const MASKS: usize = KERNING + GLYPHS * GLYPHS;
const SUBPIXELS: i128 = 16;

pub(crate) struct Typeface(&'static [u8]);

pub(crate) struct Glyph {
    pub left: i16,
    pub top: i16,
    pub width: usize,
    pub height: usize,
    pub coverage: &'static [u8],
}

macro_rules! atlas {
    ($name:literal, $density:expr) => {
        if $density == 2 {
            Typeface(include_bytes!(concat!(
                "../../assets/type/",
                $name,
                "-2x.bin"
            )))
        } else {
            Typeface(include_bytes!(concat!(
                "../../assets/type/",
                $name,
                "-1x.bin"
            )))
        }
    };
}

impl FontFamily {
    pub(crate) fn face(self, style: TextStyle, density: usize) -> Typeface {
        use TextStyle::*;
        match (self, style) {
            (Self::Roboto, Small) => atlas!("roboto-small", density),
            (Self::Roboto, Body) => atlas!("roboto-body", density),
            (Self::Roboto, Label) => atlas!("roboto-label", density),
            (Self::Roboto, Name) => atlas!("roboto-name", density),
            (Self::Roboto, Heading) => atlas!("roboto-heading", density),
            (Self::Roboto, Figure) => atlas!("roboto-figure", density),
            (Self::Noto, Small) => atlas!("small", density),
            (Self::Noto, Body) => atlas!("body", density),
            (Self::Noto, Label) => atlas!("label", density),
            (Self::Noto, Name) => atlas!("name", density),
            (Self::Noto, Heading) => atlas!("heading", density),
            (Self::Noto, Figure) => atlas!("figure", density),
        }
    }
}

impl Typeface {
    pub(crate) fn line_height(&self) -> usize {
        usize::from(self.0[0])
    }

    fn index(character: char) -> usize {
        if (' '..='~').contains(&character) {
            character as usize - b' ' as usize
        } else {
            EXTRA
                .chars()
                .position(|extra| extra == character)
                .map_or((b'?' - b' ') as usize, |index| 95 + index)
        }
    }

    // Los avances y el ajuste entre pares se expresan en dieciseisavos de un
    // píxel lógico. El atlas de destino solo cambia la máscara y sus bearings.
    fn line<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (i128, i128, usize)> + 'a {
        let mut previous = None;
        let mut pen = 0_i128;
        text.chars().map(move |character| {
            let index = Self::index(character);
            if let Some(previous) = previous {
                pen += i128::from(self.0[KERNING + previous * GLYPHS + index] as i8);
            }
            let start = pen;
            let entry = 1 + index * RECORD;
            pen += i128::from(u16::from_le_bytes([self.0[entry], self.0[entry + 1]]));
            previous = Some(index);
            (start, pen, entry)
        })
    }

    pub(crate) fn line_width(&self, text: &str) -> usize {
        self.line(text).last().map_or(0, |(_, advance, _)| {
            ((advance + SUBPIXELS - 1) / SUBPIXELS).clamp(0, usize::MAX as i128) as usize
        })
    }

    pub(crate) fn layout<'a>(
        &'a self,
        text: &'a str,
        density: usize,
    ) -> impl Iterator<Item = (i128, Glyph)> + 'a {
        self.line(text).map(move |(position, _, entry)| {
            let left = i16::from_le_bytes([self.0[entry + 2], self.0[entry + 3]]);
            let top = i16::from_le_bytes([self.0[entry + 4], self.0[entry + 5]]);
            let width = usize::from(self.0[entry + 6]);
            let height = usize::from(self.0[entry + 7]);
            let offset =
                u32::from_le_bytes(self.0[entry + 8..entry + RECORD].try_into().unwrap()) as usize;
            let start = MASKS + offset;
            let x = (position * density as i128 + SUBPIXELS / 2).div_euclid(SUBPIXELS);
            (
                x,
                Glyph {
                    left,
                    top,
                    width,
                    height,
                    coverage: &self.0[start..start + width * height],
                },
            )
        })
    }
}
