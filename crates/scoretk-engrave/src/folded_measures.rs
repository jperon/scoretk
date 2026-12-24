// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/spanner.cpp` (`Spanner::startSegment`,
// `Spanner::endSegment`), de `engraving/dom/score.cpp`
// (`Score::findChordRestEndingBeforeTickInStaff`) et de `engraving/dom/line.cpp`
// (`SLine::linePos`) de MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited
// and others, modifié (réécrit en Rust) en 2026.
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Folded multi-measure rests: one displayed [`MeasureAtom`] covers several
//! source measures (`Measure::mmRestCount`, `measurelayout.cpp:196-208, 238`).
//! A spanner anchored inside one of those source measures resolves, as in
//! C++, to a segment of the folded measure: `Score::tick2segmentMM`
//! (`dom/utils.cpp:143-171`) forces the tick to the MMRest start
//! (`if (m && m->isMMRest() && tick != m->endTick()) tick = m->tick()`), and
//! `Score::tick2measureMM` (`:101-119`) returns `coveringMMRestOrThis`.

use scoretk_core::model::{Fraction, Score, SegmentType};

use crate::atoms::MeasureAtom;
use crate::hairpins::HairpinAnchor;

/// Last source measure covered by one displayed atom.
pub(crate) fn atom_last_measure(atom: &MeasureAtom) -> usize {
    let count = usize::from(atom.mm_rest_count.max(1));
    atom.ordinal.saturating_add(count - 1)
}

/// Index in `atoms` of the displayed atom whose source measures contain
/// `measure`.
pub(crate) fn atom_containing(atoms: &[MeasureAtom], measure: usize) -> Option<usize> {
    atoms
        .iter()
        .position(|atom| measure >= atom.ordinal && measure <= atom_last_measure(atom))
}

/// Whether the atom is a folded multi-measure rest (one displayed measure for
/// several source measures, or an explicit one-measure multi-measure rest).
pub(crate) fn is_folded(atom: &MeasureAtom) -> bool {
    atom.mm_rest_count > 1 || atom.mm_rest_one
}

/// Source tick span of an atom: `(start_tick, end_tick, last_source_measure)`.
pub(crate) fn atom_span(score: &Score, atom: &MeasureAtom) -> Option<(Fraction, Fraction, usize)> {
    let last = atom_last_measure(atom).min(score.measures.len().saturating_sub(1));
    let start = score.measures.get(atom.ordinal)?.start_tick;
    let end = score.measures.get(last)?.end_tick();
    Some((start, end, last))
}

/// Displayed atom containing `tick` in its half-open `[start, end)` span.
pub(crate) fn atom_at_tick(atoms: &[MeasureAtom], score: &Score, tick: Fraction) -> Option<usize> {
    atoms.iter().position(|atom| {
        atom_span(score, atom).is_some_and(|(start, end, _)| tick >= start && tick < end)
    })
}

/// Displayed atom whose source range ends exactly at `tick`. A tick on an
/// interior source-measure boundary of a folded rest is *not* its end: C++
/// keeps it inside the MMRest (`tick != m->endTick()`).
pub(crate) fn atom_ending_at_tick(
    atoms: &[MeasureAtom],
    score: &Score,
    tick: Fraction,
) -> Option<usize> {
    let source = score.measures.iter().position(|m| m.end_tick() == tick)?;
    let index = atom_containing(atoms, source)?;
    (atom_last_measure(&atoms[index]) == source).then_some(index)
}

/// First chord/rest segment of an atom's folded measure: the segment
/// `Score::tick2segmentMM` finds once it has forced the tick to the MMRest
/// start (`dom/utils.cpp:143-171`), falling back to
/// `Score::tick2rightSegment` (`:236-252`) for the same measure.
fn folded_segment(score: &Score, atom: &MeasureAtom) -> Option<u16> {
    let measure = score.measures.get(atom.ordinal)?;
    measure
        .segments
        .iter()
        .position(|segment| segment.kind == SegmentType::ChordRest)
        .and_then(|index| u16::try_from(index).ok())
}

