//! GSUB ligature shaping subset (M06.5, TYP-02 partial).
//!
//! Parses the `liga` feature's ligature-substitution lookups
//! (GSUB lookup type 4, format 1) from a font and exposes
//! longest-match substitution over shaped glyph ids. This is
//! deliberately a subset: single/contextual substitutions,
//! mark attachment, Indic/Arabic joining forms and GPOS mark
//! positioning are not implemented — glyphs without ligature
//! coverage keep their 1:1 mapping, so text still renders
//! (with `.notdef` only for unmapped code points, per the
//! fallback policy in `layout`).

use std::collections::HashMap;

use super::kerning::Reader;
use super::{FontParser, GlyphId};

/// Ligature rules keyed by first glyph id: each entry is a
/// full glyph sequence (first glyph included) and the glyph
/// it collapses to, longest first.
#[derive(Debug, Default, Clone)]
pub(crate) struct LigatureSet {
    rules: HashMap<GlyphId, Vec<(Vec<GlyphId>, GlyphId)>>,
}

impl LigatureSet {
    /// Parses GSUB `liga` lookups from `parser`. A missing or
    /// malformed GSUB yields an empty set (graceful degradation
    /// to 1:1 mapping), never an error.
    pub(crate) fn parse(parser: &FontParser<'_>) -> Self {
        let Ok(data) = parser.table(*b"GSUB") else {
            return Self::default();
        };
        Self::parse_gsub(data).unwrap_or_default()
    }

    fn parse_gsub(data: &[u8]) -> Option<Self> {
        let reader = Reader::new(data);
        if reader.u16(0)? != 1 {
            return None;
        }
        let features = reader.offset16(6)?;
        let lookups = reader.offset16(8)?;
        let feature_count = usize::from(features.u16(0)?);
        let mut selected = std::collections::BTreeSet::new();
        for index in 0..feature_count {
            let position = 2 + index * 6;
            if features.bytes(position, 4)? != b"liga" {
                continue;
            }
            let feature = features.offset16(position + 4)?;
            let lookup_count = usize::from(feature.u16(2)?);
            for lookup in 0..lookup_count {
                selected.insert(feature.u16(4 + lookup * 2)?);
            }
        }
        if selected.is_empty() {
            return Some(Self::default());
        }
        let lookup_count = usize::from(lookups.u16(0)?);
        let mut rules: HashMap<GlyphId, Vec<(Vec<GlyphId>, GlyphId)>> = HashMap::new();
        for id in selected {
            if usize::from(id) >= lookup_count {
                return None;
            }
            let lookup = lookups.offset16(2 + usize::from(id) * 2)?;
            if lookup.u16(0)? != 4 {
                continue;
            }
            let subtable_count = usize::from(lookup.u16(4)?);
            for sub in 0..subtable_count {
                let subtable = lookup.offset16(6 + sub * 2)?;
                if subtable.u16(0)? != 1 {
                    continue;
                }
                let coverage = subtable.offset16(2)?;
                let covered = coverage_glyphs(&coverage)?;
                let set_count = usize::from(subtable.u16(4)?);
                for (coverage_index, first) in covered.iter().enumerate() {
                    let set = subtable.offset16(6 + coverage_index * 2)?;
                    let lig_count = usize::from(set.u16(0)?);
                    if lig_count == 0 {
                        continue;
                    }
                    let mut entries: Vec<(Vec<GlyphId>, GlyphId)> = Vec::new();
                    for lig in 0..lig_count {
                        let record = 2 + lig * 4;
                        let lig_glyph = GlyphId(set.u16(record)?);
                        let components = usize::from(set.u16(record + 2)?);
                        if components == 0 {
                            return None;
                        }
                        let mut sequence = vec![*first];
                        for component in 0..components - 1 {
                            sequence.push(GlyphId(set.u16(record + 4 + component * 2)?));
                        }
                        entries.push((sequence, lig_glyph));
                    }
                    entries.sort_by_key(|(seq, _)| std::cmp::Reverse(seq.len()));
                    rules.entry(*first).or_default().extend(entries);
                }
                let _ = set_count;
            }
        }
        for entries in rules.values_mut() {
            entries.sort_by_key(|(seq, _)| std::cmp::Reverse(seq.len()));
        }
        Some(Self { rules })
    }

