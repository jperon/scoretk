// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp:2597-2685` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! The key signature a system header takes over.
//!
//! `MeasureLayout::addHeaderKeySig` (`measurelayout.cpp:2597-2685`) looks for
//! the key signature segment at the start of the measure and *reuses* it as
//! the header: a key change falling on the first measure of a system is drawn
//! once, in the header, not once more after it.

use crate::atoms::{AtomKind, MeasureAtom};

/// Removes the key signature of segment `segment` (the measure-start one)
/// from a measure about to receive a system header, and closes the room it
/// had reserved. Every staff of the measure shares the segment grid, so this
/// applies to staves whose key did not change as well.
pub(crate) fn drop_start_key(atom: &mut MeasureAtom, segment: u16) {
    atom.events
        .retain(|event| event.segment != segment || !matches!(event.kind, AtomKind::KeySig { .. }));
    // On a start-repeat measure whose next segment is the first chord/rest,
    // the gap after the key signature also holds the start-repeat bar line's
    // width (`measurelayout.cpp:1102-1117`, `paddingtable.cpp:127,131`).
    // Removing the key signature must leave the chord where it would stand
    // without the written key, not erase the repeat bar's own room.
    if atom.start_bar.0 == 4
        && atom
            .events
            .iter()
            .find(|event| {
                matches!(
                    event.kind,
                    AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
                )
            })
            .is_some_and(|event| Some(event.segment) == segment.checked_add(1))
    {
        if let Some(target) = atom.start_repeat_chord_x {
            move_following_to(atom, segment, target);
            return;
        }
    }
    close_room(atom, segment);
}

/// Removes the room before the emptied segment and puts the following
/// segments at `target` instead of at the empty segment's base.
fn move_following_to(atom: &mut MeasureAtom, segment: u16, target: i32) {
    let index = usize::from(segment);
    if atom.segment_bases.get(index).is_none() {
        return;
    }
    let next = atom
        .segment_bases
        .get(index + 1)
        .copied()
        .unwrap_or(atom.width);
    let delta = next - target;
    for base in atom.segment_bases.iter_mut().skip(index + 1) {
        *base -= delta;
    }
    for event in &mut atom.events {
        if event.segment > segment && event.segment != u16::MAX {
            event.x -= delta;
        }
    }
    for direction in &mut atom.directions {
        if direction.segment > segment {
            direction.x -= delta;
        }
    }
    atom.width -= delta;
}

/// Gives back the room of an emptied segment: what follows moves up.
pub(crate) fn close_room(atom: &mut MeasureAtom, segment: u16) {
    let index = usize::from(segment);
    let Some(&base) = atom.segment_bases.get(index) else {
        return;
    };
    let next = atom
        .segment_bases
        .get(index + 1)
        .copied()
        .unwrap_or(atom.width);
    let delta = next - base;
    for base in atom.segment_bases.iter_mut().skip(index + 1) {
        *base -= delta;
    }
    for event in &mut atom.events {
        if event.segment > segment && event.segment != u16::MAX {
            event.x -= delta;
        }
    }
    for direction in &mut atom.directions {
        if direction.segment > segment {
            direction.x -= delta;
        }
    }
    atom.width -= delta;
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::atoms::{AtomKind, MeasureAtom};
    use crate::layout::PageSpec;
    use alloc::vec::Vec;
    use scoretk_core::model::{
        Clef, ClefType, Duration, Fraction, Key, KeySig, Measure, Part, Score, Segment,
        SegmentItem, SegmentType, Staff, Track,
    };

    /// One staff, one rest per measure, in `keys[n]` for measure `n` (a key
    /// signature only where it changes); `breaks` lists the measures ending a
    /// system.
    pub(crate) fn keyed_score(keys: &[Key], breaks: &[usize]) -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        for (index, &key) in keys.iter().enumerate() {
            let tick = Fraction::new(index as i64, 1);
            let mut measure = Measure::new(index, tick, Fraction::new(1, 1));
            if index == 0 {
                let mut segment = Segment::new(SegmentType::HeaderClef, tick, 1);
                segment.set_element(
                    Track::from_raw(0),
                    SegmentItem::Clef(Clef::new(ClefType::G)),
                );
                measure.add_segment(segment);
            }
            if index == 0 || keys[index - 1] != key {
                let mut segment = Segment::new(SegmentType::KeySig, tick, 1);
                segment.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
                measure.add_segment(segment);
            }
            let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
            segment.set_element(
                Track::from_raw(0),
                SegmentItem::ChordRest(scoretk_core::model::ChordRest::rest(Duration::whole())),
            );
            measure.add_segment(segment);
            measure.line_break = breaks.contains(&index);
            score.add_measure(measure);
        }
        score
    }

    /// Atoms of the first staff after breaking.
    pub(crate) fn broken(score: &Score) -> Vec<MeasureAtom> {
        let atoms = crate::atoms::compute_with_options(score, &Default::default());
        let (_, mut atoms) =
            crate::breaking::compute_with_atoms(&atoms, &PageSpec::default(), &[], false);
        atoms.swap_remove(0)
    }

    fn keys(atom: &MeasureAtom) -> Vec<(i8, i8)> {
        atom.events
            .iter()
            .filter_map(|event| match event.kind {
                AtomKind::KeySig {
                    fifths,
                    prev_fifths,
                    ..
                } => Some((fifths, prev_fifths)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_key_change_opening_a_system_is_drawn_once() {
        let atoms = broken(&keyed_score(&[Key::C, Key::G], &[0]));
        assert_eq!(keys(&atoms[1]), [(1, 1)]);
        // The room of the absorbed signature is given back: the rest stands
        // where it would in a measure without key change.
        let same = broken(&keyed_score(&[Key::G, Key::G], &[0]));
        assert_eq!(atoms[1].segment_bases.last(), same[1].segment_bases.last());
        assert_eq!(atoms[1].width, same[1].width);
    }

    #[test]
    fn a_key_change_inside_a_system_stays_in_its_measure() {
        let atoms = broken(&keyed_score(&[Key::C, Key::G], &[]));
        assert_eq!(keys(&atoms[1]), [(1, 0)]);
    }
}
