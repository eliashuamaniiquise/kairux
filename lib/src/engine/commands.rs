//! Comandos gráficos tipados: las instrucciones que emite el
//! compositor y ejecuta un backend, sin tocar la superficie.
//!
//! Cada variante representa una operación que el motor ya sabía
//! hacer vía `Painter` (las variantes evaluadas y descartadas
//! están justificadas en el informe de la fase: `DrawBorder` se
//! descompone en dos rellenos —borde + interior—; `DrawRect` es
//! `FillRoundedRect` con radio 0 y su atajo de relleno sólido;
//! `DrawGradient` viaja como par (top, bottom) del relleno; y
//! `DrawGlyph*` no existe porque el layout tipográfico y la
//! rasterización de glifos siguen en el backend vía
//! `FontManager`, igual que hoy: el comando lleva el texto
//! completo, no glifos sueltos).
//!
//! Coordenadas lógicas (i128 con signo en rects, como en
//! `RoundedRect`): el backend escala a físicas con la densidad
//! vigente, igual que hacía `Painter` sobre la superficie.
//! El clip efectivo lo marca la pila PushClip/PopClip del
//! backend; `DrawText` no lleva clip propio y hereda el de la
//! pila en el punto de emisión (en el compositor: el clip que
//! recibía el nodo al pintar, exactamente como antes).

use crate::Color;
use crate::typography::{FontFamily, TextAlign, TextStyle, TextWrap};
use crate::widgets::RgbImage;

use super::painter::RoundedRect;
use super::surface::Clip;

/// Una instrucción de pintado, en orden de composición.
#[derive(Clone, Copy)]
pub(super) enum DrawCommand<'a> {
    /// Rellena toda la superficie con el color (inicio de frame).
    Clear(Color),
    /// Rellena un rectángulo redondeado con degradado vertical
    /// (top == bottom es el caso sólido, con atajo en el backend).
    FillRoundedRect {
        rect: RoundedRect,
        top: Color,
        bottom: Color,
    },
    /// Sombra suave bajo un rectángulo redondeado.
    DrawShadow { rect: RoundedRect, depth: u8 },
    /// Imagen RGB escalada (cover) dentro del rect, con opacidad.
    DrawImage {
        image: RgbImage,
        rect: RoundedRect,
        opacity: u8,
    },
    /// Texto completo en una posición lógica; el backend lo
    /// compone con `FontManager` (métricas y caché compartidas).
    DrawText {
        x: i128,
        y: i128,
        value: &'a str,
        color: Color,
        family: &'a FontFamily,
        style: TextStyle,
        wrap: TextWrap,
        align: TextAlign,
        max_width: Option<f32>,
    },
    /// Empuja un clip lógico (intersectado al ejecutar).
    PushClip(Clip),
    /// Restaura el clip anterior de la pila.
    PopClip,
}

impl core::fmt::Debug for DrawCommand<'_> {
    /// Resumen inspeccionable sin volcar píxeles ni textos largos:
    /// variante y geometría (suficiente para comparar listas en tests).
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DrawCommand::Clear(color) => write!(f, "Clear({color:?})"),
            DrawCommand::FillRoundedRect { rect, top, .. } => write!(
                f,
                "FillRoundedRect(x={}, y={}, {}x{}, r={}, top={top:?})",
                rect.x, rect.y, rect.width, rect.height, rect.radius
            ),
            DrawCommand::DrawShadow { rect, depth } => write!(
                f,
                "DrawShadow(x={}, y={}, {}x{}, r={}, depth={depth})",
                rect.x, rect.y, rect.width, rect.height, rect.radius
            ),
            DrawCommand::DrawImage {
                image,
                rect,
                opacity,
            } => write!(
                f,
                "DrawImage({}x{} @ {},{}, {}x{}, opacity={opacity})",
                image.width, image.height, rect.x, rect.y, rect.width, rect.height
            ),
            DrawCommand::DrawText { value, x, y, .. } => {
                write!(f, "DrawText({value:.24?} @ {x},{y})")
            }
            DrawCommand::PushClip(clip) => write!(
                f,
                "PushClip({}..{}, {}..{})",
                clip.left, clip.right, clip.top, clip.bottom
            ),
            DrawCommand::PopClip => write!(f, "PopClip"),
        }
    }
}
