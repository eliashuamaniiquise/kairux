//! Unicode 15.0.0 Bidirectional Algorithm (UAX #9, KTE.4):
//! paragraph direction (P1-P3), explicit levels (X1-X10),
//! weak resolution (W1-W7), bracket pairing (BD16/N0),
//! neutral and implicit resolution (N1/N2, I1/I2), and
//! line reordering (L1/L2). Bidi_Class and bracket data
//! come from the existing KTE.1 property authority
//! (`unicode_props`); no duplicate classification tables.
//!
//! Input is always the original logical source scalars;
//! output is one resolved level per scalar (`Removed` for
//! X9 formatting characters), preserving source indices.

use super::normalize;
use super::unicode_props::{BidiClass, BracketType, bidi_class, bidi_paired_bracket};

/// Maximum explicit embedding depth (UAX #9 BD7).
pub(crate) const MAX_DEPTH: u8 = 125;

/// Paragraph direction selection (P2/P3 when `Auto`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ParagraphDirection {
    #[default]
    Auto,
    Ltr,
    Rtl,
}

impl ParagraphDirection {
    /// Fixed paragraph level when explicit, else `None`.
    pub(crate) fn fixed_level(self) -> Option<u8> {
        match self {
            ParagraphDirection::Auto => None,
            ParagraphDirection::Ltr => Some(0),
            ParagraphDirection::Rtl => Some(1),
        }
    }
}

/// Resolved level for one scalar; `Removed` marks X9
/// formatting characters (embeddings, overrides, PDF, BN).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolvedLevel {
    Level(u8),
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Override {
    Neutral,
    Ltr,
    Rtl,
}

#[derive(Clone, Copy)]
struct Scope {
    level: u8,
    override_status: Override,
    isolate: bool,
}

struct Unit {
    orig: BidiClass,
    cur: BidiClass,
    /// Explicit level before I-rules; `None` when removed.
    level: Option<u8>,
}

fn is_isolate_initiator(class: BidiClass) -> bool {
    matches!(class, BidiClass::LRI | BidiClass::RLI | BidiClass::FSI)
}

/// Matching PDIs by stack pass (BD9 semantics, linear):
/// returns (initiator -> PDI, PDI -> initiator) maps.
fn matching_pdis(classes: &[BidiClass]) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let mut forward = vec![None; classes.len()];
    let mut reverse = vec![None; classes.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, &class) in classes.iter().enumerate() {
        if is_isolate_initiator(class) {
            stack.push(i);
        } else if class == BidiClass::PDI
            && let Some(open) = stack.pop()
        {
            forward[open] = Some(i);
            reverse[i] = Some(open);
        }
    }
    (forward, reverse)
}

/// P2/P3 first-strong paragraph level over a range,
/// skipping isolate contents (BD9 matches).
fn first_strong_level(
    classes: &[BidiClass],
    matches: &[Option<usize>],
    range_start: usize,
    range_end: usize,
) -> u8 {
    let mut i = range_start;
    while i < range_end {
        match classes[i] {
            BidiClass::L => return 0,
            BidiClass::R | BidiClass::AL => return 1,
            c if is_isolate_initiator(c) => {
                i = matches[i].map(|m| m + 1).unwrap_or(range_end);
            }
            _ => i += 1,
        }
    }
    0
}

/// Least level strictly greater than `level` with the
/// requested parity (X2-X5 computations).
fn least_greater(level: u8, odd: bool) -> u8 {
    let next = level.saturating_add(1);
    if odd {
        if next.is_multiple_of(2) {
            next + 1
        } else {
            next
        }
    } else if !next.is_multiple_of(2) {
        next + 1
    } else {
        next
    }
}

