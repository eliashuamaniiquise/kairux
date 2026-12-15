//! Script itemization (KTE.2 foundation).
//!
//! Splits logical-order text into maximal spans of equal
//! *resolved* Unicode Script, aligned to extended grapheme
//! clusters ( never splits a cluster ). This is property
//! classification only: it does not derive text direction,
//! bidi levels, joining, or shaping, and it does not select
//! fonts (a font may serve several scripts; font fallback
//! remains the FontManager's per-character resolution).
//!
//! Resolution policy (deterministic):
//! - A cluster's base script is the `Script` of its first
//!   scalar (combining sequences keep their base's script).
//! - `Inherited` and `Unknown` clusters adopt the nearest
//!   preceding strong script (not Common/Inherited/Unknown),
//!   else the nearest following strong script, else stay
//!   unresolved (`Inherited`/`Unknown` preserved).
//! - `Common` clusters adopt a strong script only when
//!   both neighbours agree, when `Script_Extensions`
//!   contains exactly one neighbour, or at a text edge
//!   with a single neighbour; otherwise they stay `Common`
//!   (ambiguity is preserved, never guessed).
//! - When `Script_Extensions` of a non-strong cluster
//!   contains both neighbours (e.g. U+30FC between
//!   Hiragana and Katakana), the preceding script wins.
//! - `Script` is never treated as a writing direction.

use std::ops::Range;

#[cfg(test)]
use super::unicode::grapheme_boundaries;
use super::unicode_props::{ScriptId, script, script_by_name, script_extensions};

/// A maximal logical-order span of equal resolved script.
/// Byte ranges are grapheme-aligned UTF-8 spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptRun {
    pub byte_range: Range<usize>,
    pub script: ScriptId,
}

/// Itemize `text` into resolved-script runs in logical order.
/// Test convenience entry; production layout reuses its
/// precomputed grapheme boundaries via the `_with_bounds` form.
#[cfg(test)]
pub(crate) fn itemize_scripts(text: &str) -> Vec<ScriptRun> {
    let bounds = grapheme_boundaries(text);
    itemize_scripts_with_bounds(text, &bounds)
}

/// Same as `itemize_scripts` reusing precomputed grapheme
/// boundaries (layout already computes them).
fn special_scripts() -> (ScriptId, ScriptId, ScriptId, Option<ScriptId>) {
    static COMMON: std::sync::OnceLock<ScriptId> = std::sync::OnceLock::new();
    static INHERITED: std::sync::OnceLock<ScriptId> = std::sync::OnceLock::new();
    static UNKNOWN: std::sync::OnceLock<ScriptId> = std::sync::OnceLock::new();
    static LATIN: std::sync::OnceLock<Option<ScriptId>> = std::sync::OnceLock::new();
    (
        *COMMON.get_or_init(|| script_by_name("Common").unwrap_or(ScriptId(0))),
        *INHERITED.get_or_init(|| script_by_name("Inherited").unwrap_or(ScriptId(0))),
        *UNKNOWN.get_or_init(|| script_by_name("Unknown").unwrap_or(ScriptId(0))),
        *LATIN.get_or_init(|| script_by_name("Latin")),
    )
}

pub(crate) fn itemize_scripts_with_bounds(text: &str, bounds: &[usize]) -> Vec<ScriptRun> {
    if bounds.len() < 2 {
        return Vec::new();
    }
    let (common, inherited, unknown, latin) = special_scripts();
    // ASCII fast path: letters are Latin and every other ASCII
    // scalar is Common, so ASCII text resolves to one Latin
    // run when it contains a letter, else one Common run.
    if text.is_ascii() {
        let script = if text.bytes().any(|b| b.is_ascii_alphabetic()) {
            match latin {
                Some(latin) => latin,
                None => return itemize_general(text, bounds, common, inherited, unknown, latin),
            }
        } else {
            common
        };
        return vec![ScriptRun {
            byte_range: 0..text.len(),
            script,
        }];
    }
    itemize_general(text, bounds, common, inherited, unknown, latin)
}

