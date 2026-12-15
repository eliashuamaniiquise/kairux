//! Generalized GPOS execution (KTE.3C).
//!
//! Parses selected GPOS lookups into owned, validated plans
//! (KTE.3A `LayoutTable` infrastructure) and applies them
//! to the authoritative shaping stream after GSUB, in
//! LookupList order, sharing the paragraph `ExecState`
//! budget. Positioning adjusts `GlyphItem` advances and
//! placement offsets only — glyphs are never inserted or
//! removed, and composition folds offsets into final
//! positions exactly once (owner-font scale, KMF.5).
//!
//! ValueRecord device/variation offsets are parsed and
//! skipped (their adjustments are not applied — variable
//! fonts are out of scope); Anchor contour-point/device
//! variants use their explicit x/y coordinates.

use std::collections::HashMap;
use std::sync::Arc;

use super::gsub::{ClassCache, ClassPlan, ExecState, GlyphItem};
use super::kerning::Reader;
use super::opentype::{GdefTable, LayoutTable, LookupFlags, coverage_glyphs};

/// Default-on GPOS features (KTE.3C policy).
pub(crate) const ENABLED_GPOS_FEATURES: &[&[u8; 4]] = &[
    b"abvm", b"blwm", b"curs", b"dist", b"kern", b"mark", b"mkmk",
];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ValueRecord {
    pub x_placement: i16,
    pub y_placement: i16,
    pub x_advance: i16,
    pub y_advance: i16,
}

pub(crate) fn value_record_size(format: u16) -> Option<usize> {
    if format & 0xFF00 != 0 {
        return None;
    }
    Some(format.count_ones() as usize * 2)
}

