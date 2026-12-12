//! Blend-mode numbering for the GPU blend shader.
//!
//! The fragment shader branches on this index and
//! evaluates the exact premultiplied equations of
//! `core::color::Premultiplied::blend` (W3C separable
//! modes included). Indices are stable within the phase;
//! the mapping is unit-tested for uniqueness.

use crate::core::BlendMode;

pub(crate) fn blend_mode_index(mode: BlendMode) -> f32 {
    match mode {
        BlendMode::SourceOver => 0.0,
        BlendMode::Source => 1.0,
        BlendMode::DestinationOver => 2.0,
        BlendMode::SourceIn => 3.0,
        BlendMode::DestinationIn => 4.0,
        BlendMode::Multiply => 5.0,
        BlendMode::Screen => 6.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices_are_unique_and_cover_all_modes() {
        let modes = [
            BlendMode::SourceOver,
            BlendMode::Source,
            BlendMode::DestinationOver,
            BlendMode::SourceIn,
            BlendMode::DestinationIn,
            BlendMode::Multiply,
            BlendMode::Screen,
        ];
        let indices: Vec<f32> = modes.iter().map(|m| blend_mode_index(*m)).collect();
        let mut sorted = indices.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
        sorted.dedup();
        assert_eq!(sorted.len(), modes.len());
        assert_eq!(blend_mode_index(BlendMode::SourceOver), 0.0);
    }
}
