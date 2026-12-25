// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/spanner.cpp` (`Spanner::endSegment`), de
// `engraving/dom/utils.cpp` (`Score::tick2segment`), de
// `engraving/dom/hairpin.cpp` (`Hairpin::linePos`), de
// `engraving/dom/pedal.cpp` (`Pedal::linePos`), de
// `engraving/dom/trill.cpp` (`Trill::trillLinePos`) et de
// `engraving/dom/ottava.cpp` (`Ottava::linePos`,
// `Ottava::doComputeEndElement`) de MuseScore Studio 4.7.4, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! End anchors of lines resolved against folded multi-measure rests.
//!
//! With multi-measure rests, `Spanner::endSegment`
//! (`dom/spanner.cpp:1101-1130`) resolves a tick through
//! `Score::tick2segment` (`dom/utils.cpp:158-190`): inside a folded rest the
//! tick is forced to the MMRest start (`if (m && m->isMMRest() && tick !=
//! m->endTick()) tick = m->tick()`), while the MMRest end tick resolves to the
//! following measure. Each family then walks the segments differently:
//! [`Hairpin::linePos`], [`Pedal::linePos`], [`Trill::trillLinePos`] and
//! [`Ottava::linePos`].

use scoretk_core::model::{Score, SegmentType, Tick};

use crate::atoms::MeasureAtom;
use crate::folded_measures::{
    atom_at_tick, atom_containing, atom_ending_at_tick, atom_span, is_folded,
};
use crate::hairpins::{end_anchor_in, HairpinAnchor};

/// Bar line closing the displayed atom before `index`: the end bar line of
/// the preceding measure, anchored on that measure.
fn bar_before_atom(atoms: &[MeasureAtom], index: usize) -> Option<HairpinAnchor> {
    let previous = index.checked_sub(1)?;
    Some(HairpinAnchor {
        measure: atoms[previous].ordinal,
        segment: None,
        time: None,
    })
}

/// First chord/rest segment of a displayed atom.
fn first_chord_rest(score: &Score, atom: &MeasureAtom) -> Option<HairpinAnchor> {
    let measure = score.measures.get(atom.ordinal)?;
    let segment = measure
        .segments
        .iter()
        .position(|segment| segment.kind == SegmentType::ChordRest)?;
    Some(HairpinAnchor {
        measure: atom.ordinal,
        segment: Some(u16::try_from(segment).ok()?),
        time: None,
    })
}

/// Whether an anchor precedes the line start in the displayed atom order.
/// A line starting inside a folded rest (`fromMM`) must keep its previous
/// rendering: the end resolved to the bar line before that rest would
/// precede the start.
fn precedes_start(
    atoms: &[MeasureAtom],
    score: &Score,
    anchor: &HairpinAnchor,
    start_tick: Tick,
) -> bool {
    let Some(candidate) = atom_containing(atoms, anchor.measure) else {
        return false;
    };
    let Some(start) = atom_at_tick(atoms, score, start_tick) else {
        return false;
    };
    candidate < start
}

/// `Hairpin::linePos(Grip::END)` (`dom/hairpin.cpp:802-825`) with
/// `Spanner::endSegment` (`dom/spanner.cpp:1101-1130`):
///
/// - inside a folded rest (or at its start boundary), `tick2segment` forces
///   the tick to the MMRest start; `prev1(SegmentType::EndBarLine)` kept only
///   at the same tick returns the bar line preceding the folded rest;
/// - at the folded rest end tick, the end segment is the following measure's
///   chord/rest, and `prev1(EndBarLine)` walks the underlying measures whose
///   last bar line was moved onto the MMRest (`measurelayout.cpp:243-275`):
///   no bar line is found at that tick, so the segment stays the following
///   chord/rest and `x = next chord/rest - spatium`.
pub(crate) fn hairpin_end_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    start_tick: Tick,
    end_tick: Tick,
) -> Option<HairpinAnchor> {
    let legacy = || end_anchor_in(score, atoms, end_tick);
    if let Some(index) = atom_ending_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            if let Some(next) = atoms.get(index + 1) {
                if let Some(anchor) = first_chord_rest(score, next) {
                    if !precedes_start(atoms, score, &anchor, start_tick) {
                        return Some(anchor);
                    }
                }
            }
            return legacy();
        }
    }
    if let Some(index) = atom_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            if let Some(anchor) = bar_before_atom(atoms, index) {
                if !precedes_start(atoms, score, &anchor, start_tick) {
                    return Some(anchor);
                }
            }
            return legacy();
        }
    }
    legacy()
}

