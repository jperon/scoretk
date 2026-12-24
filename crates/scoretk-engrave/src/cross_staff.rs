// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/note.cpp` (`updateRelLine`),
// `dom/chord.cpp` (`cmdUpdateNotes`),
// `rendering/score/chordlayout.cpp` (`computeUp`, `layoutChords1`),
// `rendering/score/beamlayout.cpp` (`layout1`) and
// `rendering/score/systemlayout.cpp` (`createSkylines`, staff hiding) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Chords drawn on another staff of their part (`ChordRest::staffMove()`).
//!
//! The atom stays in its own staff's list, which keeps its voice, beam,
//! curves and identity; its note lines are expressed against the clef of the
//! staff it is drawn on (`vStaffIdx`) and the page pass offsets it there.
//! Segment widths are still those of the staff the chord belongs to.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::model::{AccidentalState, AccidentalType, ClefType, Score, SegmentItem};

use crate::atoms::{self, Atom, AtomKind, MeasureAtom};
use crate::breaking::SystemPlan;
use crate::display::{DisplayItem, DisplayList};
use crate::skyline::Skyline;
use crate::staffs::StaffInfo;
use crate::PageSpec;

/// Turns every `staff_move` of the atoms, a model staff offset, into an
/// offset between engraved staves, and lays the moved chords out for their
/// destination staff. A move to a missing, hidden or foreign staff is
/// cancelled, as `ChordRest::checkStaffMoveValidity`
/// (`chordrest.cpp:1297-1333`) does.
pub(crate) fn resolve(score: &Score, staffs: &[StaffInfo], all: &mut [Vec<MeasureAtom>]) {
    let mut moved: Vec<(usize, usize, usize)> = Vec::new();
    for (staff, measures) in all.iter_mut().enumerate() {
        for (measure, atom) in measures.iter_mut().enumerate() {
            for index in 0..atom.events.len() {
                let event = &atom.events[index];
                if event.staff_move == 0 {
                    continue;
                }
                let model = staffs[staff].index as isize + isize::from(event.staff_move);
                let destination = staffs.iter().position(|info| {
                    info.index as isize == model && info.part == staffs[staff].part
                });
                let Some(destination) = destination.filter(|_| event.chord.is_some()) else {
                    atom.events[index].staff_move = 0;
                    continue;
                };
                move_chord(score, staffs, staff, destination, atom, index);
                moved.push((destination, measure, index));
            }
        }
    }
    respell(all, &moved);
    collide(all, &moved);
}

/// Clef in force on a model staff at `tick` (1/480 quarters) of a measure.
fn clef_at(score: &Score, staff: usize, measure: usize, tick: i32) -> ClefType {
    let mut clef = atoms::initial_clef(score, staff, measure)
        .or_else(|| atoms::state_before(score, staff, measure).clef)
        .or_else(|| score.staves.get(staff).map(|s| s.default_clef.transposed))
        .unwrap_or(ClefType::G);
    let Some(source) = score.measures.get(measure) else {
        return clef;
    };
    for segment in &source.segments {
        if !segment.kind.is_clef_type()
            || (segment.tick - source.start_tick).ticks(1920) as i32 > tick
        {
            continue;
        }
        for (track, item) in segment.iter_elements() {
            if let SegmentItem::Clef(new) = item {
                if track.staff().index() == staff {
                    clef = new.transposed;
                }
            }
        }
    }
    clef
}

fn move_chord(
    score: &Score,
    staffs: &[StaffInfo],
    staff: usize,
    destination: usize,
    atom: &mut MeasureAtom,
    index: usize,
) {
    let tick = atom.events[index].tick;
    let measure = atom.ordinal;
    // `Note::updateRelLine` (`note.cpp:2905-2933`): the clef of `vStaffIdx`.
    let bottom =
        |info: usize| atoms::bottom_line_note(clef_at(score, staffs[info].index, measure, tick));
    // `line = 8 - (diatonic - bottom)`.
    let delta = bottom(destination) - bottom(staff);
    let start = atom.events[index].tick;
    let end = start + atom.events[index].ticks;
    // `computeUp` (`chordlayout.cpp:1547-1605`): explicit direction, then
    // the voices of the chord's own staff, then the direction of the move.
    let voices = crate::voices::has_voices(
        atom.events
            .iter()
            .map(|e| (e.voice, e.tick, e.tick + e.ticks)),
        start,
        end,
    );
    let event = &mut atom.events[index];
    event.staff_move = (destination as isize - staff as isize) as i8;
    let (grace, beams, beam_mode, voice, stem) = (
        event.grace,
        event.beams,
        event.beam_mode,
        event.voice,
        event.stem_dir,
    );
    let down_move = event.staff_move > 0;
    let Some(chord) = event.chord.as_mut() else {
        return;
    };
    for note in &mut chord.notes {
        note.line += delta;
    }
    // Grace notes keep the direction `grace.rs` gave them.
    if grace {
        return;
    }
    chord.stem_up = match stem {
        Some(direction) => direction == scoretk_core::model::StemDirection::Up,
        None if voices => voice.is_multiple_of(2),
        None => down_move,
    };
    let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
    let heads: Vec<&str> = chord.notes.iter().map(|note| note.head).collect();
    let beamed = beams > 0
        && !matches!(
            beam_mode,
            scoretk_core::model::BeamMode::Auto | scoretk_core::model::BeamMode::None
        );
    chord.stem_len =
        atoms::stem_length(&lines, &heads, chord.stem_up, chord.duration, beams, beamed);
}