/// Resolve one paragraph (no interior B split needed; a
/// trailing B is kept and assigned the paragraph level).
fn resolve_paragraph(
    chars: &[char],
    classes: &[BidiClass],
    direction: ParagraphDirection,
) -> (u8, Vec<ResolvedLevel>) {
    let n = classes.len();
    let (matches, reverse_matches) = matching_pdis(classes);
    let para_level = direction
        .fixed_level()
        .unwrap_or_else(|| first_strong_level(classes, &matches, 0, n));

    let mut units: Vec<Unit> = Vec::with_capacity(n);
    let mut stack: Vec<Scope> = vec![Scope {
        level: para_level,
        override_status: Override::Neutral,
        isolate: false,
    }];
    let mut overflow_isolate: u32 = 0;
    let mut overflow_embedding: u32 = 0;
    let mut valid_isolate: u32 = 0;

    for i in 0..n {
        let orig = classes[i];
        let mut cur = orig;
        let mut level: Option<u8> = None;
        match orig {
            BidiClass::RLE | BidiClass::LRE | BidiClass::RLO | BidiClass::LRO => {
                // X2-X5: embeddings and overrides.
                let odd = matches!(orig, BidiClass::RLE | BidiClass::RLO);
                let new_level = least_greater(stack.last().expect("base scope").level, odd);
                let valid =
                    new_level <= MAX_DEPTH && overflow_isolate == 0 && overflow_embedding == 0;
                if valid {
                    let override_status = match orig {
                        BidiClass::RLO => Override::Rtl,
                        BidiClass::LRO => Override::Ltr,
                        _ => Override::Neutral,
                    };
                    stack.push(Scope {
                        level: new_level,
                        override_status,
                        isolate: false,
                    });
                } else if overflow_isolate == 0 {
                    overflow_embedding += 1;
                }
            }
            BidiClass::LRI | BidiClass::RLI | BidiClass::FSI => {
                // X5a/X5b/X5c: isolates.
                let top = *stack.last().expect("base scope");
                level = Some(top.level);
                if top.override_status != Override::Neutral {
                    cur = if top.override_status == Override::Ltr {
                        BidiClass::L
                    } else {
                        BidiClass::R
                    };
                }
                let rtl = match orig {
                    BidiClass::RLI => true,
                    BidiClass::LRI => false,
                    _ => {
                        // FSI: P2/P3 over its contents (X5c).
                        let end = matches[i].unwrap_or(n);
                        first_strong_level(classes, &matches, i + 1, end) == 1
                    }
                };
                let new_level = least_greater(top.level, rtl);
                let valid =
                    new_level <= MAX_DEPTH && overflow_isolate == 0 && overflow_embedding == 0;
                if valid {
                    valid_isolate += 1;
                    stack.push(Scope {
                        level: new_level,
                        override_status: Override::Neutral,
                        isolate: true,
                    });
                } else {
                    overflow_isolate += 1;
                }
            }
            BidiClass::PDI => {
                // X6a.
                if overflow_isolate > 0 {
                    overflow_isolate -= 1;
                } else if valid_isolate > 0 {
                    overflow_embedding = 0;
                    while !stack.last().expect("base scope").isolate {
                        stack.pop();
                    }
                    stack.pop();
                    valid_isolate -= 1;
                }
                let top = *stack.last().expect("base scope");
                level = Some(top.level);
                if top.override_status != Override::Neutral {
                    cur = if top.override_status == Override::Ltr {
                        BidiClass::L
                    } else {
                        BidiClass::R
                    };
                }
            }
            BidiClass::PDF => {
                // X7.
                if overflow_isolate > 0 {
                    // Within an overflow isolate: ignored.
                } else if overflow_embedding > 0 {
                    overflow_embedding -= 1;
                } else if !stack.last().expect("base scope").isolate && stack.len() >= 2 {
                    stack.pop();
                }
            }
            BidiClass::B => {
                // X8: paragraph separators take the paragraph level.
                level = Some(para_level);
            }
            BidiClass::BN => {
                // Removed by X9.
            }
            _ => {
                // X6: all other types.
                let top = *stack.last().expect("base scope");
                level = Some(top.level);
                if top.override_status != Override::Neutral {
                    cur = if top.override_status == Override::Ltr {
                        BidiClass::L
                    } else {
                        BidiClass::R
                    };
                }
            }
        }
        units.push(Unit { orig, cur, level });
    }

    // X10: isolating run sequences over X9 survivors.
    let sequences = isolating_sequences(&units, &matches, &reverse_matches);
    // sos/eos use explicit levels (X10) and must be
    // snapshotted before any sequence's I-rules mutate
    // levels of neighboring sequences.
    let boundaries: Vec<(BidiClass, BidiClass)> = sequences
        .iter()
        .map(|seq| sequence_boundaries(&units, seq, &matches, para_level))
        .collect();
    for (seq, &(sos, eos)) in sequences.iter().zip(&boundaries) {
        apply_implicit_rules(&mut units, chars, seq, sos, eos);
    }

    let resolved = units
        .into_iter()
        .map(|u| match u.level {
            Some(l) => ResolvedLevel::Level(l),
            None => ResolvedLevel::Removed,
        })
        .collect();
    (para_level, resolved)
}

/// Level runs (BD7) over surviving units, then BD13
/// isolating run sequences as unit-index lists.
fn isolating_sequences(
    units: &[Unit],
    matches: &[Option<usize>],
    reverse_matches: &[Option<usize>],
) -> Vec<Vec<usize>> {
    // Level runs: maximal consecutive survivors (in
    // paragraph order) sharing an explicit level.
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (i, unit) in units.iter().enumerate() {
        if unit.level.is_none() {
            continue;
        }
        match runs.last_mut() {
            Some(run) if units[*run.last().expect("run nonempty")].level == unit.level => {
                run.push(i);
            }
            _ => runs.push(vec![i]),
        }
    }
    // Run whose first unit is a given unit index (PDI
    // lookup), indexed directly by unit position.
    let mut run_of_first: Vec<Option<usize>> = vec![None; units.len()];
    for (rid, run) in runs.iter().enumerate() {
        run_of_first[run[0]] = Some(rid);
    }
    let mut sequences: Vec<Vec<usize>> = Vec::new();
    let mut visited = vec![false; runs.len()];
    for (rid, run) in runs.iter().enumerate() {
        // Starts of sequences: runs whose first unit is not
        // a PDI matched to an isolate initiator (BD13).
        if reverse_matches[run[0]].is_some() {
            continue;
        }
        let mut seq: Vec<usize> = Vec::new();
        let mut current = rid;
        loop {
            visited[current] = true;
            seq.extend_from_slice(&runs[current]);
            let last = *runs[current].last().expect("run nonempty");
            let next_run = if is_isolate_initiator(units[last].orig) {
                matches[last].and_then(|pdi| run_of_first[pdi])
            } else {
                None
            };
            match next_run {
                Some(next) if !visited[next] => current = next,
                _ => break,
            }
        }
        sequences.push(seq);
    }
    sequences
}