    /// Longest ligature starting at `glyphs[0]`, as
    /// `(consumed glyph count, ligature glyph)`.
    pub(crate) fn match_at(&self, glyphs: &[GlyphId]) -> Option<(usize, GlyphId)> {
        let first = glyphs.first()?;
        let entries = self.rules.get(first)?;
        for (sequence, ligature) in entries {
            if sequence.len() > 1 && glyphs.starts_with(sequence) {
                return Some((sequence.len(), *ligature));
            }
        }
        None
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// Coverage table (formats 1 and 2) to glyph ids in coverage
/// order, as ligature set indices require.
fn coverage_glyphs(coverage: &Reader<'_>) -> Option<Vec<GlyphId>> {
    match coverage.u16(0)? {
        1 => {
            let count = usize::from(coverage.u16(2)?);
            let mut glyphs = Vec::with_capacity(count);
            for index in 0..count {
                glyphs.push(GlyphId(coverage.u16(4 + index * 2)?));
            }
            Some(glyphs)
        }
        2 => {
            // H-04 bounds: records must be ascending and
            // non-overlapping (as the OpenType spec requires),
            // each record's coverageIndex must equal the
            // running glyph count (the sequential index GSUB
            // consumers rely on), and the aggregate expansion
            // is capped at the u16 glyph space. Without these,
            // a tiny malformed table could expand overlapping
            // ranges into unbounded memory/process work.
            const MAX_COVERAGE_GLYPHS: usize = 65536;
            let count = usize::from(coverage.u16(2)?);
            let mut glyphs: Vec<GlyphId> = Vec::new();
            let mut prev_end: Option<u16> = None;
            for index in 0..count {
                let record = 4 + index * 6;
                let start = coverage.u16(record)?;
                let end = coverage.u16(record + 2)?;
                let coverage_index = usize::from(coverage.u16(record + 4)?);
                if end < start {
                    return None;
                }
                if prev_end.is_some_and(|prev| start <= prev) {
                    return None;
                }
                if coverage_index != glyphs.len() {
                    return None;
                }
                let range_len = usize::from(end) - usize::from(start) + 1;
                if glyphs.len() + range_len > MAX_COVERAGE_GLYPHS {
                    return None;
                }
                glyphs.reserve(range_len);
                for glyph in start..=end {
                    glyphs.push(GlyphId(glyph));
                }
                prev_end = Some(end);
            }
            Some(glyphs)
        }
        _ => None,
    }
}

#[cfg(test)]
mod coverage_tests {
    use super::*;

    fn format2(ranges: &[(u16, u16, u16)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&2u16.to_be_bytes());
        bytes.extend_from_slice(&(ranges.len() as u16).to_be_bytes());
        for &(start, end, index) in ranges {
            bytes.extend_from_slice(&start.to_be_bytes());
            bytes.extend_from_slice(&end.to_be_bytes());
            bytes.extend_from_slice(&index.to_be_bytes());
        }
        bytes
    }

    fn glyphs_of(ranges: &[(u16, u16, u16)]) -> Option<Vec<u16>> {
        let bytes = format2(ranges);
        coverage_glyphs(&Reader::new(&bytes)).map(|v| v.iter().map(|g| g.0).collect())
    }

    #[test]
    fn valid_ranges_expand_in_coverage_order() {
        assert_eq!(
            glyphs_of(&[(0, 2, 0), (5, 6, 3), (10, 10, 5)]),
            Some(vec![0, 1, 2, 5, 6, 10])
        );
        // Adjacent (touching but not overlapping) is valid.
        assert_eq!(
            glyphs_of(&[(0, 2, 0), (3, 4, 3)]),
            Some(vec![0, 1, 2, 3, 4])
        );
        // Empty coverage is valid.
        assert_eq!(glyphs_of(&[]), Some(Vec::new()));
    }

    #[test]
    fn reversed_range_is_rejected() {
        assert_eq!(glyphs_of(&[(5, 2, 0)]), None);
    }

    #[test]
    fn overlapping_ranges_are_rejected() {
        // Pathological expansion vector: repeated full-space
        // ranges in a tiny table must not expand repeatedly.
        assert_eq!(glyphs_of(&[(0, 65535, 0), (0, 65535, 0)]), None);
        assert_eq!(glyphs_of(&[(0, 10, 0), (5, 20, 11)]), None);
        // Touching at a boundary glyph overlaps.
        assert_eq!(glyphs_of(&[(0, 10, 0), (10, 20, 11)]), None);
    }

    #[test]
    fn unsorted_ranges_are_rejected() {
        assert_eq!(glyphs_of(&[(10, 20, 0), (0, 5, 11)]), None);
    }

    #[test]
    fn inconsistent_coverage_index_is_rejected() {
        assert_eq!(glyphs_of(&[(0, 2, 1)]), None);
        assert_eq!(glyphs_of(&[(0, 2, 0), (5, 6, 4)]), None);
    }

    #[test]
    fn truncated_records_are_rejected() {
        let mut bytes = format2(&[(0, 2, 0), (5, 6, 3)]);
        bytes.truncate(bytes.len() - 3);
        assert_eq!(coverage_glyphs(&Reader::new(&bytes)), None);
    }
}