fn itemize_general(
    text: &str,
    bounds: &[usize],
    common: ScriptId,
    inherited: ScriptId,
    unknown: ScriptId,
    latin: Option<ScriptId>,
) -> Vec<ScriptRun> {
    let is_strong = |id: ScriptId| id != common && id != inherited && id != unknown;

    let cluster_count = bounds.len() - 1;
    let mut base: Vec<(ScriptId, char)> = Vec::with_capacity(cluster_count);
    for w in bounds.windows(2) {
        let cluster = &text[w[0]..w[1]];
        let first = cluster.chars().next().unwrap_or('\0');
        // ASCII fast path: letters are Latin, everything else
        // ASCII is Common in UCD 15.0.0 (avoids table searches
        // on the dominant workload; SCX still consulted below
        // for Common clusters).
        let id = if first.is_ascii_alphabetic() {
            latin.unwrap_or_else(|| script(first))
        } else if first.is_ascii() {
            common
        } else {
            script(first)
        };
        base.push((id, first));
    }

    // Nearest strong neighbour (by base script) on each side.
    let mut prev_strong: Vec<Option<ScriptId>> = vec![None; cluster_count];
    let mut last: Option<ScriptId> = None;
    for (i, &(id, _)) in base.iter().enumerate() {
        prev_strong[i] = last;
        if is_strong(id) {
            last = Some(id);
        }
    }
    let mut next_strong: Vec<Option<ScriptId>> = vec![None; cluster_count];
    let mut next: Option<ScriptId> = None;
    for i in (0..cluster_count).rev() {
        next_strong[i] = next;
        if is_strong(base[i].0) {
            next = Some(base[i].0);
        }
    }

    let mut resolved: Vec<ScriptId> = Vec::with_capacity(cluster_count);
    for i in 0..cluster_count {
        let (id, first) = base[i];
        if is_strong(id) {
            resolved.push(id);
            continue;
        }
        let prev = prev_strong[i];
        let next = next_strong[i];
        let ext = script_extensions(first);
        let in_ext = |cand: Option<ScriptId>| match cand {
            Some(c) => (0..ext.len()).any(|j| ext.get(j) == Some(c)),
            None => false,
        };
        let pick = if id == inherited || id == unknown {
            // Inherited/Unknown attach to context; SCX can
            // disambiguate between differing neighbours.
            match (prev, next) {
                (Some(p), Some(n)) if p != n && in_ext(Some(p)) && !in_ext(Some(n)) => Some(p),
                (Some(p), Some(n)) if p != n && in_ext(Some(n)) && !in_ext(Some(p)) => Some(n),
                _ => prev.or(next),
            }
        } else {
            // Common: adopt only on agreement, SCX match, or edge.
            match (prev, next) {
                (Some(p), Some(n)) if p == n => Some(p),
                (Some(p), Some(n)) if in_ext(Some(p)) != in_ext(Some(n)) => {
                    if in_ext(Some(p)) {
                        Some(p)
                    } else {
                        Some(n)
                    }
                }
                (Some(p), Some(n)) if in_ext(Some(p)) && in_ext(Some(n)) => {
                    // SCX spans both neighbours: preceding wins.
                    Some(p)
                }
                (Some(p), Some(n)) => {
                    let _ = (p, n);
                    None
                }
                (Some(p), None) => Some(p),
                (None, Some(n)) => Some(n),
                (None, None) => None,
            }
        };
        resolved.push(pick.unwrap_or(id));
    }

    let mut runs: Vec<ScriptRun> = Vec::new();
    for i in 0..cluster_count {
        let range = bounds[i]..bounds[i + 1];
        match runs.last_mut() {
            Some(last) if last.script == resolved[i] => {
                last.byte_range.end = range.end;
            }
            _ => runs.push(ScriptRun {
                byte_range: range,
                script: resolved[i],
            }),
        }
    }
    runs
}