/// `Pedal::linePos(Grip::END)` (`dom/pedal.cpp:299-318`): when the end
/// segment's rtick is zero, `prev1(SegmentType::EndBarLine)` is kept without a
/// tick test. Inside the folded rest the end segment is its first chord/rest
/// (rtick 0); at the folded rest end tick it is the following measure's
/// chord/rest (rtick 0) and `prev1` reaches the bar line before the folded
/// rest through the underlying measures. Both therefore anchor on the bar
/// line preceding the folded rest.
pub(crate) fn pedal_end_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    start_tick: Tick,
    end_tick: Tick,
) -> Option<HairpinAnchor> {
    let legacy = || end_anchor_in(score, atoms, end_tick);
    let ending_folded =
        atom_ending_at_tick(atoms, score, end_tick).filter(|&i| is_folded(&atoms[i]));
    let inside_folded = atom_at_tick(atoms, score, end_tick).filter(|&i| is_folded(&atoms[i]));
    if let Some(index) = ending_folded.or(inside_folded) {
        if let Some(anchor) = bar_before_atom(atoms, index) {
            if !precedes_start(atoms, score, &anchor, start_tick) {
                return Some(anchor);
            }
        }
        return legacy();
    }
    legacy()
}

/// `Trill::trillLinePos(Grip::END)` (`dom/trill.cpp:266-335`): starting from
/// the end segment, `prev1MM()` is followed while segments share the tick.
/// Inside a folded rest the end segment is forced to the folded measure's
/// first rest, and `prev1MM()` reaches the previous displayed measure's bar
/// line at the same tick; at the folded rest end tick it reaches the folded
/// measure's own end bar line.
pub(crate) fn trill_end_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    start_tick: Tick,
    end_tick: Tick,
) -> Option<HairpinAnchor> {
    let legacy = || end_anchor_in(score, atoms, end_tick);
    if let Some(index) = atom_ending_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            return legacy();
        }
    }
    if let Some(index) = atom_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            if let Some(anchor) = bar_before_atom(atoms, index) {
                if !precedes_start(atoms, score, &anchor, start_tick) {
                    return Some(anchor);
                }
            }
            return legacy();
        }
    }
    legacy()
}

/// `Ottava::linePos(Grip::END)` (`dom/ottava.cpp:430-462`): `endElement()` is
/// `Score::findChordRestEndingBeforeTickInStaff` (`dom/score.cpp:4588-4648`),
/// which returns the folded MMRest when the tick is strictly after the folded
/// rest start and at most its end tick (`:4610-4619`). The reference then
/// draws the ottava text alone: line and hook are not kept. The exact reason
/// the x coordinate falls before the text is not proved here; the observed
/// rule is measured against MuseScore 4.7.4 (see `docs/agents/engraving.md`
/// § 126).
pub(crate) fn ottava_ends_in_folded_rest(
    score: &Score,
    atoms: &[MeasureAtom],
    end_tick: Tick,
) -> bool {
    if let Some(index) = atom_ending_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            return true;
        }
    }
    if let Some(index) = atom_at_tick(atoms, score, end_tick) {
        if is_folded(&atoms[index]) {
            if let Some((start, _, _)) = atom_span(score, &atoms[index]) {
                return end_tick > start;
            }
        }
    }
    false
}
