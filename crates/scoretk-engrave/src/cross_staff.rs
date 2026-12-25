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
//!
//! The beam of a group drawn on two staves (`BeamBase::cross`) is laid out
//! here too: `BeamTremoloLayout::calculateAnchorsCross`
//! (`beamtremololayout.cpp:784-1100`) for the primary beam,
//! `BeamLayout::createBeamSegment` and `createBeamletSegment`
//! (`beamlayout.cpp:1165-1345`) for the others.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::model::{AccidentalState, AccidentalType, ClefType, Score, SegmentItem};

use crate::atoms::{self, Atom, AtomKind, MeasureAtom};
use crate::beam_anchors::max_beam_slope;
use crate::breaking::SystemPlan;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{
    beam_anchor_x, beam_stem_x, calc_beam_breaks, is_beamlet_before, staff_x, DrawnBeam, BEAM_DIST,
    MIN_STEM_LENGTHS,
};
use crate::skyline::Skyline;
use crate::staffs::StaffInfo;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};
use crate::PageSpec;

/// Turns every `staff_move` of the atoms, a model staff offset, into an
/// offset between engraved staves, and lays the moved chords out for their
/// destination staff. A move to a missing, hidden or foreign staff is
/// cancelled, as `ChordRest::checkStaffMoveValidity`
/// (`chordrest.cpp:1297-1333`) does.
pub(crate) fn resolve(score: &Score, staffs: &[StaffInfo], all: &mut [Vec<MeasureAtom>]) {
    let strokes = Strokes::from_style(&score.engraving.style);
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
    collide(all, &moved, strokes);
    restack(score, all, &moved);
}

