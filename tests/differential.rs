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
