//! Development-only differential harness (KTE.3D): prints our
//! glyph ids/clusters/advances for the corpus shared with
//! `scripts/differential_hb.py` (keep both lists in sync).
//! Ignored by default; run with:
//!   cargo test --test differential -- --ignored --nocapture > ours.txt
//!   python3 scripts/differential_hb.py ours.txt
#![allow(missing_docs)]

use kairux::typography::{Font, FontFamily, FontParser, LayoutConfig, TextLayout, TextStyle};

const ROBOTO: &[u8] = include_bytes!("../lib/assets/fonts/Roboto/static/Roboto-Regular.ttf");

const CORPUS: &[&str] = &[
    "fi ff ffi office affluent flourish",
    "AVAVA TyPy WAVE",
    "hello world",
    "e\u{301} o\u{308} n\u{303}",
    "\u{3B1}\u{3B2}\u{3B3} \u{391}\u{392}",
    "\u{410}\u{411}\u{412}",
    "The quick brown fox 12345",
    // KTE.1B canonical-equivalence cases (keep in sync with
    // scripts/differential_hb.py):
    "o\u{308}",                 // Roboto lacks U+0308; composed gid 715 exists
    "\u{1F4}",                  // Roboto cmap lacks U+01F4; G+acute glyph 1201 via ccmp
    "\u{3B1}\u{301}lia",        // Greek decomposed alpha + acute
    "\u{435}\u{308}",           // Cyrillic decomposed ie + diaeresis (yo)
    "a\u{301}\u{323}",          // multiple marks, out of canonical order
    "\u{301}x",                 // leading combining mark
    "\u{1100}\u{1161}\u{11A8}", // Hangul jamo (no Korean font: shaping unsupported)
    "\u{E9}",                   // precomposed e-acute (covered original)
    // KTE.4 directional shaping (visual order; Hebrew is
    // .notdef in Roboto on both sides). Expected DIFF by
    // convention: hb-shape orders by whole-buffer direction,
    // not per-paragraph UBA visual order (the normative
    // BidiTest/BidiCharacterTest corpora are authoritative):
    "abc\u{5D0}\u{5D1}def",
    "\u{5D0}12abc",
];

#[test]
#[ignore = "differential harness: run --ignored --nocapture (see scripts/differential_hb.py)"]
fn differential_corpus_dump() {
    let font = Font::new(FontFamily::Roboto, ROBOTO);
    let parser = FontParser::parse(&font).unwrap();
    let scale = parser.scale(20.0);
    for text in CORPUS {
        let r = TextLayout::layout(
            &parser,
            text,
            &TextStyle::new(20.0),
            &LayoutConfig::default(),
        )
        .unwrap();
        let mut pen = 0.0f32;
        let mut parts: Vec<String> = Vec::new();
        for g in &r.lines[0].glyphs {
            let units = |px: f32| (px / scale).round() as i32;
            parts.push(format!(
                "{}@{}:adv{}({},0)",
                g.id.0,
                g.byte_index,
                units(g.advance_x),
                units(g.x - pen)
            ));
            pen += g.advance_x;
        }
        eprintln!("OURS {text:?} -> {}", parts.join(" "));
    }
}