/// `Chord::cmdUpdateNotes` (`chord.cpp:1140-1215`): the accidental state of a
/// staff takes the notes whose `vStaffIdx` it is. The stored signs are kept,
/// except where that membership changes the answer.
fn respell(all: &mut [Vec<MeasureAtom>], moved: &[(usize, usize, usize)]) {
    let mut measures: Vec<usize> = moved.iter().map(|entry| entry.1).collect();
    measures.sort_unstable();
    measures.dedup();
    for measure in measures {
        // `(staff, event, note)` against the staff's own chords, then
        // against the chords drawn on it.
        let mut own = BTreeMap::new();
        let mut drawn = BTreeMap::new();
        for staff in 0..all.len() {
            walk(all, staff, measure, false, &mut own);
            walk(all, staff, measure, true, &mut drawn);
        }
        for (&(staff, index, note), &after) in &drawn {
            if own.get(&(staff, index, note)) == Some(&after) {
                continue;
            }
            if let Some(chord) = all[staff][measure].events[index].chord.as_mut() {
                chord.notes[note].accidental = after.and_then(atoms::accidental_name);
            }
        }
    }
}

type Signs = BTreeMap<(usize, usize, usize), Option<AccidentalType>>;

/// One staff's accidentals over a measure, in segment then track order.
fn walk(all: &[Vec<MeasureAtom>], staff: usize, measure: usize, drawn: bool, signs: &mut Signs) {
    let mut members: Vec<(u16, usize, u32, usize)> = Vec::new();
    for (source, measures) in all.iter().enumerate() {
        for (index, event) in measures[measure].events.iter().enumerate() {
            let on = if drawn {
                source as isize + isize::from(event.staff_move)
            } else {
                source as isize
            };
            if on == staff as isize && event.chord.is_some() {
                members.push((event.segment, source, event.voice, index));
            }
        }
    }
    members.sort_unstable();
    let mut state = AccidentalState::new(all[staff][measure].key_fifths);
    for (_, source, _, index) in members {
        let Some(chord) = &all[source][measure].events[index].chord else {
            continue;
        };
        for (note, atom) in chord.notes.iter().enumerate() {
            let sign = state.check(atom.spelling.0, atom.spelling.1);
            signs.insert((source, index, note), sign);
        }
    }
}

/// `layoutChords1` (`chordlayout.cpp:1653-2300`) works on the chords whose
/// `vStaffIdx` is the staff: the moved ones collide there.
fn collide(all: &mut [Vec<MeasureAtom>], moved: &[(usize, usize, usize)]) {
    // The source of each entry is found again through `staff_move`.
    let mut done: Vec<(usize, usize, u16)> = Vec::new();
    for &(destination, measure, _) in moved {
        let mut segments: Vec<u16> = Vec::new();
        let arrivals = |all: &[Vec<MeasureAtom>]| {
            let mut found = Vec::new();
            for (staff, measures) in all.iter().enumerate() {
                for (index, event) in measures[measure].events.iter().enumerate() {
                    if event.staff_move != 0
                        && !event.grace
                        && staff as isize + isize::from(event.staff_move) == destination as isize
                    {
                        found.push((staff, index, event.segment));
                    }
                }
            }
            found
        };
        let moved_in = arrivals(all);
        for &(_, _, segment) in &moved_in {
            if !done.contains(&(destination, measure, segment)) {
                done.push((destination, measure, segment));
                segments.push(segment);
            }
        }
        for segment in segments {
            let own = all[destination][measure]
                .events
                .iter()
                .enumerate()
                .filter(|(_, event)| {
                    event.segment == segment
                        && event.staff_move == 0
                        && !event.grace
                        && event.chord.is_some()
                })
                .map(|(index, _)| (destination, index))
                .collect::<Vec<_>>();
            let mut members = own.clone();
            members.extend(
                moved_in
                    .iter()
                    .filter(|entry| entry.2 == segment)
                    .map(|&(staff, index, _)| (staff, index)),
            );
            let chords = |list: &[(usize, usize)]| {
                list.iter()
                    .filter_map(|&(staff, index)| {
                        all[staff][measure].events[index]
                            .chord
                            .as_ref()
                            .map(atoms::collision_chord)
                    })
                    .collect::<Vec<_>>()
            };
            // The staff's own voices already carry their mutual offsets.
            let before = atoms::voice_collision_offsets(&chords(&own));
            let after = atoms::voice_collision_offsets(&chords(&members));
            for (position, &(staff, index)) in members.iter().enumerate() {
                all[staff][measure].events[index].x +=
                    after[position] - before.get(position).copied().unwrap_or(0);
            }
        }
    }
}

