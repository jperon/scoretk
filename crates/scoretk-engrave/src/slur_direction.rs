// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/slurtielayout.cpp:2566-2636`
// (`SlurTieLayout::computeUp(Slur*)`) and `:2902-2943`
// (`isDirectionMixture`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C)
// MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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
// <https://www.gnu.org/licenses/>.

//! The automatic direction of a slur.
//!
//! Not ported: the drum staff and cross-system `computeUp` calls
//! (`:2589-2598`, `:2934-2937`), which only refresh stems this engraver
//! already knows before any system exists.

use alloc::collections::{BTreeMap, BTreeSet};

use crate::atoms::{Atom, ChordAtom, MeasureAtom};
use crate::curves::{stem_key, BeamedStems};

/// A chord or rest a slur starts or ends on: the measure ordinal and the index
/// of its event there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlurEnd {
    pub measure: usize,
    pub event: usize,
}

/// The chords of the beams spanning two staves, `Beam::cross()`: their chords
/// do not share one `staffMove` (`beamlayout.cpp:228`).
pub(crate) fn cross_beamed(
    atoms: &[MeasureAtom],
    syllabic_beams: bool,
) -> BTreeSet<(u32, u8, u32, bool)> {
    let events: alloc::vec::Vec<(i32, &Atom)> = atoms
        .iter()
        .flat_map(|atom| atom.events.iter().map(|event| (0, event)))
        .collect();
    let mut cross = BTreeSet::new();
    for beam in crate::layout::drawn_beams(&events, syllabic_beams) {
        let mut moves = BTreeMap::new();
        for &index in &beam.chords {
            let event = events[index].1;
            if let Some(note) = event.chord.as_ref().and_then(|c| c.notes.first()) {
                moves.insert(stem_key(note.id), event.staff_move);
            }
        }
        if moves.values().min() != moves.values().max() {
            cross.extend(moves.into_keys());
        }
    }
    cross
}

fn event_at(atoms: &[MeasureAtom], end: SlurEnd) -> Option<&Atom> {
    atoms
        .iter()
        .find(|atom| atom.ordinal == end.measure)?
        .events
        .get(end.event)
}

/// `Chord::parentItem()` of a grace chord: the next main chord of its voice.
/// A main chord or a rest is its own segment's element.
fn main_of(atoms: &[MeasureAtom], end: SlurEnd) -> SlurEnd {
    let Some(atom) = atoms.iter().find(|atom| atom.ordinal == end.measure) else {
        return end;
    };
    let Some(event) = atom.events.get(end.event).filter(|event| event.grace) else {
        return end;
    };
    atom.events
        .iter()
        .enumerate()
        .skip(end.event + 1)
        .find(|(_, other)| !other.grace && other.voice == event.voice && other.chord.is_some())
        .map_or(end, |(index, _)| SlurEnd {
            measure: end.measure,
            event: index,
        })
}

/// `ChordRest::up()` (`dom/chordrest.h:197-203`): the stem a beam leaves a
/// chord, or for a rest the direction of its beam, else `true`
/// (`ChordLayout::computeUp(ChordRest*)`, `chordlayout.cpp:1608-1623`).
fn up_of(event: &Atom, turned: &BeamedStems) -> bool {
    match &event.chord {
        Some(chord) => chord_up(chord, turned),
        None => turned.get(&stem_key(event.id)).copied().unwrap_or(true),
    }
}

fn chord_up(chord: &ChordAtom, turned: &BeamedStems) -> bool {
    chord
        .notes
        .first()
        .and_then(|note| turned.get(&stem_key(note.id)).copied())
        .unwrap_or(chord.stem_up)
}

/// `Chord::isGraceBefore()` / `isGraceAfter()` (`chordrest.cpp:778-792`):
/// `Some(true)` before, `Some(false)` after, `None` for a main chord.
fn grace_before(chord: &ChordAtom) -> Option<bool> {
    chord
        .notes
        .first()
        .and_then(|note| note.id.grace)
        .map(|grace| grace.before)
}