/// `layoutAccidentals` works on the chords drawn on a staff
/// (`chordlayout.cpp:2262-2295`): stacks again the measures that moved chords
/// touch, from their respelled signs.
fn restack(score: &Score, all: &mut [Vec<MeasureAtom>], moved: &[(usize, usize, usize)]) {
    let mut measures: Vec<usize> = moved.iter().map(|entry| entry.1).collect();
    measures.sort_unstable();
    measures.dedup();
    for measure in measures {
        // `(visual staff, segment)` to its `(source staff, event)` chords.
        let mut ticks: BTreeMap<(isize, u16), Vec<(usize, usize)>> = BTreeMap::new();
        for (staff, measures) in all.iter().enumerate() {
            for (index, event) in measures[measure].events.iter().enumerate() {
                if event.chord.is_some() && !event.grace {
                    let drawn = staff as isize + isize::from(event.staff_move);
                    ticks
                        .entry((drawn, event.segment))
                        .or_default()
                        .push((staff, index));
                }
            }
        }
        for members in ticks.into_values() {
            let found = {
                let chords: Vec<_> = members
                    .iter()
                    .filter_map(|&(staff, index)| {
                        let atom = &all[staff][measure];
                        let event = &atom.events[index];
                        let base = atom
                            .segment_bases
                            .get(usize::from(event.segment))
                            .copied()
                            .unwrap_or(event.x);
                        event.chord.as_ref().map(|chord| (event.x - base, chord))
                    })
                    .collect();
                crate::accidentals::positions(&chords, &score.engraving.style)
            };
            for (&(staff, index), positions) in members.iter().zip(&found) {
                if let Some(chord) = all[staff][measure].events[index].chord.as_mut() {
                    crate::accidentals::apply(chord, positions);
                }
            }
        }
    }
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
    let beamed = beams > 0
        && !matches!(
            beam_mode,
            scoretk_core::model::BeamMode::Auto | scoretk_core::model::BeamMode::None
        );
    // `ChordLayout::computeUp` (`chordlayout.cpp:1576-1595`): a chord in a
    // beam takes the beam's direction (`computeUpBeamCase`), already resolved
    // before spacing by `atoms` (including cross-staff beams, where
    // `isBelowCrossBeam` decides per chord, `chordrest.cpp:1297-1299`). Only
    // an unbeamed chord falls back to the move direction here.
    if !beamed {
        chord.stem_up = match stem {
            Some(direction) => direction == scoretk_core::model::StemDirection::Up,
            None if voices => voice.is_multiple_of(2),
            None => down_move,
        };
    }
    let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
    let heads: Vec<&str> = chord.notes.iter().map(|note| note.head).collect();
    chord.stem_len = crate::tremolos::stem_length(
        event.tremolo,
        &lines,
        &heads,
        chord.stem_up,
        chord.duration,
        beams,
        beamed,
    );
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
fn collide(all: &mut [Vec<MeasureAtom>], moved: &[(usize, usize, usize)], strokes: Strokes) {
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
            let before = atoms::voice_collision_offsets(&chords(&own), strokes);
            let after = atoms::voice_collision_offsets(&chords(&members), strokes);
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

/// `BeamBase::defaultCrossStaffIdx` (`beambase.cpp:113-117`): the staff
/// boundary of a beam whose chords have moves in `min..=max`, or `None` when
/// they all stay on one staff (`Beam::cross()`,
/// `beamlayout.cpp:228`).
pub(crate) fn cross_index_bounds(min: i8, max: i8) -> Option<i8> {
    let sum = i16::from(min) + i16::from(max);
    (min != max).then(|| (sum + 1).div_euclid(2) as i8)
}

/// `ChordRest::isBelowCrossBeam` (`chordrest.cpp:1297-1299`) and
/// `ChordLayout::computeUpBeamCase` (`chordlayout.cpp:1276-1279`): a chord
/// below a cross beam stems up, one above stems down.
pub(crate) fn cross_beam_chord_up(staff_move: i8, cross: i8) -> bool {
    staff_move >= cross
}

/// The direction `BeamLayout::layout1` (`beamlayout.cpp:237-287`) gives a
/// beam whose chords carry non-zero moves: an explicit direction wins; a
/// beam moved entirely to another staff stems toward that move
/// (`:278-284`); a mixed beam stems down when a chord goes to a lower staff
/// and up when one goes above (`:242-245`).
pub(crate) fn beam_up_for_moved(min: i8, max: i8, explicit: Option<bool>) -> Option<bool> {
    if min == 0 && max == 0 {
        return None;
    }
    if let Some(up) = explicit {
        return Some(up);
    }
    if min == max {
        return Some(min > 0);
    }
    if max > 0 {
        return Some(false);
    }
    Some(true)
}

/// The direction `Beam::layout1` (`beamlayout.cpp:135-330`) gives a beam with
/// moved chords and no explicit direction: all moved alike, toward the move;
/// mixed, down when a chord goes to a lower staff, up when one goes above.
pub(crate) fn beam_up(events: &[(i32, &Atom)], chords: &[usize]) -> Option<bool> {
    let moves = chords.iter().map(|&index| events[index].1.staff_move);
    let min = moves.clone().min()?;
    let max = moves.max()?;
    beam_up_for_moved(min, max, None)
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

impl DrawnBeam {
    /// The stem direction of one chord of the group: toward the beam for a
    /// beam between two staves (`computeUpBeamCase`,
    /// `chordlayout.cpp:1276-1279`), the beam's own otherwise.
    pub(crate) fn stem_up(&self, events: &[(i32, &Atom)], index: usize) -> bool {
        match cross_index(events, &self.chords) {
            Some(cross) if events[index].1.chord.is_some() => events[index].1.staff_move >= cross,
            _ => self.up,
        }
    }
}

/// `BeamBase::defaultCrossStaffIdx` (`beambase.cpp:113-117`) of a group on two
/// staves: chords moved at least this far are below the beam.
fn cross_index(events: &[(i32, &Atom)], chords: &[usize]) -> Option<i8> {
    let moves = chords.iter().map(|&index| events[index].1.staff_move);
    let min = moves.clone().min()?;
    let max = moves.max()?;
    cross_index_bounds(min, max)
}

/// Whether the beam of these chords runs between two staves.
pub(crate) fn is_between(events: &[(i32, &Atom)], chords: &[usize]) -> bool {
    cross_index(events, chords).is_some()
}

/// A beam or beamlet, as offsets from the primary beam line.
struct Segment {
    /// Positions in the group.
    from: usize,
    to: usize,
    level: i32,
    above: bool,
    x1: i32,
    x2: i32,
    /// Downward from the primary beam.
    offset: i32,
}

/// The chord of one end of a beam between two staves.
struct Member {
    index: usize,
    up: bool,
    /// Line of the note the stem starts from, on the staff it is drawn on.
    base: i32,
    /// The other extreme line (`Chord::line` is the up note's).
    top: i32,
    bottom: i32,
}

fn member(events: &[(i32, &Atom)], index: usize, cross: i8) -> Option<Member> {
    let chord = events[index].1.chord.as_ref()?;
    let lines = chord.notes.iter().map(|note| note.line);
    let top = lines.clone().min().unwrap_or(4);
    let bottom = lines.max().unwrap_or(4);
    let up = events[index].1.staff_move >= cross;
    Some(Member {
        index,
        up,
        base: if up { bottom } else { top },
        top,
        bottom,
    })
}

/// `y` of a line of the chord's staff, from the top of the group's own staff.
fn line_y(events: &[(i32, &Atom)], index: usize, line: i32) -> i32 {
    events[index].1.dy + line * HALF_SP
}

/// `chordBeamAnchorY` (`beamtremololayout.cpp:1344-1366`).
fn anchor_y(events: &[(i32, &Atom)], member: &Member, strokes: Strokes) -> i32 {
    let event = events[member.index].1;
    let Some(chord) = event.chord.as_ref() else {
        return event.dy;
    };
    let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
    let heads: Vec<&str> = chord.notes.iter().map(|note| note.head).collect();
    let length = crate::tremolos::stem_length(
        event.tremolo,
        &lines,
        &heads,
        member.up,
        chord.duration,
        event.beams,
        true,
    );
    let sign = if member.up { -1 } else { 1 };
    line_y(events, member.index, member.base) + sign * (length - strokes.beam_width / 2)
}

/// One side of the beam: its outer chords and what its inner ones say of the
/// slant.
struct Side {
    first: Option<i32>,
    last: Option<i32>,
    first_line: i32,
    prev_line: Option<i32>,
    /// The innermost line of the middle notes, as seen from the beam.
    middle: Option<i32>,
    second_is_same: bool,
    penultimate_is_same: bool,
    check_next: bool,
}

impl Side {
    fn new() -> Self {
        Side {
            first: None,
            last: None,
            first_line: 0,
            prev_line: None,
            middle: None,
            second_is_same: false,
            penultimate_is_same: false,
            check_next: false,
        }
    }

    /// Takes the next chord of this side; `line` is its up note's and `near`
    /// the line of the note facing the beam.
    fn push(&mut self, line: i32, near: i32, pick: fn(i32, i32) -> i32) {
        let middle = |side: &mut Side| {
            if let Some(previous) = side.prev_line {
                side.middle = Some(side.middle.map_or(previous, |m| pick(m, previous)));
            }
        };
        if self.penultimate_is_same {
            middle(self);
            self.penultimate_is_same = false;
        }
        if self.first.is_none() {
            self.first = Some(near);
            self.first_line = line;
            self.check_next = true;
        } else {
            self.penultimate_is_same = self.prev_line == Some(line);
            if !self.penultimate_is_same {
                middle(self);
            }
            if self.check_next {
                self.second_is_same = line == self.first_line;
                self.check_next = false;
            } else {
                self.prev_line = Some(line);
            }
            self.last = Some(near);
        }
    }

    /// Note interval from the first to the last chord, limited to a quarter
    /// space when a neighbour repeats an end note. `falling` says which
    /// sense the second note's repetition constrains.
    fn slant(&self, falling: bool) -> i32 {
        let (Some(first), Some(last)) = (self.first, self.last) else {
            return 0;
        };
        let constrained = if falling {
            (first > last && self.second_is_same) || (first < last && self.penultimate_is_same)
        } else {
            (first < last && self.second_is_same) || (first > last && self.penultimate_is_same)
        };
        if constrained {
            (first - last).signum()
        } else {
            first - last
        }
    }
}

/// How far the right end of a beam between two staves sits below its left
/// end, the port of the slope rules of `calculateAnchorsCross`.
fn cross_slant(members: &[Member], events: &[(i32, &Atom)], cross: i8, max_slope: i32) -> i32 {
    let below = |member: &Member| events[member.index].1.staff_move >= cross;
    let mut top = Side::new();
    let mut bottom = Side::new();
    let mut previous_below = below(&members[0]);
    let mut previous_move = events[members[0].index].1.staff_move;
    // Directions, neutral once switched twice.
    let (mut side_switch, mut side_switched) = (0, false);
    let (mut staff_switch, mut staff_switched) = (0, false);
    for member in members {
        let is_below = below(member);
        let staff = events[member.index].1.staff_move;
        if is_below == previous_below && staff != previous_move {
            staff_switch = if staff_switched {
                0
            } else if previous_move < staff {
                -1
            } else {
                1
            };
            staff_switched = true;
        }
        previous_move = staff;
        let (side, other, near, direction, pick): (_, _, _, _, fn(i32, i32) -> i32) = if is_below {
            (&mut bottom, &mut top, member.top, -1, i32::min)
        } else {
            (&mut top, &mut bottom, member.bottom, 1, i32::max)
        };
        other.check_next = false;
        side.push(member.top, near, pick);
        if is_below != previous_below {
            side_switch = if side_switched { 0 } else { direction };
            side_switched = true;
        }
        previous_below = is_below;
    }
    let top_slant = top.slant(true);
    let bottom_slant = bottom.slant(false);
    let outer_top = top.first.unwrap_or(0).max(top.last.unwrap_or(0));
    let outer_bottom = bottom.first.unwrap_or(0).min(bottom.last.unwrap_or(0));
    let mut flat = top.middle.is_some_and(|line| line >= outer_top)
        || bottom.middle.is_some_and(|line| line <= outer_bottom);
    let top_dir = top_slant.signum();
    let bottom_dir = bottom_slant.signum();
    let directions = [top_dir, bottom_dir, side_switch, staff_switch];
    let overall = directions.into_iter().find(|&d| d != 0).unwrap_or(0);
    let single = top.last.is_none() || bottom.last.is_none();
    flat |= overall == 0
        || (side_switch == 0 && top_dir != bottom_dir && !single)
        || directions.into_iter().any(|d| d != 0 && d != overall);
    if flat {
        return 0;
    }
    let slant = if top_slant == 0 {
        bottom_slant
    } else if bottom_slant == 0 || top_slant.abs() < bottom_slant.abs() {
        top_slant
    } else {
        bottom_slant
    };
    -slant.signum() * slant.abs().min(max_slope) * (SP / 4)
}

/// Lays out the beam of a group whose chords sit on two staves: `stems`
/// receives each chord's direction and length, `items` the beams.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_between(
    events: &[(i32, &Atom)],
    group: &[usize],
    chords: &[usize],
    beam_up: bool,
    system_y: i32,
    mag: i32,
    items: &mut Vec<DisplayItem>,
    stems: &mut [Option<(bool, i32)>],
    strokes: Strokes,
) -> Option<BeamFloor> {
    let cross = cross_index(events, chords)?;
    let members: Vec<Member> = chords
        .iter()
        .filter_map(|&index| member(events, index, cross))
        .collect();
    let up_of = |index: usize| {
        if events[index].1.chord.is_some() {
            events[index].1.staff_move >= cross
        } else {
            beam_up
        }
    };
    let stem_x =
        |index: usize| beam_stem_x(events[index].0, events[index].1, up_of(index), strokes);
    let anchor_x = |index: usize, end: bool| {
        beam_anchor_x(events[index].0, events[index].1, up_of(index), strokes, end)
    };
    let x1 = anchor_x(chords[0], false);
    let x2 = anchor_x(chords[chords.len() - 1], true);
    if x2 <= x1 {
        return None;
    }
    let segments = segments(events, group, beam_up, &up_of, &anchor_x, strokes);

    // The primary beam sits midway between the closest default stem tips of
    // the two sides.
    let tips = |up: bool| {
        members
            .iter()
            .filter(move |m| m.up == up)
            .map(|m| anchor_y(events, m, strokes))
    };
    let (lowest, highest) = (tips(true).min()?, tips(false).max()?);
    let mut middle = (lowest + highest) / 2;
    // Then centred between the outer beams facing the two chords that decide
    // the staff distance.
    let (above, below) = limiting_chords(events, &members);
    let floor = beam_floor(events, group, &segments, (above, below), mag, strokes);
    if let (Some(above), Some(below)) = (above, below) {
        let outer = |index: usize| {
            let position = group.iter().position(|&i| i == index).unwrap_or(0);
            top_segment(&segments, position).map_or(0, |s| s.offset)
        };
        middle -= (outer(above.0) + outer(below.0)) / 4;
    }

    let max_slope = max_beam_slope((x2 - x1) / SP);
    let note_y = |m: &Member| line_y(events, m.index, m.base);
    let single = members.iter().filter(|m| m.up).count() == 1
        && members.iter().filter(|m| !m.up).count() == 1;
    let slant = if single {
        // One chord on each side: the slant follows the stem bases.
        let difference = note_y(&members[0]) - note_y(&members[members.len() - 1]);
        let desired = (difference + difference.signum() * HALF_SP) / SP;
        -desired.signum() * desired.abs().min(max_slope) * (SP / 4)
    } else {
        cross_slant(&members, events, cross, max_slope)
    };
    let start_y = middle - slant / 2;
    let beam_y =
        |x: i32| start_y + (i64::from(slant) * i64::from(x - x1) / i64::from(x2 - x1)) as i32;

    for segment in &segments {
        items.push(DisplayItem::beam(
            ItemKind::Beam,
            staff_x(events[group[segment.from]].0, segment.x1, mag),
            system_y + beam_y(segment.x1) + segment.offset - strokes.beam_width / 2,
            staff_x(events[group[segment.to]].0, segment.x2, mag),
            system_y + beam_y(segment.x2) + segment.offset - strokes.beam_width / 2,
            strokes.beam_width,
        ));
    }

    for member in &members {
        let position = group.iter().position(|&i| i == member.index).unwrap_or(0);
        let tip = beam_y(stem_x(member.index));
        let base = note_y(member);
        let mut length = if member.up { base - tip } else { tip - base }.max(0);
        length += extension(&segments, position, member.up);
        stems[member.index] = Some((member.up, length));
    }
    floor
}

/// The least distance, from staff top to staff top, between the two staves
/// of a beam: `upper` and `lower` are staff offsets from the staff the beam
/// is written on.
pub(crate) struct BeamFloor {
    pub upper: i8,
    pub lower: i8,
    pub distance: i32,
}

/// `minVertSpaceForCrossStaffBeams` (`systemlayout.cpp:2601-2680`): the two
/// limiting stems at their minimum length, less the beam they both cross.
/// `beamWidth` alone is not scaled by the staff's mag.
fn beam_floor(
    events: &[(i32, &Atom)],
    group: &[usize],
    segments: &[Segment],
    limits: (Limit, Limit),
    mag: i32,
    strokes: Strokes,
) -> Option<BeamFloor> {
    let (above, below) = (limits.0?, limits.1?);
    let event = |index: usize| events[index].1;
    let side = |index: usize| {
        let position = group.iter().position(|&i| i == index)?;
        Some(top_segment(segments, position)?.above)
    };
    let mut distance = (above.1 - below.1) * mag / 1024;
    if side(above.0) == side(below.0) {
        let beam_count = i32::from(event(above.0).beams.min(event(below.0).beams));
        distance -= strokes.beam_width + (beam_count - 1) * BEAM_DIST * mag / 1024;
    }
    Some(BeamFloor {
        upper: event(above.0).staff_move,
        lower: event(below.0).staff_move,
        distance,
    })
}

/// `createBeamSegments` (`beamlayout.cpp:947-1057`): level by level, each
/// run of chords carrying the level, on the side its own stems give.
fn segments(
    events: &[(i32, &Atom)],
    group: &[usize],
    beam_up: bool,
    up_of: &dyn Fn(usize) -> bool,
    anchor_x: &dyn Fn(usize, bool) -> i32,
    strokes: Strokes,
) -> Vec<Segment> {
    let levels = group
        .iter()
        .map(|&index| i32::from(events[index].1.beams))
        .max()
        .unwrap_or(0);
    let mut segments: Vec<Segment> = Vec::new();
    for level in 0..levels {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut run: Option<(usize, usize)> = None;
        for (position, &index) in group.iter().enumerate() {
            let event = events[index].1;
            let (broken16, broken32) = calc_beam_breaks(event, level);
            let carries = i32::from(event.beams) > level;
            if carries && !(broken16 || broken32) {
                run = Some((run.map_or(position, |r| r.0), position));
            } else {
                runs.extend(run.take());
                if carries {
                    run = Some((position, position));
                }
            }
        }
        runs.extend(run);
        for (from, to) in runs {
            let segment = if from == to {
                if events[group[from]].1.chord.is_none() {
                    continue;
                }
                // `createBeamletSegment` (`beamlayout.cpp:1316-1375`).
                let index = group[from];
                let before = is_beamlet_before(events, group, from, level);
                // `createBeamletSegment` (`beamlayout.cpp:1316-1325`).
                let x1 = anchor_x(index, before);
                let x2 = if before {
                    x1 - strokes.beam_min_len
                } else {
                    x1 + strokes.beam_min_len
                };
                let up = up_of(index);
                let extra = segments
                    .iter()
                    .filter(|s| s.level != 0 && s.x2 >= x1 && s.x1 <= x2 && s.above == up)
                    .count() as i32;
                let direction = if up { 1 } else { -1 };
                Segment {
                    from,
                    to,
                    level,
                    above: !up,
                    x1,
                    x2,
                    offset: (level - extra) * BEAM_DIST * direction,
                }
            } else {
                // `createBeamSegment` (`beamlayout.cpp:1165-1314`).
                let up = segment_up(group, from, to, beam_up, up_of, events);
                let extra = segments
                    .iter()
                    .filter(|s| s.level != 0 && s.to >= from && s.from <= to && s.above == up)
                    .count() as i32;
                let direction = if up { 1 } else { -1 };
                Segment {
                    from,
                    to,
                    level,
                    above: !up,
                    x1: anchor_x(group[from], false),
                    x2: anchor_x(group[to], true),
                    offset: if level == 0 {
                        0
                    } else {
                        (level - extra) * BEAM_DIST * direction
                    },
                }
            };
            segments.push(segment);
        }
    }
    segments
}

/// The stem direction deciding the side of a run's beam.
fn segment_up(
    group: &[usize],
    from: usize,
    to: usize,
    beam_up: bool,
    up_of: &dyn Fn(usize) -> bool,
    events: &[(i32, &Atom)],
) -> bool {
    let first = from == 0;
    let last = to + 1 == group.len();
    let (first_up, last_up) = (up_of(group[from]), up_of(group[to]));
    if first && !last {
        last_up
    } else if (last && !first) || first_up == last_up {
        first_up
    } else {
        let mut ups = 0;
        let mut downs = 0;
        for &index in &group[from..=to] {
            if events[index].1.chord.is_some() {
                if up_of(index) {
                    ups += 1;
                } else {
                    downs += 1;
                }
            }
        }
        if ups == downs {
            beam_up
        } else {
            ups > downs
        }
    }
}

/// `Beam::topLevelSegmentForElement` (`beam.cpp:187-212`).
fn top_segment(segments: &[Segment], position: usize) -> Option<&Segment> {
    let mut top = segments.first()?;
    for segment in segments {
        if segment.level > top.level && segment.from <= position && segment.to >= position {
            top = segment;
        }
    }
    Some(top)
}

/// How much further than the primary beam a stem goes to reach the beams
/// lying beyond it (`computeStemLengthAdjustmentSteps`,
/// `beamlayout.cpp:1147-1163`, without french beams).
fn extension(segments: &[Segment], position: usize, up: bool) -> i32 {
    let mut length = 0;
    for (created, segment) in segments.iter().enumerate() {
        // Beamlets do not move stems.
        if segment.level == 0
            || segment.from == segment.to
            || segment.from > position
            || segment.to < position
            || segment.above != up
        {
            continue;
        }
        // The segments of the far side that run along this one, itself
        // excluded: its own side is the chord's.
        let other_side = segments[..created]
            .iter()
            .filter(|s| {
                s.level != 0 && s.to >= segment.from && s.from <= segment.to && s.above != up
            })
            .count() as i32;
        let steps = segment.level - other_side;
        if steps != 0 {
            length = steps * BEAM_DIST;
        }
    }
    length
}

/// A chord and the `y` its stem needs on its own staff.
type Limit = Option<(usize, i32)>;

/// The chords whose stems leave the least room between the two staves
/// (`minVertSpaceForCrossStaffBeams`, `systemlayout.cpp:2619-2668`), with the
/// `y` each needs on its own staff.
fn limiting_chords(events: &[(i32, &Atom)], members: &[Member]) -> (Limit, Limit) {
    let moves = members.iter().map(|m| events[m.index].1.staff_move);
    let (first, last) = (moves.clone().min(), moves.max());
    let mut above: Limit = None;
    let mut below: Limit = None;
    for member in members {
        let event = events[member.index].1;
        let minimum = MIN_STEM_LENGTHS[usize::from(event.beams)
            .saturating_sub(1)
            .min(MIN_STEM_LENGTHS.len() - 1)]
            * (SP / 4);
        if member.up && Some(event.staff_move) == last {
            let limit = member.top * HALF_SP - minimum;
            if below.is_none_or(|b| limit < b.1) {
                below = Some((member.index, limit));
            }
        } else if !member.up && Some(event.staff_move) == first {
            let limit = member.bottom * HALF_SP + minimum;
            if above.is_none_or(|a| limit > a.1) {
                above = Some((member.index, limit));
            }
        }
    }
    (above, below)
}
