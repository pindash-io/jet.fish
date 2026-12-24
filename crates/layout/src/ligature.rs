// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Multi-cell ligature pairs, derived from the active mono font.
//!
//! [`ligature_pair`] reports whether two adjacent cells form a multi-cell
//! ligature that a selection or `SGR` style boundary must split. The pairs
//! are extracted from the font's `liga` + `calt` `GSUB` features, falling
//! back to a built-in pair table until the font is known.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use skrifa::instance::{Location, Size};
use skrifa::raw::TableProvider;
use skrifa::raw::tables::gsub::{
    ChainedSequenceContext, CoverageTable, Gsub, LigatureSubst, SingleSubst,
    SubstitutionLookupList, SubstitutionSubtables,
};
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};

/// The active mono font's multi-cell ligature pairs.
///
/// `None` until the font is registered, see [`register_ligature_pairs`].
/// [`ligature_pair`] then falls back to the built-in pair table.
static LIGATURE_PAIRS: OnceLock<HashSet<(char, char)>> = OnceLock::new();

/// Registers the multi-cell ligature pairs extracted from the active mono
/// font.
pub fn register_ligature_pairs(pairs: HashSet<(char, char)>) {
    let _ = LIGATURE_PAIRS.set(pairs);
}

/// Reports whether two adjacent cells form a multi-cell ligature.
#[must_use]
pub fn ligature_pair(a: char, b: char) -> bool {
    builtin_ligature_pair(a, b) || LIGATURE_PAIRS.get().is_some_and(|set| set.contains(&(a, b)))
}

/// Reports whether the active font's pairs have been extracted.
#[must_use]
pub(crate) fn ligature_pairs_registered() -> bool {
    LIGATURE_PAIRS.get().is_some()
}