/// sos/eos direction (L/R) for one isolating run sequence
/// from explicit levels (X10), before implicit changes.
fn sequence_boundaries(
    units: &[Unit],
    seq: &[usize],
    matches: &[Option<usize>],
    para_level: u8,
) -> (BidiClass, BidiClass) {
    let level_at = |idx: usize| units[idx].level.unwrap_or(para_level);
    let first = seq[0];
    let prev_level = {
        let mut j = first;
        let mut found = para_level;
        while j > 0 {
            j -= 1;
            if units[j].level.is_some() {
                found = level_at(j);
                break;
            }
        }
        found
    };
    let sos = if level_at(first).max(prev_level) % 2 == 1 {
        BidiClass::R
    } else {
        BidiClass::L
    };
    let last = *seq.last().expect("sequence nonempty");
    let next_level = if is_isolate_initiator(units[last].orig) && matches[last].is_none() {
        // X10: an initiator lacking a matching PDI ends the
        // sequence against the paragraph level.
        para_level
    } else {
        let mut found = para_level;
        let mut j = last + 1;
        while j < units.len() {
            if units[j].level.is_some() {
                found = level_at(j);
                break;
            }
            j += 1;
        }
        found
    };
    let eos = if level_at(last).max(next_level) % 2 == 1 {
        BidiClass::R
    } else {
        BidiClass::L
    };
    (sos, eos)
}

fn is_neutral_isolate(class: BidiClass) -> bool {
    matches!(
        class,
        BidiClass::B
            | BidiClass::S
            | BidiClass::WS
            | BidiClass::ON
            | BidiClass::FSI
            | BidiClass::LRI
            | BidiClass::RLI
            | BidiClass::PDI
    )
}

/// Canonical equivalent of a bracket scalar (single-scalar
/// NFD if it decomposes to one scalar, else itself).
fn canonical_equivalent(ch: char) -> char {
    let decomposed = normalize::nfd_str(&ch.to_string());
    let mut it = decomposed.chars();
    match (it.next(), it.next()) {
        (Some(one), None) => one,
        _ => ch,
    }
}