/// The polyphony test (`slurtielayout.cpp:2609-2618`): `hasVoices` from the
/// slur start to the end of its last chord, measure by measure.
fn multiple_voices(atoms: &[MeasureAtom], start: SlurEnd, end: SlurEnd) -> bool {
    let from = event_at(atoms, main_of(atoms, start)).map_or(0, |event| event.tick);
    let to = event_at(atoms, main_of(atoms, end)).map_or(i32::MAX, |main| {
        let length = event_at(atoms, end)
            .filter(|event| event.grace)
            .and_then(|event| event.chord.as_ref())
            .map_or(main.ticks, |chord| {
                crate::atoms::duration_ticks(chord.duration, chord.dots)
            });
        main.tick + length
    });
    atoms
        .iter()
        .filter(|atom| atom.ordinal >= start.measure && atom.ordinal <= end.measure)
        .any(|atom| {
            let spans = atom.events.iter().filter_map(crate::voices::atom_span);
            crate::voices::has_voices(
                spans,
                if atom.ordinal == start.measure {
                    from
                } else {
                    0
                },
                if atom.ordinal == end.measure {
                    to
                } else {
                    i32::MAX
                },
            )
        })
}

/// `isDirectionMixture(c1, c2)` (`slurtielayout.cpp:2902-2943`). `same_staff`
/// with the two voices stands for `c1->track() == c2->track()`.
fn is_direction_mixture(
    atoms: &[MeasureAtom],
    turned: &BeamedStems,
    start: SlurEnd,
    end: SlurEnd,
    same_staff: bool,
) -> bool {
    let (Some(first), Some(last)) = (event_at(atoms, start), event_at(atoms, end)) else {
        return false;
    };
    let (Some(c1), Some(c2)) = (&first.chord, &last.chord) else {
        return false;
    };
    if !same_staff || first.voice != last.voice {
        return false;
    }
    let up = chord_up(c1, turned);
    if c2.grace && chord_up(c2, turned) != up {
        return true;
    }
    let main1 = main_of(atoms, start);
    let main2 = main_of(atoms, end);
    if grace_before(c1) == Some(true) && grace_before(c2) == Some(false) && main1 == main2 {
        let parent = event_at(atoms, main1).and_then(|event| event.chord.as_ref());
        // A whole note or longer has no stem.
        if parent.is_some_and(|chord| chord.duration >= 2 && chord_up(chord, turned) != up) {
            return true;
        }
    }
    let (Some(from), Some(to)) = (
        event_at(atoms, main1).map(|event| (start.measure, event.tick)),
        event_at(atoms, main2).map(|event| (end.measure, event.tick)),
    ) else {
        return false;
    };
    // A slur from a grace note, or to a grace note before, does not look at
    // the main chord it ends on.
    let skip_last = c1.grace || grace_before(c2) == Some(true);
    atoms.iter().any(|atom| {
        atom.events.iter().any(|event| {
            let at = (atom.ordinal, event.tick);
            event.voice == first.voice
                && !event.grace
                && at >= from
                && (at < to || (at == to && !skip_last))
                && event
                    .chord
                    .as_ref()
                    .is_some_and(|chord| chord_up(chord, turned) != up)
        })
    })
}