pub(crate) fn read_value_record(
    reader: &Reader<'_>,
    pos: usize,
    format: u16,
) -> Option<ValueRecord> {
    let size = value_record_size(format)?;
    reader.bytes(pos, size)?;
    let mut at = pos;
    let mut take = |bit: u16, reader: &Reader<'_>, at: &mut usize| -> u16 {
        if format & bit != 0 {
            let v = reader.u16(*at).unwrap_or(0);
            *at += 2;
            v
        } else {
            0
        }
    };
    let x_placement = take(0x0001, reader, &mut at) as i16;
    let y_placement = take(0x0002, reader, &mut at) as i16;
    let x_advance = take(0x0004, reader, &mut at) as i16;
    let y_advance = take(0x0008, reader, &mut at) as i16;
    // Device/variation offset fields: present in the record
    // layout, parsed past, adjustments not applied.
    let _ = take(0x0010, reader, &mut at);
    let _ = take(0x0020, reader, &mut at);
    let _ = take(0x0040, reader, &mut at);
    let _ = take(0x0080, reader, &mut at);
    Some(ValueRecord {
        x_placement,
        y_placement,
        x_advance,
        y_advance,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Anchor {
    pub x: i16,
    pub y: i16,
}

pub(crate) fn read_anchor(reader: &Reader<'_>) -> Option<Anchor> {
    match reader.u16(0)? {
        1 => Some(Anchor {
            x: reader.i16(2)?,
            y: reader.i16(4)?,
        }),
        2 => Some(Anchor {
            x: reader.i16(4)?,
            y: reader.i16(6)?,
        }),
        3 => Some(Anchor {
            x: reader.i16(2)?,
            y: reader.i16(4)?,
        }),
        _ => None,
    }
}

fn coverage_vec(sub: &Reader<'_>, offset_at: usize) -> Option<Vec<u16>> {
    let cov = sub.offset16(offset_at)?;
    let glyphs = coverage_glyphs(&cov)?;
    Some(glyphs.iter().map(|g| g.0).collect())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SinglePosSub {
    Shared {
        coverage: Vec<u16>,
        record: ValueRecord,
    },
    PerGlyph {
        coverage: Vec<u16>,
        records: Vec<ValueRecord>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PairValue {
    pub second: u16,
    pub first: ValueRecord,
    pub second_rec: ValueRecord,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PairPosSub {
    pub coverage: Vec<u16>,
    /// Format 1: pair sets per coverage index (sorted by second).
    pub pair_sets: Vec<Vec<PairValue>>,
    /// Format 2: class-based records (row-major).
    pub class_data: Option<PairClassData>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PairClassData {
    pub class1: ClassPlan,
    pub class2: ClassPlan,
    pub count1: u16,
    pub count2: u16,
    pub records: Vec<(ValueRecord, ValueRecord)>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GposKind {
    Single(Vec<SinglePosSub>),
    Pair(Vec<PairPosSub>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GposLookupPlan {
    pub id: u16,
    pub flags: LookupFlags,
    pub mark_filtering_set: Option<u16>,
    pub from_kern: bool,
    pub kind: GposKind,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct GposProgram {
    pub plans: Vec<GposLookupPlan>,
    by_id: HashMap<u16, usize>,
    pub has_kern: bool,
}

impl GposProgram {
    pub(crate) fn is_empty(&self) -> bool {
        self.plans.is_empty()
    }

    pub(crate) fn plan(&self, id: u16) -> Option<&GposLookupPlan> {
        self.by_id.get(&id).map(|&i| &self.plans[i])
    }

    /// Retained heap estimate (same accounting class as
    /// GSUB programs, KTE.3B-H).
    pub(crate) fn retained_bytes(&self) -> usize {
        fn vb<T>(v: &Vec<T>) -> usize {
            std::mem::size_of::<Vec<T>>() + v.capacity() * std::mem::size_of::<T>()
        }
        let mut total = vb(&self.plans) + self.by_id.len() * 48;
        for plan in &self.plans {
            total += std::mem::size_of::<GposLookupPlan>();
            match &plan.kind {
                GposKind::Single(subs) => {
                    for sub in subs {
                        match sub {
                            SinglePosSub::Shared { coverage, .. } => total += vb(coverage),
                            SinglePosSub::PerGlyph { coverage, records } => {
                                total += vb(coverage) + vb(records)
                            }
                        }
                    }
                }
                GposKind::Pair(subs) => {
                    for sub in subs {
                        total += vb(&sub.coverage) + vb(&sub.pair_sets);
                        total += sub.pair_sets.iter().map(vb).sum::<usize>();
                        if let Some(cd) = &sub.class_data {
                            total += vb(&cd.records);
                        }
                    }
                }
            }
        }
        total
    }
}

fn parse_class_plan(reader: &Reader<'_>) -> Option<ClassPlan> {
    match reader.u16(0)? {
        1 => {
            let start = reader.u16(2)?;
            let count = usize::from(reader.u16(4)?);
            let mut classes = Vec::with_capacity(count);
            for i in 0..count {
                classes.push(reader.u16(6 + i * 2)?);
            }
            Some(ClassPlan::Format1 { start, classes })
        }
        2 => {
            let count = usize::from(reader.u16(2)?);
            let mut ranges = Vec::with_capacity(count);
            for i in 0..count {
                let rec = 4 + i * 6;
                let s = reader.u16(rec)?;
                let e = reader.u16(rec + 2)?;
                let c = reader.u16(rec + 4)?;
                if e < s {
                    return None;
                }
                ranges.push((s, e, c));
            }
            Some(ClassPlan::Format2 { ranges })
        }
        _ => None,
    }
}

fn parse_single_subs(subs: &[Reader<'_>]) -> Option<Vec<SinglePosSub>> {
    let mut out = Vec::new();
    for sub in subs {
        let cov = coverage_vec(sub, 2)?;
        out.push(match sub.u16(0)? {
            1 => {
                let format = sub.u16(4)?;
                SinglePosSub::Shared {
                    coverage: cov,
                    record: read_value_record(sub, 6, format)?,
                }
            }
            2 => {
                let format = sub.u16(4)?;
                let count = usize::from(sub.u16(6)?);
                if count != cov.len() {
                    return None;
                }
                let size = value_record_size(format)?;
                let mut records = Vec::with_capacity(count);
                for i in 0..count {
                    records.push(read_value_record(sub, 8 + i * size, format)?);
                }
                SinglePosSub::PerGlyph {
                    coverage: cov,
                    records,
                }
            }
            _ => return None,
        });
    }
    Some(out)
}

fn parse_pair_subs(subs: &[Reader<'_>]) -> Option<Vec<PairPosSub>> {
    let mut out = Vec::new();
    for sub in subs {
        if sub.u16(0)? != 1 && sub.u16(0)? != 2 {
            return None;
        }
        let cov = coverage_vec(sub, 2)?;
        let fmt1 = sub.u16(4)?;
        let fmt2 = sub.u16(6)?;
        let size1 = value_record_size(fmt1)?;
        let size2 = value_record_size(fmt2)?;
        match sub.u16(0)? {
            1 => {
                let set_count = usize::from(sub.u16(8)?);
                if set_count != cov.len() {
                    return None;
                }
                let mut pair_sets = Vec::with_capacity(set_count);
                for i in 0..set_count {
                    let set = sub.offset16(10 + i * 2)?;
                    let count = usize::from(set.u16(0)?);
                    let rec_size = 2 + size1 + size2;
                    set.bytes(2, count.checked_mul(rec_size)?)?;
                    let mut pairs = Vec::with_capacity(count);
                    let mut prev: Option<u16> = None;
                    for j in 0..count {
                        let at = 2 + j * rec_size;
                        let second = set.u16(at)?;
                        if prev.is_some_and(|p| second <= p) {
                            return None; // spec: sorted ascending
                        }
                        prev = Some(second);
                        pairs.push(PairValue {
                            second,
                            first: read_value_record(&set, at + 2, fmt1)?,
                            second_rec: read_value_record(&set, at + 2 + size1, fmt2)?,
                        });
                    }
                    pair_sets.push(pairs);
                }
                out.push(PairPosSub {
                    coverage: cov,
                    pair_sets,
                    class_data: None,
                });
            }
            2 => {
                let c1_reader = sub.offset16(8)?;
                let c2_reader = sub.offset16(10)?;
                let class1 = parse_class_plan(&c1_reader)?;
                let class2 = parse_class_plan(&c2_reader)?;
                let count1 = sub.u16(12)?;
                let count2 = sub.u16(14)?;
                let total = usize::from(count1).checked_mul(usize::from(count2))?;
                let rec_size = size1 + size2;
                let mut records = Vec::with_capacity(total);
                for i in 0..total {
                    let at = 16 + i * rec_size;
                    sub.bytes(at, rec_size)?;
                    records.push((
                        read_value_record(sub, at, fmt1)?,
                        read_value_record(sub, at + size1, fmt2)?,
                    ));
                }
                out.push(PairPosSub {
                    coverage: cov,
                    pair_sets: Vec::new(),
                    class_data: Some(PairClassData {
                        class1,
                        class2,
                        count1,
                        count2,
                        records,
                    }),
                });
            }
            _ => return None,
        }
    }
    Some(out)
}

fn subs_of<'a>(table: &LayoutTable<'a>, id: u16, count: u16) -> Option<Vec<Reader<'a>>> {
    (0..count)
        .map(|s| table.subtable(id, s))
        .collect::<Option<Vec<_>>>()
}

fn plan_for_lookup(
    table: &LayoutTable<'_>,
    id: u16,
    info: &super::opentype::LookupInfo,
    from_kern: bool,
) -> Option<GposLookupPlan> {
    let kind = match info.lookup_type {
        1 => GposKind::Single(parse_single_subs(&subs_of(
            table,
            id,
            info.subtable_count,
        )?)?),
        2 => GposKind::Pair(parse_pair_subs(&subs_of(table, id, info.subtable_count)?)?),
        9 => {
            // Extension: inner type uniform across subtables.
            let first = table.subtable(id, 0)?;
            if first.u16(0)? != 1 {
                return None;
            }
            let inner = first.u16(2)?;
            if inner == 9 || inner == 0 {
                return None;
            }
            let resolved: Vec<Reader<'_>> = (0..info.subtable_count)
                .map(|s| {
                    let raw = table.subtable(id, s)?;
                    LayoutTable::extension_target(&raw, inner)
                })
                .collect::<Option<Vec<_>>>()?;
            match inner {
                1 => GposKind::Single(parse_single_subs(&resolved)?),
                2 => GposKind::Pair(parse_pair_subs(&resolved)?),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(GposLookupPlan {
        id,
        flags: info.flags,
        mark_filtering_set: info.mark_filtering_set,
        from_kern,
        kind,
    })
}

pub(crate) fn build_gpos_program(
    parser: &super::FontParser<'_>,
    script_tag: [u8; 4],
) -> Arc<GposProgram> {
    let empty = Arc::new(GposProgram::default());
    let Ok(data) = parser.table(*b"GPOS") else {
        return empty;
    };
    let Some(table) = LayoutTable::parse(data) else {
        return empty;
    };
    // (lookup id, from_kern)
    let mut wanted: std::collections::BTreeMap<u16, bool> = std::collections::BTreeMap::new();
    let mut add_feature = |idx: u16, tag: [u8; 4]| {
        if ENABLED_GPOS_FEATURES.contains(&&tag)
            && let Some(looks) = table.feature_lookups_at(idx)
        {
            let kern = tag == *b"kern";
            for id in looks {
                let e = wanted.entry(id).or_insert(false);
                *e = *e || kern;
            }
        }
    };
    if let Some(selection) = table.select_script(script_tag, None) {
        let mut indices = selection.feature_indices.clone();
        if let Some(req) = selection.required_feature_index {
            indices.push(req);
        }
        for idx in indices {
            if let Some(tag) = table.feature_tag_at(idx) {
                add_feature(idx, tag);
            }
        }
    } else {
        for tag in ENABLED_GPOS_FEATURES {
            if let Some(looks) = table.all_feature_lookups(tag) {
                let kern = **tag == *b"kern";
                for id in looks {
                    let e = wanted.entry(id).or_insert(false);
                    *e = *e || kern;
                }
            }
        }
    }
    let mut plans = Vec::new();
    let mut by_id = HashMap::new();
    let mut has_kern = false;
    for (id, from_kern) in wanted {
        if let Some(info) = table.lookup(id)
            && let Some(plan) = plan_for_lookup(&table, id, &info, from_kern)
        {
            has_kern |= from_kern;
            by_id.insert(id, plans.len());
            plans.push(plan);
        }
    }
    Arc::new(GposProgram {
        plans,
        by_id,
        has_kern,
    })
}

fn apply_value(item: &mut GlyphItem, rec: &ValueRecord, scale: f32) -> bool {
    let nx = item.x_offset + f32::from(rec.x_placement) * scale;
    let ny = item.y_offset + f32::from(rec.y_placement) * scale;
    let na = item.advance + f32::from(rec.x_advance) * scale;
    let nyy = item.y_advance + f32::from(rec.y_advance) * scale;
    if !(nx.is_finite() && ny.is_finite() && na.is_finite() && nyy.is_finite()) {
        return false;
    }
    item.x_offset = nx;
    item.y_offset = ny;
    item.advance = na;
    item.y_advance = nyy;
    true
}

struct AppliedG {
    next: usize,
}

/// Execute GPOS plans over `seg[lo..hi]` (single run font).
#[allow(clippy::too_many_arguments)] // internal executor; grouping is churn
pub(crate) fn apply_gpos_program(
    seg: &mut Vec<GlyphItem>,
    lo: usize,
    hi: usize,
    program: &GposProgram,
    state: &mut ExecState,
    scale: f32,
    gdef: Option<&GdefTable<'_>>,
    kerning_enabled: bool,
) {
    let mut classes: ClassCache = Vec::new();
    for plan in &program.plans {
        if plan.from_kern && !kerning_enabled {
            continue;
        }
        if state.guard.enter(plan.id).is_err() {
            continue;
        }
        let mut i = lo;
        while i < hi {
            if state.guard.spend(1).is_err() {
                break;
            }
            match apply_at_gpos(seg, lo, hi, i, plan, scale, gdef, &mut classes) {
                Some(ap) => i = ap.next,
                None => i += 1,
            }
        }
        state.guard.leave(plan.id);
        if state.guard.spend(0).is_err() {
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)] // internal executor; grouping is churn
fn apply_at_gpos(
    seg: &mut Vec<GlyphItem>,
    lo: usize,
    hi: usize,
    pos: usize,
    plan: &GposLookupPlan,
    scale: f32,
    gdef: Option<&GdefTable<'_>>,
    classes: &mut ClassCache,
) -> Option<AppliedG> {
    let _ = lo;
    match &plan.kind {
        GposKind::Single(subs) => {
            let gid = seg[pos].id.0;
            for sub in subs {
                let rec = match sub {
                    SinglePosSub::Shared { coverage, record } => {
                        if coverage.binary_search(&gid).is_ok() {
                            Some(*record)
                        } else {
                            None
                        }
                    }
                    SinglePosSub::PerGlyph { coverage, records } => coverage
                        .binary_search(&gid)
                        .ok()
                        .and_then(|idx| records.get(idx).copied()),
                };
                if let Some(rec) = rec {
                    let mut item = seg[pos];
                    if apply_value(&mut item, &rec, scale) {
                        seg[pos] = item;
                        return Some(AppliedG { next: pos + 1 });
                    }
                }
            }
            None
        }
        GposKind::Pair(subs) => {
            let gid = seg[pos].id.0;
            for sub in subs {
                let (first_rec, second_rec, second_idx) = if let Some(cd) = &sub.class_data {
                    if sub.coverage.binary_search(&gid).is_err() {
                        continue;
                    }
                    let second_idx = super::gsub::next_unignored(
                        seg,
                        pos + 1,
                        hi,
                        plan.flags,
                        plan.mark_filtering_set,
                        gdef,
                        classes,
                    )?;
                    let c1 = cd.class1.class_of(gid);
                    let c2 = cd.class2.class_of(seg[second_idx].id.0);
                    if c1 >= cd.count1 || c2 >= cd.count2 {
                        continue;
                    }
                    let rec_idx = usize::from(c1) * usize::from(cd.count2) + usize::from(c2);
                    let Some(&(r1, r2)) = cd.records.get(rec_idx) else {
                        continue;
                    };
                    (r1, r2, second_idx)
                } else {
                    match sub
                        .coverage
                        .binary_search(&gid)
                        .ok()
                        .and_then(|idx| sub.pair_sets.get(idx))
                    {
                        Some(set) if !set.is_empty() => {
                            let second_idx = super::gsub::next_unignored(
                                seg,
                                pos + 1,
                                hi,
                                plan.flags,
                                plan.mark_filtering_set,
                                gdef,
                                classes,
                            )?;
                            let sgid = seg[second_idx].id.0;
                            match set.binary_search_by_key(&sgid, |p| p.second) {
                                Ok(pi) => (set[pi].first, set[pi].second_rec, second_idx),
                                Err(_) => continue,
                            }
                        }
                        _ => continue,
                    }
                };
                let mut first_item = seg[pos];
                let mut second_item = seg[second_idx];
                let ok1 = apply_value(&mut first_item, &first_rec, scale);
                let ok2 = apply_value(&mut second_item, &second_rec, scale);
                if ok1 {
                    seg[pos] = first_item;
                }
                if ok2 {
                    seg[second_idx] = second_item;
                }
                if ok1 || ok2 {
                    // Pair progression: continue at second glyph.
                    return Some(AppliedG { next: second_idx });
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::gsub::tests::{build_gsub, item};
    use super::super::opentype::ExecutionBudget;
    use super::*;

    fn u16s_bytes(vals: &[u16]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn coverage_fmt1(glyphs: &[u16]) -> Vec<u8> {
        let mut v = vec![1u16, glyphs.len() as u16];
        v.extend_from_slice(glyphs);
        u16s_bytes(&v)
    }

    fn record_bytes(format: u16, values: &[i16]) -> Vec<u8> {
        assert_eq!(values.len(), format.count_ones() as usize);
        u16s_bytes(&values.iter().map(|&v| v as u16).collect::<Vec<_>>())
    }

    fn single_shared(glyphs: &[u16], format: u16, values: &[i16]) -> Vec<u8> {
        let rec = record_bytes(format, values);
        let cov_off = (6 + rec.len()) as u16;
        let mut v = u16s_bytes(&[1, cov_off, format]);
        v.extend(rec);
        v.extend(coverage_fmt1(glyphs));
        v
    }

    fn single_per_glyph(glyphs: &[u16], format: u16, records: &[Vec<i16>]) -> Vec<u8> {
        let rec_size = format.count_ones() as usize * 2;
        let cov_off = (8 + records.len() * rec_size) as u16;
        let mut v = u16s_bytes(&[2, cov_off, format, glyphs.len() as u16]);
        for r in records {
            v.extend(record_bytes(format, r));
        }
        v.extend(coverage_fmt1(glyphs));
        v
    }

    fn class_def_fmt2(ranges: &[(u16, u16, u16)]) -> Vec<u8> {
        let mut v = vec![2u16, ranges.len() as u16];
        for &(s, e, c) in ranges {
            v.extend([s, e, c]);
        }
        u16s_bytes(&v)
    }

    fn pair_fmt1(
        firsts: &[u16],
        sets: &[Vec<(u16, Vec<i16>, Vec<i16>)>],
        fmt1: u16,
        fmt2: u16,
    ) -> Vec<u8> {
        // header(10) + setOffsets(2*n) | coverage | pairSets
        let header_len = 10 + firsts.len() * 2;
        let cov = coverage_fmt1(firsts);
        let mut v: Vec<u8> = u16s_bytes(&[1, header_len as u16, fmt1, fmt2, firsts.len() as u16]);
        let mut cur = header_len + cov.len();
        let mut body: Vec<u8> = Vec::new();
        for set in sets {
            v.extend((cur as u16).to_be_bytes());
            let mut sb = vec![set.len() as u16];
            for &(second, ref v1, ref v2) in set {
                let mut rec = vec![second];
                rec.extend(v1.iter().map(|&x| x as u16));
                rec.extend(v2.iter().map(|&x| x as u16));
                sb.extend(rec);
            }
            let bytes = u16s_bytes(&sb);
            cur += bytes.len();
            body.extend(bytes);
        }
        v.extend(cov);
        v.extend(body);
        v
    }

    fn pair_fmt2(
        coverage: &[u16],
        c1: &[(u16, u16, u16)],
        c2: &[(u16, u16, u16)],
        count1: u16,
        count2: u16,
        records: &[Vec<i16>],
        fmt1: u16,
        fmt2: u16,
    ) -> Vec<u8> {
        // header(16): fmt, covOff, c1Off, c2Off, count1, count2
        let rec_size = (fmt1.count_ones() + fmt2.count_ones()) as usize * 2;
        let header_len = 16 + records.len() * rec_size;
        let cov = coverage_fmt1(coverage);
        let cd1 = class_def_fmt2(c1);
        let cd2 = class_def_fmt2(c2);
        let cov_off = header_len as u16;
        let c1_off = (header_len + cov.len()) as u16;
        let c2_off = (header_len + cov.len() + cd1.len()) as u16;
        let mut v = u16s_bytes(&[2, cov_off, fmt1, fmt2, c1_off, c2_off, count1, count2]);
        for rec in records {
            v.extend(record_bytes(fmt1, &rec[..fmt1.count_ones() as usize]));
            v.extend(record_bytes(fmt2, &rec[fmt1.count_ones() as usize..]));
        }
        v.extend(cov);
        v.extend(cd1);
        v.extend(cd2);
        v
    }

    fn program_for(data: &[u8]) -> GposProgram {
        let table = LayoutTable::parse(data).unwrap();
        let mut program = GposProgram::default();
        for id in table.all_feature_lookups(b"test").unwrap() {
            let info = table.lookup(id).unwrap();
            let plan = plan_for_lookup(&table, id, &info, false).unwrap();
            program.by_id.insert(id, program.plans.len());
            program.plans.push(plan);
        }
        program
    }

    fn exec(seg: &mut Vec<GlyphItem>, program: &GposProgram, scale: f32) -> ExecState {
        let mut state = ExecState::new(ExecutionBudget::default(), seg.len());
        state.reset_paragraph(seg);
        apply_gpos_program(seg, 0, seg.len(), program, &mut state, scale, None, true);
        state
    }

    #[test]
    fn single_shared_adjusts_placement_and_advance() {
        // format xPlacement|xAdvance (0x0005): xPla=5, xAdv=20.
        let data = build_gsub(&[(1, 0, single_shared(&[10], 0x0005, &[5, 20]))]);
        let program = program_for(&data);
        let mut seg = vec![item(10, 0), item(11, 1)];
        seg[0].advance = 100.0;
        exec(&mut seg, &program, 2.0);
        assert_eq!(seg[0].x_offset, 10.0);
        assert_eq!(seg[0].advance, 140.0);
        assert_eq!(seg[1].x_offset, 0.0);
    }

    #[test]
    fn single_per_glyph_and_device_skip() {
        // fmt2 with xAdvance|yAdvance|xAdvDevice (0x004C):
        // record = [xAdv, yAdv, deviceOff ignored].
        let data = build_gsub(&[(
            1,
            0,
            single_per_glyph(&[10, 11], 0x004C, &[vec![7, 3, 999], vec![-2, 0, 888]]),
        )]);
        let program = program_for(&data);
        let mut seg = vec![item(10, 0), item(11, 1)];
        for it in &mut seg {
            it.advance = 50.0;
        }
        exec(&mut seg, &program, 1.0);
        assert_eq!(seg[0].advance, 57.0);
        assert_eq!(seg[0].y_advance, 3.0);
        assert_eq!(seg[1].advance, 48.0);
    }

    #[test]
    fn pair_fmt1_applies_both_records() {
        // Pair (10,11): v1 xAdvance=-100, v2 xPlacement=4.
        let data = build_gsub(&[(
            2,
            0,
            pair_fmt1(&[10], &[vec![(11, vec![-100], vec![4])]], 0x0004, 0x0001),
        )]);
        let program = program_for(&data);
        let mut seg = vec![item(10, 0), item(11, 1), item(10, 2)];
        for it in &mut seg {
            it.advance = 200.0;
        }
        exec(&mut seg, &program, 0.5);
        assert_eq!(seg[0].advance, 150.0);
        assert_eq!(seg[1].x_offset, 2.0);
        assert_eq!(seg[2].advance, 200.0);
    }

    #[test]
    fn pair_fmt2_class_records() {
        // classes: 10->1, 11->2 ; record[1][2] xAdvance=-40.
        let mut records: Vec<Vec<i16>> = vec![vec![0, 0]; 9];
        records[1 * 3 + 2] = vec![-40, 0];
        let data = build_gsub(&[(
            2,
            0,
            pair_fmt2(
                &[10],
                &[(10, 10, 1)],
                &[(11, 11, 2)],
                3,
                3,
                &records,
                0x0004,
                0x0004,
            ),
        )]);
        let program = program_for(&data);
        let mut seg = vec![item(10, 0), item(11, 1)];
        for it in &mut seg {
            it.advance = 100.0;
        }
        exec(&mut seg, &program, 1.0);
        assert_eq!(seg[0].advance, 60.0);
    }

    #[test]
    fn extension_pair_dispatches() {
        let inner = pair_fmt1(&[10], &[vec![(11, vec![-30], vec![])]], 0x0004, 0x0000);
        let mut ext: Vec<u8> = Vec::new();
        ext.extend(1u16.to_be_bytes());
        ext.extend(2u16.to_be_bytes());
        ext.extend(8u32.to_be_bytes());
        ext.extend(inner);
        let data = build_gsub(&[(9, 0, ext)]);
        let program = program_for(&data);
        assert!(matches!(program.plans[0].kind, GposKind::Pair(_)));
        let mut seg = vec![item(10, 0), item(11, 1)];
        for it in &mut seg {
            it.advance = 100.0;
        }
        exec(&mut seg, &program, 1.0);
        assert_eq!(seg[0].advance, 70.0);
    }

    #[test]
    fn malformed_value_format_rejected() {
        // Reserved bits set in ValueFormat -> lookup dropped.
        // (Built raw: record_bytes would assert on popcount.)
        let mut sub = u16s_bytes(&[1, 10, 0xFF05, 5, 20]);
        sub.extend(coverage_fmt1(&[10]));
        let data = build_gsub(&[(1, 0, sub)]);
        let table = LayoutTable::parse(&data).unwrap();
        let info = table.lookup(0).unwrap();
        assert!(plan_for_lookup(&table, 0, &info, false).is_none());
    }
}