/// BD16 bracket pairing over one isolating run sequence.
/// Returns (open_pos, close_pos) pairs in sequence
/// positions, sorted by opening position.
fn bracket_pairs(chars: &[char], units: &[Unit], seq: &[usize]) -> Vec<(usize, usize)> {
    const STACK_LIMIT: usize = 63;
    let mut stack: Vec<(char, char, usize)> = Vec::new(); // (paired char, opener char, seq pos)
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (pos, &idx) in seq.iter().enumerate() {
        if units[idx].cur != BidiClass::ON {
            continue;
        }
        let Some((paired, kind)) = bidi_paired_bracket(chars[idx]) else {
            continue;
        };
        match kind {
            BracketType::Open => {
                if stack.len() >= STACK_LIMIT {
                    break; // BD16: stop for the remainder
                }
                stack.push((paired, chars[idx], pos));
            }
            BracketType::Neutral => {}
            BracketType::Close => {
                // BD16: the closing bracket or its canonical
                // equivalent matches the stack bracket or
                // its canonical equivalent.
                let close_char = chars[idx];
                let canon_close = canonical_equivalent(close_char);
                let mut depth = stack.len();
                while depth > 0 {
                    depth -= 1;
                    let (stack_char, _opener_char, open_pos) = stack[depth];
                    if close_char == stack_char
                        || canon_close == stack_char
                        || close_char == canonical_equivalent(stack_char)
                        || canon_close == canonical_equivalent(stack_char)
                    {
                        pairs.push((open_pos, pos));
                        stack.truncate(depth);
                        break;
                    }
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

/// W1-W7, N0-N2, I1/I2 over one isolating run sequence.
/// sos/eos are computed from explicit levels before any
/// mutation in this call (I-rules adjust levels last).
fn apply_implicit_rules(
    units: &mut [Unit],
    chars: &[char],
    seq: &[usize],
    sos: BidiClass,
    eos: BidiClass,
) {
    if seq.is_empty() {
        return;
    }

    // W1: NSM resolution.
    {
        let mut prev_type = sos;
        let mut prev_was_isolate = false;
        for &idx in seq {
            let unit = &mut units[idx];
            if unit.cur == BidiClass::NSM {
                unit.cur = if prev_was_isolate {
                    BidiClass::ON
                } else {
                    prev_type
                };
            }
            prev_was_isolate = is_isolate_initiator(unit.orig) || unit.orig == BidiClass::PDI;
            prev_type = unit.cur;
        }
    }
    // W2: EN after AL becomes AN (single forward scan).
    {
        let mut last_strong = sos;
        for &idx in seq {
            let unit = &mut units[idx];
            if unit.cur == BidiClass::EN && last_strong == BidiClass::AL {
                unit.cur = BidiClass::AN;
            }
            if matches!(unit.cur, BidiClass::L | BidiClass::R | BidiClass::AL) {
                last_strong = unit.cur;
            }
        }
    }
    // W3: AL -> R.
    for &idx in seq {
        if units[idx].cur == BidiClass::AL {
            units[idx].cur = BidiClass::R;
        }
    }
    // W4: single separators between numbers.
    for pos in 0..seq.len() {
        let idx = seq[pos];
        let cur = units[idx].cur;
        if pos == 0 || pos + 1 >= seq.len() {
            continue;
        }
        let prev = units[seq[pos - 1]].cur;
        let next = units[seq[pos + 1]].cur;
        if cur == BidiClass::ES && prev == BidiClass::EN && next == BidiClass::EN {
            units[idx].cur = BidiClass::EN;
        } else if cur == BidiClass::CS
            && prev == next
            && matches!(prev, BidiClass::EN | BidiClass::AN)
        {
            units[idx].cur = prev;
        }
    }
    // W5: ET runs adjacent to EN become EN.
    {
        let mut pos = 0;
        while pos < seq.len() {
            if units[seq[pos]].cur != BidiClass::ET {
                pos += 1;
                continue;
            }
            let start = pos;
            while pos < seq.len() && units[seq[pos]].cur == BidiClass::ET {
                pos += 1;
            }
            let adjacent_en = (start > 0 && units[seq[start - 1]].cur == BidiClass::EN)
                || (pos < seq.len() && units[seq[pos]].cur == BidiClass::EN);
            if adjacent_en {
                for &idx in &seq[start..pos] {
                    units[idx].cur = BidiClass::EN;
                }
            }
        }
    }
    // W6: remaining separators/terminators become ON.
    for &idx in seq {
        if matches!(
            units[idx].cur,
            BidiClass::ES | BidiClass::ET | BidiClass::CS
        ) {
            units[idx].cur = BidiClass::ON;
        }
    }
    // W7: EN after L becomes L (single forward scan).
    {
        let mut last_strong = sos;
        for &idx in seq {
            let unit = &mut units[idx];
            if unit.cur == BidiClass::EN && last_strong == BidiClass::L {
                unit.cur = BidiClass::L;
            }
            if matches!(unit.cur, BidiClass::L | BidiClass::R) {
                last_strong = unit.cur;
            }
        }
    }
    // N0: bracket pairs.
    {
        let pairs = bracket_pairs(chars, units, seq);
        for &(open_pos, close_pos) in &pairs {
            let open_idx = seq[open_pos];
            let close_idx = seq[close_pos];
            if units[open_idx].cur != BidiClass::ON || units[close_idx].cur != BidiClass::ON {
                continue;
            }
            let embedding = if units[open_idx].level.unwrap_or(0).is_multiple_of(2) {
                BidiClass::L
            } else {
                BidiClass::R
            };
            let opposite = if embedding == BidiClass::L {
                BidiClass::R
            } else {
                BidiClass::L
            };
            let mut enclosed_strong: Option<BidiClass> = None;
            let mut has_embedding_dir = false;
            for &idx in &seq[open_pos + 1..close_pos] {
                let t = units[idx].cur;
                let t = if matches!(t, BidiClass::EN | BidiClass::AN) {
                    BidiClass::R
                } else {
                    t
                };
                if t == embedding {
                    has_embedding_dir = true;
                } else if t == opposite {
                    enclosed_strong = Some(t);
                }
            }
            let new_type = if has_embedding_dir {
                Some(embedding)
            } else if enclosed_strong.is_some() {
                // Established context: preceding strong
                // (or sos) opposite the embedding direction?
                let mut preceding = sos;
                let mut p = open_pos;
                while p > 0 {
                    p -= 1;
                    let t = units[seq[p]].cur;
                    let t = if matches!(t, BidiClass::EN | BidiClass::AN) {
                        BidiClass::R
                    } else {
                        t
                    };
                    if matches!(t, BidiClass::L | BidiClass::R) {
                        preceding = t;
                        break;
                    }
                }
                Some(if preceding == opposite {
                    opposite
                } else {
                    embedding
                })
            } else {
                None
            };
            if let Some(new_type) = new_type {
                units[open_idx].cur = new_type;
                units[close_idx].cur = new_type;
                // Original NSMs immediately following the
                // closing bracket adopt its new type.
                let mut p = close_pos + 1;
                while p < seq.len() && units[seq[p]].orig == BidiClass::NSM {
                    units[seq[p]].cur = new_type;
                    p += 1;
                }
            }
        }
    }
    // N1/N2: neutrals and isolate formatting.
    {
        let mut pos = 0;
        while pos < seq.len() {
            if !is_neutral_isolate(units[seq[pos]].cur) {
                pos += 1;
                continue;
            }
            let start = pos;
            while pos < seq.len() && is_neutral_isolate(units[seq[pos]].cur) {
                pos += 1;
            }
            let dir_of = |t: BidiClass| -> BidiClass {
                if matches!(t, BidiClass::EN | BidiClass::AN) {
                    BidiClass::R
                } else {
                    t
                }
            };
            let before = if start == 0 {
                sos
            } else {
                dir_of(units[seq[start - 1]].cur)
            };
            let after = if pos >= seq.len() {
                eos
            } else {
                dir_of(units[seq[pos]].cur)
            };
            for &idx in &seq[start..pos] {
                let unit = &mut units[idx];
                unit.cur = if before == after {
                    before
                } else if unit.level.unwrap_or(0).is_multiple_of(2) {
                    BidiClass::L
                } else {
                    BidiClass::R
                };
            }
        }
    }
    // I1/I2: implicit level adjustments.
    for &idx in seq {
        let unit = &mut units[idx];
        let Some(level) = unit.level else { continue };
        let bump = match (level % 2, unit.cur) {
            (0, BidiClass::R) => 1,
            (0, BidiClass::AN | BidiClass::EN) => 2,
            (1, BidiClass::L | BidiClass::EN | BidiClass::AN) => 1,
            _ => 0,
        };
        unit.level = Some(level.saturating_add(bump));
    }
}

/// Resolve a whole text into per-scalar levels, splitting
/// paragraphs at B (P1) and determining paragraph levels
/// per `direction` (P2/P3 for `Auto`).
pub(crate) fn resolve(text: &str, direction: ParagraphDirection) -> Vec<ResolvedLevel> {
    let chars: Vec<char> = text.chars().collect();
    resolve_chars(&chars, direction)
}

/// `resolve` over a scalar slice (layout integration works
/// on the original text's char_indices without collecting
/// a second string: callers pass the paragraph's chars).
pub(crate) fn resolve_chars(chars: &[char], direction: ParagraphDirection) -> Vec<ResolvedLevel> {
    let classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
    resolve_with_classes(chars, &classes, direction)
}

/// `resolve_chars` with precomputed classes (layout path:
/// classes are already materialized for the context).
pub(crate) fn resolve_with_classes(
    chars: &[char],
    classes: &[BidiClass],
    direction: ParagraphDirection,
) -> Vec<ResolvedLevel> {
    debug_assert_eq!(chars.len(), classes.len());
    let mut out = Vec::with_capacity(chars.len());
    let mut start = 0;
    while start < chars.len() {
        let mut end = start + 1;
        while end < chars.len() && classes[end - 1] != BidiClass::B {
            end += 1;
        }
        let (_, levels) = resolve_paragraph(&chars[start..end], &classes[start..end], direction);
        out.extend(levels);
        start = end;
    }
    out
}

/// Paragraph level of the first paragraph by `direction`
/// (used by layout for line-level L1 resets).
pub(crate) fn paragraph_level(text: &str, direction: ParagraphDirection) -> u8 {
    let chars: Vec<char> = text.chars().collect();
    paragraph_level_chars(&chars, direction)
}

/// Paragraph level of the first paragraph in a scalar
/// slice (P2/P3 for `Auto`, slice may extend past the
/// paragraph separator).
pub(crate) fn paragraph_level_chars(chars: &[char], direction: ParagraphDirection) -> u8 {
    if let Some(fixed) = direction.fixed_level() {
        return fixed;
    }
    let classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
    let end = classes
        .iter()
        .position(|&c| c == BidiClass::B)
        .map(|i| i + 1)
        .unwrap_or(classes.len());
    let (matches, _) = matching_pdis(&classes);
    first_strong_level(&classes, &matches, 0, end)
}

/// Fast-path gate for layout: directional processing can
/// only change visual order, segmentation or mirroring
/// when a paragraph level is odd (explicit `Rtl`) or a
/// strong/embedding/isolate character that can produce
/// odd resolved levels is present. Otherwise every
/// resolved level is even and L2 is the identity, so the
/// existing shaping path is preserved exactly. Scans the
/// text in place (no allocation on the fast path).
pub(crate) fn needs_directional(text: &str, direction: ParagraphDirection) -> bool {
    if direction == ParagraphDirection::Rtl {
        return true;
    }
    text.chars().any(|c| {
        matches!(
            bidi_class(c),
            BidiClass::R
                | BidiClass::AL
                | BidiClass::RLE
                | BidiClass::RLO
                | BidiClass::RLI
                | BidiClass::FSI
        )
    })
}

/// L1 level resets over one line's aligned
/// levels/classes: segment and paragraph separators and
/// the whitespace/isolate run preceding them (or trailing
/// the line) reset to the paragraph level (original types).
pub(crate) fn line_adjusted_levels(
    levels: &[ResolvedLevel],
    classes: &[BidiClass],
    para_level: u8,
) -> Vec<Option<u8>> {
    let mut adjusted: Vec<Option<u8>> = levels
        .iter()
        .map(|l| match l {
            ResolvedLevel::Level(v) => Some(*v),
            ResolvedLevel::Removed => None,
        })
        .collect();
    let is_resettable = |class: BidiClass| {
        matches!(
            class,
            BidiClass::WS | BidiClass::FSI | BidiClass::LRI | BidiClass::RLI | BidiClass::PDI
        )
    };
    // X9-removed positions are transparent to L1 scans
    // (they are not present for the remainder of the
    // algorithm).
    for pos in 0..classes.len() {
        if matches!(classes[pos], BidiClass::S | BidiClass::B) {
            adjusted[pos] = Some(para_level);
            let mut back = pos;
            while back > 0 {
                back -= 1;
                if matches!(levels[back], ResolvedLevel::Removed) {
                    continue;
                }
                if !is_resettable(classes[back]) {
                    break;
                }
                adjusted[back] = Some(para_level);
            }
        }
    }
    let mut back = classes.len();
    while back > 0 {
        back -= 1;
        if matches!(levels[back], ResolvedLevel::Removed) {
            continue;
        }
        if !is_resettable(classes[back]) {
            break;
        }
        adjusted[back] = Some(para_level);
    }
    adjusted
}

/// L1+L2 visual ordering over one line's scalar indices.
/// `levels` are resolved levels aligned with `classes`
/// (both indexed by the line's scalar positions 0..n as
/// given in `line`); returns `line` reordered visually.
/// Removed positions are excluded from the result.
pub(crate) fn visual_order(
    line: &[usize],
    levels: &[ResolvedLevel],
    classes: &[BidiClass],
    para_level: u8,
) -> Vec<usize> {
    if line.is_empty() {
        return Vec::new();
    }
    // L1 over the line's aligned sub-slices.
    let sub_levels: Vec<ResolvedLevel> = line.iter().map(|&i| levels[i]).collect();
    let sub_classes: Vec<BidiClass> = line.iter().map(|&i| classes[i]).collect();
    let adjusted = line_adjusted_levels(&sub_levels, &sub_classes, para_level);
    // L2: reverse contiguous runs at or above each level
    // from the highest found down to the lowest odd level.
    // (index, level) pairs keep reversal linear in the
    // line length per pass.
    let mut pairs: Vec<(usize, u8)> = line
        .iter()
        .zip(&adjusted)
        .filter_map(|(&idx, lvl)| lvl.map(|l| (idx, l)))
        .collect();
    if pairs.is_empty() {
        return Vec::new();
    }
    let highest = pairs.iter().map(|p| p.1).max().unwrap_or(0);
    let lowest_odd = pairs.iter().map(|p| p.1).filter(|l| l % 2 == 1).min();
    let Some(lowest_odd) = lowest_odd else {
        return pairs.into_iter().map(|p| p.0).collect();
    };
    for level in (lowest_odd..=highest).rev() {
        let mut i = 0;
        while i < pairs.len() {
            if pairs[i].1 < level {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < pairs.len() && pairs[j].1 >= level {
                j += 1;
            }
            pairs[i..j].reverse();
            i = j;
        }
    }
    pairs.into_iter().map(|p| p.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels_of(text: &str, dir: ParagraphDirection) -> Vec<Option<u8>> {
        resolve(text, dir)
            .iter()
            .map(|l| match l {
                ResolvedLevel::Level(v) => Some(*v),
                ResolvedLevel::Removed => None,
            })
            .collect()
    }

    #[test]
    fn hebrew_in_ltr_paragraph_reverses() {
        // "abc" + Hebrew (R) + "def": Hebrew run at level 1.
        let text = "abc\u{5D0}\u{5D1}def";
        let levels = levels_of(text, ParagraphDirection::Ltr);
        assert_eq!(
            levels,
            vec![
                Some(0),
                Some(0),
                Some(0),
                Some(1),
                Some(1),
                Some(0),
                Some(0),
                Some(0)
            ]
        );
        let classes: Vec<BidiClass> = text.chars().map(bidi_class).collect();
        let resolved = resolve(text, ParagraphDirection::Ltr);
        let order = visual_order(&[0, 1, 2, 3, 4, 5, 6, 7], &resolved, &classes, 0);
        assert_eq!(order, vec![0, 1, 2, 4, 3, 5, 6, 7]);
    }

    #[test]
    fn paragraph_auto_direction_first_strong() {
        // Leading neutrals skipped; first strong R -> level 1.
        assert_eq!(paragraph_level("  \u{5D0}abc", ParagraphDirection::Auto), 1);
        assert_eq!(paragraph_level("  abc\u{5D0}", ParagraphDirection::Auto), 0);
        assert_eq!(paragraph_level("123", ParagraphDirection::Auto), 0);
        // Isolate contents skipped for first-strong.
        assert_eq!(
            paragraph_level("\u{2066}\u{5D0}\u{2069}abc", ParagraphDirection::Auto),
            0
        );
        assert_eq!(
            paragraph_level("\u{2066}abc\u{2069}\u{5D0}", ParagraphDirection::Auto),
            1
        );
    }

    #[test]
    fn explicit_embedding_and_override() {
        // RLE ... PDF at paragraph level 0 raises inner to 1.
        let text = "a\u{202B}\u{5D0}\u{202C}b";
        let levels = levels_of(text, ParagraphDirection::Ltr);
        assert_eq!(levels[0], Some(0));
        assert_eq!(levels[1], None, "RLE removed (x)");
        assert_eq!(levels[2], Some(1));
        assert_eq!(levels[3], None, "PDF removed (x)");
        assert_eq!(levels[4], Some(0));
        // RLO forces Latin to R type at odd level.
        let text = "a\u{202E}bc\u{202C}d";
        let levels = levels_of(text, ParagraphDirection::Ltr);
        assert_eq!(levels[2], Some(1));
        assert_eq!(levels[3], Some(1));
        assert_eq!(levels[5], Some(0));
    }

    #[test]
    fn digits_in_rtl_paragraph() {
        // Hebrew + EN: EN at odd embedding goes up one (I2),
        // staying visually left-to-right within the RTL run.
        let text = "\u{5D0}12";
        let levels = levels_of(text, ParagraphDirection::Auto);
        assert_eq!(levels, vec![Some(1), Some(2), Some(2)]);
        let classes: Vec<BidiClass> = text.chars().map(bidi_class).collect();
        let resolved = resolve(text, ParagraphDirection::Auto);
        let order = visual_order(&[0, 1, 2], &resolved, &classes, 1);
        assert_eq!(
            order,
            vec![1, 2, 0],
            "digits precede Hebrew visually, in LTR order"
        );
    }

    #[test]
    fn fsi_treated_by_first_strong_inside() {
        // FSI with Hebrew inside behaves as RLI (level 1
        // inside), FSI/PDI themselves at paragraph level 0.
        let text = "a\u{2068}\u{5D0}\u{2069}b";
        let levels = levels_of(text, ParagraphDirection::Ltr);
        assert_eq!(levels[1], Some(0), "FSI at paragraph level");
        assert_eq!(levels[2], Some(1), "Hebrew inside FSI-RLI at level 1");
        assert_eq!(levels[3], Some(0), "matching PDI at paragraph level");
    }

    #[test]
    fn overflow_depth_is_bounded() {
        // 200 nested RLEs: levels never exceed MAX_DEPTH and
        // the call returns (stack is capped by construction).
        let mut text = "a".to_string();
        for _ in 0..200 {
            text.push('\u{202B}');
        }
        text.push('\u{5D0}');
        let levels = levels_of(&text, ParagraphDirection::Ltr);
        let max = levels.iter().filter_map(|l| *l).max().unwrap();
        assert!(max <= MAX_DEPTH, "max explicit-ish level {max}");
    }

    #[test]
    fn bracket_pair_resolves_together() {
        // RTL paragraph: (L) brackets adopt L via N0b? The
        // enclosed strong is L (opposite embedding R) with
        // preceding context R (sos) -> brackets become R.
        let text = "\u{5D0}(ab)";
        let resolved = resolve(text, ParagraphDirection::Rtl);
        let levels: Vec<Option<u8>> = resolved
            .iter()
            .map(|l| match l {
                ResolvedLevel::Level(v) => Some(*v),
                ResolvedLevel::Removed => None,
            })
            .collect();
        // '(' and ')' both resolved: types R at level 1,
        // enclosed a,b at level 2.
        assert_eq!(levels[1], Some(1));
        assert_eq!(levels[4], Some(1));
        assert_eq!(levels[2], Some(2));
        assert_eq!(levels[3], Some(2));
    }

    /// Full BidiCharacterTest.txt (15.0.0) conformance:
    /// paragraph level, resolved levels (x = X9-removed)
    /// and visual order for every record.
    #[test]
    fn bidi_character_test_corpus() {
        const CORPUS: &str = include_str!("../../../scripts/ucd/15.0.0/BidiCharacterTest.txt");
        let mut records = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for line in CORPUS.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split(';').collect();
            assert_eq!(cols.len(), 5, "columns: {line}");
            records += 1;
            let chars: Vec<char> = cols[0]
                .split_whitespace()
                .map(|tok| {
                    let cp = u32::from_str_radix(tok, 16).expect("hex scalar");
                    char::from_u32(cp).unwrap_or('\u{FFFC}')
                })
                .collect();
            let dir = match cols[1].trim() {
                "0" => ParagraphDirection::Ltr,
                "1" => ParagraphDirection::Rtl,
                "2" => ParagraphDirection::Auto,
                other => panic!("paragraph direction field {other}"),
            };
            let want_para: u8 = cols[2].trim().parse().expect("paragraph level");
            let want_levels: Vec<&str> = cols[3].split_whitespace().collect();
            let want_order: Vec<usize> = cols[4]
                .split_whitespace()
                .map(|t| t.parse().expect("visual index"))
                .collect();
            let text: String = chars.iter().collect();
            let got_para = paragraph_level(&text, dir);
            let resolved = resolve_chars(&chars, dir);
            let classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
            let got_levels: Vec<String> = line_adjusted_levels(&resolved, &classes, want_para)
                .iter()
                .map(|l| match l {
                    Some(v) => v.to_string(),
                    None => "x".to_string(),
                })
                .collect();
            let line_idx: Vec<usize> = (0..chars.len()).collect();
            let got_order = visual_order(&line_idx, &resolved, &classes, want_para);
            let mut check = |cond: bool, what: &str| {
                if !cond && failures.len() < 5 {
                    failures.push(format!(
                        "{what} record#{records}: {line}\n  got para={got_para} levels={got_levels:?} order={got_order:?}"
                    ));
                }
            };
            check(got_para == want_para, "paragraph level");
            check(
                got_levels.len() == want_levels.len()
                    && got_levels.iter().zip(&want_levels).all(|(g, w)| g == w),
                "levels",
            );
            check(got_order == want_order, "visual order");
        }
        assert!(records > 50_000, "corpus records parsed: {records}");
        assert!(
            failures.is_empty(),
            "conformance failures:\n{}",
            failures.join("\n")
        );
        eprintln!("BidiCharacterTest 15.0.0: {records} records, 0 failures");
    }

    fn representative(class: &str) -> char {
        match class {
            "L" => 'a',
            "R" => '\u{05D0}',
            "AL" => '\u{0627}',
            "EN" => '1',
            "ES" => '+',
            "ET" => '$',
            "AN" => '\u{0660}',
            "CS" => '.',
            "NSM" => '\u{0300}',
            "BN" => '\u{00AD}',
            "B" => '\n',
            "S" => '\t',
            "WS" => ' ',
            "ON" => '!',
            "LRE" => '\u{202A}',
            "LRO" => '\u{202D}',
            "RLE" => '\u{202B}',
            "RLO" => '\u{202E}',
            "PDF" => '\u{202C}',
            "LRI" => '\u{2066}',
            "RLI" => '\u{2067}',
            "FSI" => '\u{2068}',
            "PDI" => '\u{2069}',
            other => panic!("unknown BidiTest class {other}"),
        }
    }

    /// Full BidiTest.txt (15.0.0) conformance: every data
    /// line under every paragraph-direction bit selected by
    /// its bitset (1=auto, 2=LTR, 4=RTL), comparing levels
    /// and visual order against the state lines.
    #[test]
    fn bidi_test_corpus() {
        const CORPUS: &str = include_str!("../../../scripts/ucd/15.0.0/BidiTest.txt");
        // Representative scalars must carry the class and
        // (for ON) no bracket pairing: BidiTest assumes no
        // paired brackets affect the cases.
        for (class, want) in [
            ("L", BidiClass::L),
            ("R", BidiClass::R),
            ("AL", BidiClass::AL),
            ("EN", BidiClass::EN),
            ("ES", BidiClass::ES),
            ("ET", BidiClass::ET),
            ("AN", BidiClass::AN),
            ("CS", BidiClass::CS),
            ("NSM", BidiClass::NSM),
            ("BN", BidiClass::BN),
            ("B", BidiClass::B),
            ("S", BidiClass::S),
            ("WS", BidiClass::WS),
            ("ON", BidiClass::ON),
            ("LRE", BidiClass::LRE),
            ("LRO", BidiClass::LRO),
            ("RLE", BidiClass::RLE),
            ("RLO", BidiClass::RLO),
            ("PDF", BidiClass::PDF),
            ("LRI", BidiClass::LRI),
            ("RLI", BidiClass::RLI),
            ("FSI", BidiClass::FSI),
            ("PDI", BidiClass::PDI),
        ] {
            let ch = representative(class);
            assert_eq!(bidi_class(ch), want, "representative for {class}");
        }
        assert!(super::super::unicode_props::bidi_paired_bracket('!').is_none());

        let mut want_levels: Vec<String> = Vec::new();
        let mut want_order: Vec<usize> = Vec::new();
        let mut records = 0usize;
        let mut configs = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for raw in CORPUS.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("@Levels:") {
                want_levels = rest.split_whitespace().map(str::to_string).collect();
                continue;
            }
            if let Some(rest) = line.strip_prefix("@Reorder:") {
                want_order = rest
                    .split_whitespace()
                    .map(|t| t.parse().expect("reorder index"))
                    .collect();
                continue;
            }
            if line.starts_with('@') {
                continue;
            }
            let mut parts = line.split(';');
            let input = parts.next().expect("input field").trim();
            let bitset: u32 = parts
                .next()
                .expect("bitset field")
                .trim()
                .parse()
                .expect("bitset hex");
            records += 1;
            let chars: Vec<char> = input.split_whitespace().map(representative).collect();
            let classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
            for (bit, dir) in [
                (1u32, ParagraphDirection::Auto),
                (2, ParagraphDirection::Ltr),
                (4, ParagraphDirection::Rtl),
            ] {
                if bitset & bit == 0 {
                    continue;
                }
                configs += 1;
                let resolved = resolve_chars(&chars, dir);
                let para = paragraph_level(&chars.iter().collect::<String>(), dir);
                let got_levels: Vec<String> = line_adjusted_levels(&resolved, &classes, para)
                    .iter()
                    .map(|l| match l {
                        Some(v) => v.to_string(),
                        None => "x".to_string(),
                    })
                    .collect();
                let line_idx: Vec<usize> = (0..chars.len()).collect();
                let got_order = visual_order(&line_idx, &resolved, &classes, para);
                if (got_levels != want_levels || got_order != want_order) && failures.len() < 5 {
                    failures.push(format!(
                        "bit={bit} input={input:?}\n  got levels={got_levels:?} order={got_order:?}\n  want levels={want_levels:?} order={want_order:?}"
                    ));
                }
            }
        }
        assert!(records > 50_000, "data records parsed: {records}");
        assert!(configs > 50_000, "configurations executed: {configs}");
        assert!(
            failures.is_empty(),
            "conformance failures:\n{}",
            failures.join("\n")
        );
        eprintln!("BidiTest 15.0.0: {records} records, {configs} configurations, 0 failures");
    }
}