/// Whether a system draws moved chords on this engraved staff.
pub(crate) fn receives(all: &[Vec<MeasureAtom>], staff: usize, first: usize, count: usize) -> bool {
    all.iter().enumerate().any(|(source, measures)| {
        measures.iter().skip(first).take(count).any(|atom| {
            atom.events.iter().any(|event| {
                event.staff_move != 0
                    && source as isize + isize::from(event.staff_move) == staff as isize
            })
        })
    })
}

/// The direction `Beam::layout1` (`beamlayout.cpp:135-330`) gives a beam with
/// moved chords and no explicit direction: all moved alike, toward the move;
/// mixed, down when a chord goes to a lower staff, up when one goes above.
pub(crate) fn beam_up(events: &[(i32, &Atom)], chords: &[usize]) -> Option<bool> {
    let moves = chords.iter().map(|&index| events[index].1.staff_move);
    let min = moves.clone().min()?;
    let max = moves.max()?;
    if min == 0 && max == 0 {
        None
    } else if min == max {
        Some(min > 0)
    } else {
        Some(max <= 0)
    }
}

/// One staff's atoms with every moved chord offset to the staff it is drawn
/// on in this system; `None` when the system has none.
pub(crate) fn place_offsets(
    atoms: &[MeasureAtom],
    staffs: &[StaffInfo],
    staff: usize,
    position: usize,
    visible: &[usize],
    offsets: &[i32],
    system: &SystemPlan,
) -> Option<Vec<MeasureAtom>> {
    let range = system.first..system.first + system.count;
    if !atoms[range.clone()]
        .iter()
        .any(|atom| atom.events.iter().any(|event| event.staff_move != 0))
    {
        return None;
    }
    let mut placed = atoms.to_vec();
    let mag = staffs[staff].mag.max(1);
    for atom in &mut placed[range] {
        for event in &mut atom.events {
            if event.staff_move == 0 || !matches!(event.kind, AtomKind::Chord) {
                continue;
            }
            let destination = staff as isize + isize::from(event.staff_move);
            match visible.iter().position(|&v| v as isize == destination) {
                Some(to) => {
                    let offset = offsets[to] - offsets[position];
                    // The staff pass scales the items around their own staff.
                    event.dy = (i64::from(offset) * 1024 / i64::from(mag)) as i32;
                }
                None => event.staff_move = 0,
            }
        }
    }
    Some(placed)
}

/// Items drawn from one staff's atoms that are not part of its ink.
#[derive(Clone, Debug)]
pub(crate) struct Moved {
    pub(crate) items: Range<usize>,
    /// Engraved staves between the source and the staff the ink belongs to;
    /// `None` when it belongs to no skyline.
    pub(crate) move_by: Option<i8>,
}

/// A `Moved` range of the page, between two positions of one system.
#[derive(Clone, Debug)]
pub(crate) struct PlacedMoved {
    items: Range<usize>,
    from: usize,
    to: Option<usize>,
}

impl Moved {
    pub(crate) fn shifted(
        &self,
        start: usize,
        position: usize,
        staff: usize,
        visible: &[usize],
    ) -> PlacedMoved {
        PlacedMoved {
            items: start + self.items.start..start + self.items.end,
            from: position,
            to: self.move_by.and_then(|by| {
                visible
                    .iter()
                    .position(|&v| v as isize == staff as isize + isize::from(by))
            }),
        }
    }
}

/// The items of a staff's range that count in its own skyline: an element is
/// added to the skyline of its `vStaffIdx` (`systemlayout.cpp:1609-1724`).
pub(crate) fn own_items<'a>(
    items: &'a [DisplayItem],
    range: Range<usize>,
    moved: &[PlacedMoved],
) -> Cow<'a, [DisplayItem]> {
    let away = |index: usize| moved.iter().any(|entry| entry.items.contains(&index));
    if !range.clone().any(away) {
        return Cow::Borrowed(&items[range]);
    }
    Cow::Owned(
        range
            .filter(|&index| !away(index))
            .map(|index| items[index])
            .collect(),
    )
}

/// Adds to a staff's skyline the ink other staves draw on it.
pub(crate) fn merge_moved(
    skyline: &mut Skyline,
    out: &DisplayList,
    moved: &[PlacedMoved],
    position: usize,
    staff_y: i32,
    spec: &PageSpec,
    include_lyrics: bool,
) {
    for entry in moved {
        if entry.to == Some(position) && entry.from != position {
            skyline.merge(crate::layout::skyline_from_items(
                &out.items[entry.items.clone()],
                out,
                staff_y,
                spec,
                include_lyrics,
            ));
        }
    }
}