/// Anchor inside a folded multi-measure rest, resolved to the folded
/// measure's chord/rest segment. Returns `None` when `tick` is not inside a
/// folded atom.
pub(crate) fn folded_chord_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Fraction,
) -> Option<HairpinAnchor> {
    let index = atom_at_tick(atoms, score, tick)?;
    let atom = &atoms[index];
    if !is_folded(atom) {
        return None;
    }
    let segment = folded_segment(score, atom)?;
    Some(HairpinAnchor {
        measure: atom.ordinal,
        segment: Some(segment),
        time: None,
    })
}

/// `SLine::linePos(Grip::START)` for a visual atom: the chord/rest segment of
/// the measure at `tick`, or of the folded measure covering it.
pub(crate) fn visual_start_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Fraction,
) -> Option<HairpinAnchor> {
    if let Some(anchor) = folded_chord_anchor(score, atoms, tick) {
        return Some(anchor);
    }
    for atom in atoms {
        let (start, end, _) = atom_span(score, atom)?;
        if tick < start || tick >= end {
            continue;
        }
        let measure = score.measures.get(atom.ordinal)?;
        let segment = measure
            .segments
            .iter()
            .position(|segment| segment.kind == SegmentType::ChordRest && segment.tick >= tick)
            .or_else(|| {
                measure
                    .segments
                    .iter()
                    .position(|segment| segment.kind == SegmentType::ChordRest)
            })?;
        return Some(HairpinAnchor {
            measure: atom.ordinal,
            segment: Some(u16::try_from(segment).ok()?),
            time: None,
        });
    }
    None
}

/// `SLine::linePos(Grip::END)`: at the end of a displayed atom the segment
/// is its bar line (which may be the end of a folded multi-measure rest);
/// elsewhere it resolves like the start. A tick on an interior source-measure
/// boundary is resolved by `tick2segmentMM` as inside the folded rest.
pub(crate) fn visual_end_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Fraction,
) -> Option<HairpinAnchor> {
    if let Some(index) = atom_ending_at_tick(atoms, score, tick) {
        return Some(HairpinAnchor {
            measure: atoms[index].ordinal,
            segment: None,
            time: None,
        });
    }
    visual_start_anchor(score, atoms, tick)
}

/// Whether a line anchored in source measure `start_measure ..= end_measure`
/// belongs to `atom`; a folded atom covers its whole source range.
pub(crate) fn atom_covers_span(
    atom: &MeasureAtom,
    start_measure: usize,
    end_measure: usize,
) -> bool {
    atom.ordinal <= end_measure && atom_last_measure(atom) >= start_measure
}

/// Whether an anchor starts on a system whose first displayed atom is
/// `first`.
pub(crate) fn begins_on_system(first: &MeasureAtom, anchor_measure: usize) -> bool {
    anchor_measure >= first.ordinal
}

/// Whether an anchor ends on a system whose last displayed atom is `last`,
/// comparing against the last source measure it covers (`last.ordinal` is
/// only its first one when it folds a multi-measure rest).
pub(crate) fn ends_on_system(last: &MeasureAtom, anchor_measure: usize) -> bool {
    anchor_measure <= atom_last_measure(last)
}

/// Source-level last chord/rest segment before `tick`.
pub(crate) fn segment_before_source(score: &Score, tick: Fraction) -> Option<HairpinAnchor> {
    score
        .measures
        .iter()
        .enumerate()
        .rev()
        .find_map(|(ordinal, measure)| {
            let segment = measure
                .segments
                .iter()
                .rposition(|s| s.kind == SegmentType::ChordRest && s.tick < tick)?;
            Some(HairpinAnchor {
                measure: ordinal,
                segment: Some(segment as u16),
                time: None,
            })
        })
}

/// `Score::findChordRestEndingBeforeTickInStaff` (`dom/score.cpp:4588-4648`):
/// the last chord/rest before `tick`, forced to the first rest of a folded
/// multi-measure rest when `tick - eps` falls inside it (`:4610-4619`).
pub(crate) fn segment_before_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Fraction,
) -> Option<HairpinAnchor> {
    let anchor = segment_before_source(score, tick)?;
    let index = atom_containing(atoms, anchor.measure)?;
    let atom = &atoms[index];
    if is_folded(atom) {
        return Some(HairpinAnchor {
            measure: atom.ordinal,
            segment: Some(folded_segment(score, atom)?),
            time: None,
        });
    }
    Some(anchor)
}