/// Resolved script at a byte offset (first run containing it).
pub(crate) fn script_at(runs: &[ScriptRun], byte_index: usize) -> Option<ScriptId> {
    let idx = runs.partition_point(|r| r.byte_range.start <= byte_index);
    if idx == 0 {
        return None;
    }
    let run = &runs[idx - 1];
    if byte_index < run.byte_range.end {
        Some(run.script)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(id: ScriptId) -> &'static str {
        id.name()
    }

    fn spans(text: &str) -> Vec<(usize, usize, &'static str)> {
        itemize_scripts(text)
            .iter()
            .map(|r| (r.byte_range.start, r.byte_range.end, name(r.script)))
            .collect()
    }

    #[test]
    fn latin_only_single_run() {
        assert_eq!(spans("Hello"), vec![(0, 5, "Latin")]);
    }

    #[test]
    fn mixed_latin_greek_splits() {
        let v = spans("A\u{3A9}");
        assert_eq!(v, vec![(0, 1, "Latin"), (1, 3, "Greek")]);
    }

    #[test]
    fn combining_cluster_keeps_base_script() {
        // e + combining acute: one cluster, Latin.
        assert_eq!(spans("e\u{301}x"), vec![(0, 4, "Latin")]);
    }

    #[test]
    fn common_between_different_scripts_stays_common() {
        // Space between Latin and Greek: neighbours differ.
        let v = spans("A \u{3A9}");
        assert_eq!(v, vec![(0, 1, "Latin"), (1, 2, "Common"), (2, 4, "Greek")]);
    }

    #[test]
    fn common_between_same_scripts_joins() {
        assert_eq!(spans("A B"), vec![(0, 3, "Latin")]);
        assert_eq!(spans("abc123"), vec![(0, 6, "Latin")]);
    }

    #[test]
    fn leading_common_adopts_following() {
        assert_eq!(spans(" A"), vec![(0, 2, "Latin")]);
    }

    #[test]
    fn pure_punctuation_stays_common() {
        assert_eq!(spans("?!"), vec![(0, 2, "Common")]);
    }

    #[test]
    fn orphan_combining_mark_adopts_following() {
        assert_eq!(spans("\u{301}A"), vec![(0, 3, "Latin")]);
    }

    #[test]
    fn hebrew_and_arabic_scripts_classified() {
        let v = spans("\u{5D0}\u{627}");
        assert_eq!(v, vec![(0, 2, "Hebrew"), (2, 4, "Arabic")]);
    }

    #[test]
    fn emoji_cluster_not_split() {
        // Family ZWJ sequence is one grapheme cluster between
        // differing scripts: it stays one Common run, unsplit.
        let text = "A\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{3A9}";
        let runs = spans(text);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].2, "Latin");
        assert_eq!(runs[1].2, "Common");
        assert_eq!(runs[1].0, 1);
        assert_eq!(runs[1].1, text.len() - 2);
        assert_eq!(runs[2].2, "Greek");
    }

    #[test]
    fn script_extensions_tie_breaks_to_preceding() {
        // U+30FC (Hiragana+Katakana extensions) between
        // Hiragana and Katakana: preceding wins per policy.
        let text = "\u{3042}\u{30FC}\u{30A2}";
        let v = spans(text);
        assert_eq!(v[0].2, "Hiragana");
        assert_eq!(v[1].2, "Katakana");
    }

    #[test]
    fn empty_and_unassigned() {
        assert!(spans("").is_empty());
        // Unassigned in Greek block: Unknown adopts following/preceding.
        let v = spans("A\u{378}");
        assert_eq!(v, vec![(0, 3, "Latin")]);
    }

    #[test]
    fn devanagari_and_cjk() {
        let v = spans("\u{905}\u{4E2D}");
        assert_eq!(v, vec![(0, 3, "Devanagari"), (3, 6, "Han")]);
    }
}