/// Extracts the multi-cell ligature pairs from `font_data`'s `liga` + `calt`
/// `GSUB` features: every two-component [`LigatureSubst`], plus every
/// [`ChainedSequenceContext`] rule that collapses its first input glyph, an
/// empty outline or a glyph whose ink starts left of its origin, before a
/// lookahead glyph.
#[must_use]
pub fn extract_ligature_pairs(font_data: &[u8]) -> HashSet<(char, char)> {
    let mut pairs = HashSet::new();
    let Ok(font) = FontRef::from_index(font_data, 0) else {
        return pairs;
    };
    let Ok(gsub) = font.gsub() else {
        return pairs;
    };
    let charmap = font.charmap();
    let location = Location::default();
    let metrics = font.glyph_metrics(Size::new(1000.0), &location);

    // Printable ASCII glyphs only: programming ligatures never start with a
    // non-ASCII cell.
    let mut glyph_to_char: HashMap<u16, char> = HashMap::new();
    for cp in 0x20_u32..=0x7e {
        if let (Some(g), Some(c)) = (charmap.map(cp), char::from_u32(cp)) {
            glyph_to_char.entry(g.to_u32() as u16).or_insert(c);
        }
    }

    // A collapsed glyph carries no ink, or starts left of its origin, it reaches
    // into the previous cell. `bounds` returns an all-zero box for an empty glyph.
    let collapsed = |gid: u16| -> bool {
        match metrics.bounds(GlyphId::new(u32::from(gid))) {
            None => true,
            Some(b) => b.x_max - b.x_min <= 0.0 || b.x_min < 0.0,
        }
    };

    // The `liga` + `calt` lookup indices.
    let feature_lookups = collect_feature_lookups(&gsub);

    let Ok(lookup_list) = gsub.lookup_list() else {
        return pairs;
    };

    // First pass: the glyph maps of every `SingleSubst`, type 1 lookup, so
    // the chain-contextual pass can resolve what a rule substitutes.
    let single_maps = collect_single_maps(&lookup_list);

    // Second pass: the `liga` + `calt` lookups themselves.
    for (idx, lookup) in lookup_list.lookups().iter().enumerate() {
        let Ok(lookup) = lookup else { continue };
        if !feature_lookups.contains(&(idx as u16)) {
            continue;
        }
        let Ok(subtables) = lookup.subtables() else { continue };
        match subtables {
            SubstitutionSubtables::Ligature(subtables) => {
                for sub in subtables.iter() {
                    let Ok(LigatureSubst::Format1(f)) = sub else { continue };
                    let Ok(cov) = f.coverage() else { continue };
                    for (first, set) in
                        coverage_glyphs(&cov).into_iter().zip(f.ligature_sets().iter())
                    {
                        let Ok(set) = set else { continue };
                        for lig in set.ligatures().iter() {
                            let Ok(lig) = lig else { continue };
                            let comps = lig.component_glyph_ids();
                            if comps.len() != 1 {
                                continue; // only the 2-cell ligatures matter
                            }
                            if let (Some(a), Some(b)) = (
                                glyph_to_char.get(&first),
                                glyph_to_char.get(&comps[0].get().to_u16()),
                            ) {
                                pairs.insert((*a, *b));
                            }
                        }
                    }
                }
            }
            SubstitutionSubtables::ChainContextual(subtables) => {
                for sub in subtables.iter() {
                    let Ok(sub) = sub else { continue };
                    let ChainedSequenceContext::Format1(f) = sub else { continue };
                    let Ok(cov) = f.coverage() else { continue };
                    for (first, ruleset) in
                        coverage_glyphs(&cov).into_iter().zip(f.chained_seq_rule_sets().iter())
                    {
                        let Some(Ok(ruleset)) = ruleset else { continue };
                        for rule in ruleset.chained_seq_rules().iter() {
                            let Ok(rule) = rule else { continue };
                            for rec in rule.seq_lookup_records() {
                                if rec.sequence_index() != 0 {
                                    continue;
                                }
                                let Some(map) = single_maps.get(&rec.lookup_list_index()) else {
                                    continue;
                                };
                                let Some(sub) = map.get(&first) else { continue };
                                if !collapsed(*sub) {
                                    continue;
                                }
                                let Some(b) = rule
                                    .lookahead_sequence()
                                    .first()
                                    .and_then(|g| glyph_to_char.get(&g.get().to_u16()))
                                else {
                                    continue;
                                };
                                let Some(a) = glyph_to_char.get(&first) else { continue };
                                pairs.insert((*a, *b));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    pairs
}

/// Collects the `liga` + `calt` lookup indices.
fn collect_feature_lookups(gsub: &Gsub<'_>) -> HashSet<u16> {
    let mut lookups = HashSet::new();
    let Ok(feature_list) = gsub.feature_list() else {
        return lookups;
    };
    let data = feature_list.offset_data();
    for record in feature_list.feature_records().iter() {
        let tag = record.feature_tag();
        if tag != Tag::new(b"liga") && tag != Tag::new(b"calt") {
            continue;
        }
        if let Ok(feature) = record.feature(data) {
            for idx in feature.lookup_list_indices() {
                lookups.insert(idx.get());
            }
        }
    }
    lookups
}

/// Collects the glyph map of every `SingleSubst`, type 1 lookup.
fn collect_single_maps(
    lookup_list: &SubstitutionLookupList<'_>,
) -> HashMap<u16, HashMap<u16, u16>> {
    let mut single_maps = HashMap::new();
    for (idx, lookup) in lookup_list.lookups().iter().enumerate() {
        let Ok(lookup) = lookup else { continue };
        if lookup.lookup_type() != 1 {
            continue;
        }
        let Ok(SubstitutionSubtables::Single(subtables)) = lookup.subtables() else {
            continue;
        };
        let mut map = HashMap::new();
        for sub in subtables.iter() {
            let Ok(sub) = sub else { continue };
            match sub {
                SingleSubst::Format1(f) => {
                    let Ok(cov) = f.coverage() else { continue };
                    let delta = i32::from(f.delta_glyph_id());
                    for g in coverage_glyphs(&cov) {
                        map.insert(g, (i32::from(g) + delta) as u16);
                    }
                }
                SingleSubst::Format2(f) => {
                    let Ok(cov) = f.coverage() else { continue };
                    for (g, s) in
                        coverage_glyphs(&cov).into_iter().zip(f.substitute_glyph_ids().iter())
                    {
                        map.insert(g, s.get().to_u16());
                    }
                }
                _ => {}
            }
        }
        if !map.is_empty() {
            single_maps.insert(idx as u16, map);
        }
    }
    single_maps
}

/// Returns the glyph ids covered by a [`CoverageTable`], in index order.
fn coverage_glyphs(cov: &CoverageTable<'_>) -> Vec<u16> {
    match cov {
        CoverageTable::Format1(f) => f.glyph_array().iter().map(|g| g.get().to_u16()).collect(),
        CoverageTable::Format2(f) => {
            let mut glyphs = Vec::new();
            for r in f.range_records() {
                glyphs.extend(r.start_glyph_id().to_u16()..=r.end_glyph_id().to_u16());
            }
            glyphs
        }
        _ => Vec::new(),
    }
}

/// The built-in pair table, used before the active font's pairs are extracted
/// or when its `GSUB` cannot be read.
#[must_use]
pub(crate) const fn builtin_ligature_pair(a: char, b: char) -> bool {
    matches!(
        (a, b),
        ('=', '=')
            | ('=', '<')
            | ('=', '>')
            | ('=', '|')
            | ('=', '/')
            | ('=', ':')
            | ('=', '!')
            | ('<', '=')
            | ('>', '=')
            | ('|', '=')
            | ('/', '=')
            | (':', '=')
            | ('!', '=')
            | ('<', '<')
            | ('>', '>')
            | ('|', '|')
            | ('/', '/')
            | ('-', '-')
            | ('-', '<')
            | ('-', '>')
            | ('-', '|')
            | ('<', '-')
            | ('>', '-')
            | ('|', '-')
            | ('#', '#')
            | ('_', '_')
            | ('_', '|')
            | ('|', '_')
            | ('.', '.')
            | ('.', '=')
            | ('.', '<')
            | ('.', '?')
            | ('?', '.')
            | ('?', '?')
            | ('?', '=')
            | ('!', '!')
            | ('!', '.')
            | ('!', '-')
            | ('#', '!')
            | ('#', '?')
            | ('#', '{')
            | ('#', '[')
            | ('#', ':')
            | ('#', '=')
            | ('#', '(')
            | ('<', '!')
            | ('<', '|')
            | ('<', '+')
            | ('<', '*')
            | ('<', '$')
            | ('<', '/')
            | ('|', '>')
            | ('+', '+')
            | ('+', '>')
            | ('*', '*')
            | ('*', '>')
            | ('*', '/')
            | ('/', '>')
            | ('$', '>')
            | ('\\', '/')
            | ('/', '\\')
            | ('^', '=')
            | ('~', '~')
            | ('~', '>')
            | ('~', '@')
            | ('~', '-')
    )
}

#[cfg(test)]
mod tests {
    use super::extract_ligature_pairs;

    const LILEX: &[u8] =
        include_bytes!("../../../assets/fonts/lilex/LilexNerdFontMono-Regular.ttf");

    #[test]
    fn lilex_extraction_covers_the_hash_pairs() {
        let pairs = extract_ligature_pairs(LILEX);
        // The `#`-prefixed ligatures that once slipped out of the hand-written table:
        // an unbroken pair collapses the leading `#` into an empty glyph, so the
        // extractor must report them. `##` is folded into the built-in table via a
        // backtrack chain the extractor doesn't chase.
        for (a, b) in
            [('#', '{'), ('#', '['), ('#', ':'), ('#', '='), ('#', '!'), ('#', '('), ('#', '?')]
        {
            assert!(pairs.contains(&(a, b)), "missing Lilex pair `{a}{b}`");
        }
    }

    #[test]
    fn ligature_pair_covers_the_standard_pairs() {
        // The built-in baseline table keeps the ordinary multi-cell ligatures,
        // regardless of whether the extractor has run yet.
        for (a, b) in [('=', '>'), ('-', '>'), ('.', '.'), ('|', '|'), ('=', '='), ('#', '#')] {
            assert!(super::ligature_pair(a, b), "missing baseline pair `{a}{b}`");
        }
    }

    #[test]
    fn lilex_extraction_does_not_include_single_glyph_alternates() {
        let pairs = extract_ligature_pairs(LILEX);
        // `:` centered between digits is a single-cell contextual alternate:
        // splitting it would change the glyph's font/baseline, so it must not
        // be reported as a multi-cell ligature.
        assert!(!pairs.contains(&(':', '0')), "`:` digit-centering is not multi-cell");
    }
}