/// `SlurTieLayout::computeUp(Slur*)` with `DirectionV::AUTO`
/// (`slurtielayout.cpp:2570-2636`): `true` puts the slur above.
pub(crate) fn slur_up(
    atoms: &[MeasureAtom],
    turned: &BeamedStems,
    cross: &BTreeSet<(u32, u8, u32, bool)>,
    start: SlurEnd,
    end: SlurEnd,
    same_staff: bool,
) -> bool {
    let (Some(first), Some(last)) = (event_at(atoms, start), event_at(atoms, end)) else {
        return true;
    };
    let chord1 = first.chord.as_ref();
    if chord1
        .and_then(|chord| chord.notes.first())
        .is_some_and(|note| cross.contains(&stem_key(note.id)))
    {
        return true;
    }
    let opposite = !up_of(first, turned);
    let Some(chord1) = chord1 else {
        return opposite;
    };
    if multiple_voices(atoms, start, end) {
        return !(first.voice > 0 || last.voice > 0);
    }
    if last.chord.is_none() {
        return opposite;
    }
    // `chord2 != chord1->parentItem()`: a grace note slurred to its own main
    // chord keeps the side opposite its stem.
    let own_main = chord1.grace && end == main_of(atoms, start);
    if !own_main && is_direction_mixture(atoms, turned, start, end, same_staff) {
        return true;
    }
    opposite
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::atoms::{AtomKind, NoteAtom};
    use crate::identity::NoteIdentity;

    /// A quarter of voice 1; `rank` names it, a `None` stem is a rest.
    fn event(rank: usize, tick: i32, stem_up: Option<bool>, grace: bool) -> Atom {
        let id = if grace {
            NoteIdentity::grace(0, 0, 0, rank, 0, 0, true)
        } else {
            NoteIdentity::note(0, 0, 0, rank, 0)
        };
        let mut atom = Atom::simple(
            0,
            AtomKind::Rest {
                duration: 2,
                dots: 0,
                measure: false,
            },
        );
        if let Some(stem_up) = stem_up {
            atom.kind = AtomKind::Chord;
            atom.chord = Some(ChordAtom {
                duration: 2,
                dots: 0,
                grace,
                slash: false,
                stem_up,
                stem_len: 0,
                notes: alloc::vec![NoteAtom {
                    hidden: false,
                    spelling: (14, 60),
                    line: 4,
                    head: "noteheadBlack",
                    accidental: None,
                    accidental_bracket: Default::default(),
                    accidental_x: None,
                    id,
                    parentheses: false,
                    dot_offset: 0,
                }],
                shared_head: false,
                note_parens: Vec::new(),
            });
        }
        atom.id = id;
        atom.grace = grace;
        atom.tick = if grace { 0 } else { tick };
        atom.ticks = if grace { 0 } else { 480 };
        atom
    }

    /// The side of a slur between the events `from` and `to` of one measure.
    fn side(events: Vec<Atom>, from: usize, to: usize) -> bool {
        let atoms = [MeasureAtom {
            ordinal: 0,
            events,
            ..Default::default()
        }];
        let end = |event| SlurEnd { measure: 0, event };
        slur_up(
            &atoms,
            &BeamedStems::new(),
            &BTreeSet::new(),
            end(from),
            end(to),
            true,
        )
    }

    fn chords(stems: &[bool]) -> Vec<Atom> {
        stems
            .iter()
            .enumerate()
            .map(|(rank, &up)| event(rank, rank as i32 * 480, Some(up), false))
            .collect()
    }

    #[test]
    fn without_mixture_the_slur_is_opposite_the_first_stem() {
        assert!(side(chords(&[false, false, false]), 0, 2));
        assert!(!side(chords(&[true, true, true]), 0, 2));
    }

    #[test]
    fn mixed_stems_put_the_slur_above() {
        // Three up stems against one down: the majority does not count.
        assert!(side(chords(&[true, true, false, true]), 0, 3));
        // A chord after the end is not looked at.
        assert!(!side(chords(&[true, true, false]), 0, 1));
    }

    #[test]
    fn a_grace_note_slurred_to_its_main_note_opposes_its_own_stem() {
        let events = alloc::vec![
            event(0, 0, Some(true), true),
            event(1, 0, Some(false), false),
        ];
        assert!(!side(events, 0, 1));
    }

    #[test]
    fn a_grace_note_slurred_further_sees_the_mixture() {
        let events = |main_up| {
            alloc::vec![
                event(0, 0, Some(true), true),
                event(1, 0, Some(main_up), false),
                event(2, 480, Some(false), false),
            ]
        };
        assert!(side(events(false), 0, 2));
        // The last main chord itself is not looked at (`:2918-2922`).
        assert!(!side(events(true), 0, 2));
    }

    #[test]
    fn a_slur_from_a_rest_goes_below() {
        // An unbeamed rest keeps `up = true` (`chordlayout.cpp:1620`).
        let events = alloc::vec![event(0, 0, None, false), event(1, 480, Some(false), false)];
        assert!(!side(events, 0, 1));
    }
}
