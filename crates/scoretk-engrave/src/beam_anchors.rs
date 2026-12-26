// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/beamtremololayout.cpp` et
// `engraving/rendering/score/stemlayout.cpp` de MuseScore Studio, Copyright (C)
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

//! Beam and tremolo anchor geometry
//! (`BeamTremoloLayout::calculateAnchors`, `beamtremololayout.cpp:591-782`).

use alloc::vec::Vec;

use crate::atoms::{self, Atom, ChordAtom};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// `_maxSlopes` (`beamtremololayout.cpp:48`): maximum slant in quarter
/// spaces by note interval (seconds, thirds, ...).
const MAX_SLOPES: [i32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// `minStemLengths` (`beamtremololayout.cpp:88-100`): minimum stem length
/// in quarter spaces, indexed by beam count minus one.
pub(crate) const MIN_STEM_LENGTHS: [i32; 8] = [11, 13, 15, 18, 21, 24, 27, 30];
/// One quarter space in fixed units (1/1024 sp).
const QS: i32 = SP / 4;
/// Safety bound for the upstream walk loops; their normal exits need a few
/// staff lines at most, but malformed input must never hang the engraver.
const LOOP_GUARD: usize = 4096;

// // Port of `BeamTremoloLayout::isBeamInsideStaff`
// (`beamtremololayout.cpp:324-330`), in quarter spaces.
fn is_beam_inside_staff(y_pos: i32, staff_lines: i32, allow_floater: bool) -> bool {
    let above_staff = if allow_floater { -2 } else { -3 };
    let below_staff = (staff_lines - 1) * 4 + if allow_floater { 2 } else { 3 };
    y_pos > above_staff && y_pos < below_staff
}

// // Port of `BeamTremoloLayout::isValidBeamPosition`
// (`beamtremololayout.cpp:385-415`), in quarter spaces.
pub(crate) fn is_valid_beam_position(
    is_up: bool,
    y_pos: i32,
    is_start: bool,
    is_ascending: bool,
    is_flat: bool,
    staff_lines: i32,
    is_outer: bool,
) -> bool {
    let slants_away = (is_up && is_ascending == is_start) || (!is_up && is_ascending != is_start);
    if !is_beam_inside_staff(y_pos, staff_lines, is_outer && (slants_away || is_flat)) {
        return true;
    }
    let y = y_pos + 8;
    if y % 4 == 2 {
        return false; // floater
    }
    if is_flat {
        return true;
    }
    if y % 4 == 0 {
        return true; // on line
    }
    if y % 4 == 3 {
        // sitting
        return is_ascending != is_start;
    }
    // hanging (y % 4 == 1)
    is_ascending == is_start
}

// // Port of `BeamTremoloLayout::getOuterBeamPosOffset`
// (`beamtremololayout.cpp:373-383`).
pub(crate) fn get_outer_beam_pos_offset(
    is_up: bool,
    inner_beam: i32,
    beam_count: i32,
    staff_lines: i32,
    beam_spacing: i32,
) -> i32 {
    let spacing = if is_up { -beam_spacing } else { beam_spacing };
    let mut offset = (beam_count - 1) * spacing;
    let mut is_inner = false;
    while offset != 0 && !is_beam_inside_staff(inner_beam + offset, staff_lines, is_inner) {
        offset -= spacing;
        is_inner = true;
    }
    offset
}

// // Port of `BeamTremoloLayout::is64thBeamPositionException`
// (`beamtremololayout.cpp:417-422`).
fn is_64th_beam_exception(beam_spacing: i32, y_pos: i32, staff_lines: i32) -> bool {
    if beam_spacing == 4 {
        return false;
    }
    y_pos == 2 || y_pos == staff_lines * 4 - 2 || y_pos == staff_lines * 4 - 6 || y_pos == -2
}

// // Port of `BeamTremoloLayout::findValidBeamOffset`
// (`beamtremololayout.cpp:425-444`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_valid_beam_offset(
    is_up: bool,
    outer: i32,
    beam_count: i32,
    staff_lines: i32,
    is_start: bool,
    is_ascending: bool,
    is_flat: bool,
    beam_spacing: i32,
) -> i32 {
    let mut is_beam_valid = false;
    let mut offset = 0i32;
    let inner_beam = outer + (beam_count - 1) * if is_up { beam_spacing } else { -beam_spacing };
    let mut guard = 0;
    while !is_beam_valid && guard < LOOP_GUARD {
        guard += 1;
        while !is_valid_beam_position(
            is_up,
            inner_beam + offset,
            is_start,
            is_ascending,
            is_flat,
            staff_lines,
            beam_count < 2,
        ) {
            offset += if is_up { -1 } else { 1 };
        }
        let outer_most = inner_beam
            + offset
            + get_outer_beam_pos_offset(
                is_up,
                inner_beam + offset,
                beam_count,
                staff_lines,
                beam_spacing,
            );
        if is_valid_beam_position(
            is_up,
            outer_most,
            is_start,
            is_ascending,
            is_flat,
            staff_lines,
            true,
        ) || (beam_count == 4 && is_64th_beam_exception(beam_spacing, outer_most, staff_lines))
        {
            is_beam_valid = true;
        } else {
            offset += if is_up { -1 } else { 1 };
        }
    }
    offset
}

/// One element of `ldata->elements` as `setValidBeamPositions` needs it:
/// whether it is a chord and its stroke count.
pub(crate) struct ElementStroke {
    pub is_chord: bool,
    pub strokes: i32,
}

// // Port of `BeamTremoloLayout::setValidBeamPositions`
// (`beamtremololayout.cpp:446-510`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_valid_beam_positions(
    is_up: bool,
    is_flat: bool,
    is_ascending: bool,
    is_start_dictator: bool,
    dictator: &mut i32,
    pointer: &mut i32,
    beam_count_d: i32,
    beam_count_p: i32,
    staff_lines: i32,
    beam_spacing: i32,
    elements: &[ElementStroke],
) {
    let mut are_beams_valid = false;
    let has_3_beams_inside_staff = beam_count_d >= 3 || beam_count_p >= 3;
    let mut guard = 0;
    while !are_beams_valid && has_3_beams_inside_staff && beam_spacing != 4 && guard < LOOP_GUARD {
        guard += 1;
        let dictator_inner =
            *dictator + (beam_count_d - 1) * if is_up { beam_spacing } else { -beam_spacing };
        let outer_dictator_offset = get_outer_beam_pos_offset(
            is_up,
            dictator_inner,
            beam_count_d,
            staff_lines,
            beam_spacing,
        );
        if outer_dictator_offset.abs() <= beam_spacing {
            break;
        }
        let offset_d = find_valid_beam_offset(
            is_up,
            *dictator,
            beam_count_d,
            staff_lines,
            is_start_dictator,
            false,
            true,
            beam_spacing,
        );
        let offset_p = find_valid_beam_offset(
            is_up,
            *pointer,
            beam_count_p,
            staff_lines,
            is_start_dictator,
            false,
            true,
            beam_spacing,
        );
        let offset = if offset_d == 0 { offset_p } else { offset_d };
        if *pointer == *dictator {
            *dictator += offset;
        }
        *pointer = *dictator;
        if offset == 0 {
            are_beams_valid = true;
        }
    }
    if is_flat {
        are_beams_valid = false;
    }
    let mut guard = 0;
    while !are_beams_valid && guard < LOOP_GUARD {
        guard += 1;
        let offset_d = find_valid_beam_offset(
            is_up,
            *dictator,
            beam_count_d,
            staff_lines,
            is_start_dictator,
            is_ascending,
            is_flat,
            beam_spacing,
        );
        *dictator += offset_d;
        *pointer += offset_d;
        if is_flat {
            *pointer = *dictator;
            let mut curr_offset = 0i32;
            for (position, element) in elements.iter().enumerate() {
                let is_outer = position == 0 || position + 1 == elements.len();
                if !element.is_chord && !is_outer {
                    continue;
                }
                curr_offset = find_valid_beam_offset(
                    is_up,
                    *dictator,
                    element.strokes,
                    staff_lines,
                    is_start_dictator,
                    is_ascending,
                    is_flat,
                    beam_spacing,
                );
                if curr_offset != 0 {
                    break;
                }
            }
            if curr_offset == 0 {
                are_beams_valid = true;
            } else {
                *dictator += curr_offset;
                *pointer += curr_offset;
            }
        } else {
            let offset_p = find_valid_beam_offset(
                is_up,
                *pointer,
                beam_count_p,
                staff_lines,
                !is_start_dictator,
                is_ascending,
                is_flat,
                beam_spacing,
            );
            *pointer += offset_p;
            if (is_up && *pointer <= *dictator) || (!is_up && *pointer >= *dictator) {
                *dictator = *pointer + if is_up { -1 } else { 1 };
            } else {
                are_beams_valid = true;
            }
        }
    }
}

/// `BeamTremoloLayout::getMaxSlope` (`beamtremololayout.cpp:1252-1282`): the
/// maximum slant in quarter spaces for a beam span in fixed units.
pub(crate) fn max_beam_slope(width: i32) -> i32 {
    if width < 3 * SP {
        1
    } else if width < 5 * SP {
        2
    } else if width < 15 * SP / 2 {
        3
    } else if width < 10 * SP {
        4
    } else if width < 15 * SP {
        5
    } else if width < 20 * SP {
        6
    } else {
        7
    }
}

/// The anchor type of `BeamTremoloLayout::chordBeamAnchorX`
/// (`beamtremololayout.cpp:1293-1342`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorType {
    Start,
    Middle,
    End,
}

/// `BeamBase::NotePosition` (`beambase.h:116-153`), ordered by staff then
/// line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NotePosition {
    line: i32,
    staff: i32,
}

impl NotePosition {
    fn new(line: i32, staff: i32) -> Self {
        Self { line, staff }
    }
}

impl PartialOrd for NotePosition {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NotePosition {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.staff
            .cmp(&other.staff)
            .then_with(|| self.line.cmp(&other.line))
    }
}

/// `BeamBase::CrossStaffBeamPosition` (`beambase.h:155-160`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum CrossStaffBeamPosition {
    Invalid,
    Above,
    Below,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlopeConstraint {
    NoConstraint,
    Flat,
    SmallSlope,
}

fn up_line(chord: &ChordAtom) -> i32 {
    chord.notes.iter().map(|n| n.line).min().unwrap_or(4)
}

fn down_line(chord: &ChordAtom) -> i32 {
    chord.notes.iter().map(|n| n.line).max().unwrap_or(4)
}

fn up_note(chord: &ChordAtom) -> Option<&atoms::NoteAtom> {
    chord.notes.iter().min_by_key(|n| n.line)
}

fn down_note(chord: &ChordAtom) -> Option<&atoms::NoteAtom> {
    chord.notes.iter().max_by_key(|n| n.line)
}

/// `round(value)` for a quotient, half away from zero (`std::round`).
fn round_div(value: i32, divisor: i32) -> i32 {
    let d = divisor.max(1);
    if value >= 0 {
        (value + d / 2) / d
    } else {
        (value - d / 2) / d
    }
}

fn default_stem_length(events: &[(i32, &Atom)], index: usize, up: bool) -> i32 {
    beamed_default_stem_length(events[index].1, up)
}

/// Length of a beamed chord's stem before its beam fits it
/// (`StemLayout::calcDefaultStemLength`).
pub(crate) fn beamed_default_stem_length(event: &Atom, up: bool) -> i32 {
    let Some(chord) = event.chord.as_ref() else {
        return 0;
    };
    let lines: Vec<i32> = chord.notes.iter().map(|n| n.line).collect();
    let heads: Vec<&str> = chord.notes.iter().map(|n| n.head).collect();
    crate::tremolos::stem_length(
        event.tremolo,
        &lines,
        &heads,
        up,
        chord.duration,
        event.beams,
        true,
    )
}

/// The geometry and layout data calculateAnchors reads from its item and
/// ldata.
struct BeamData<'a> {
    events: &'a [(i32, &'a Atom)],
    group: &'a [usize],
    up: bool,
    tremolo_sign: bool,
    strokes: Strokes,
    use_wide_beams: bool,
    staff_lines: i32,
    beam_spacing: i32,
    beam_width: i32,
    /// Default stem lengths in fixed units, aligned with `group`.
    default_lengths: Vec<i32>,
    note_positions: Vec<NotePosition>,
}

impl<'a> BeamData<'a> {
    fn event(&self, position: usize) -> &'a Atom {
        self.events[self.group[position]].1
    }

    fn chord(&self, position: usize) -> Option<&'a ChordAtom> {
        self.event(position).chord.as_ref()
    }

    fn is_chord(&self, position: usize) -> bool {
        self.event(position).chord.is_some()
    }

    fn chord_position_stroke_count(&self, position: usize) -> i32 {
        let index = self.group[position];
        let event = self.events[index].1;
        let trem = crate::tremolos::strokes(event.tremolo);
        let mut count = i32::from(event.beams) + i32::from(trem);
        if self.tremolo_sign {
            count = i32::from(crate::tremolos::strokes(event.tremolo));
        }
        count
    }

    fn no_slope(&self) -> bool {
        // The pivot model does not retain `<Beam><noSlope>` (see §130).
        false
    }

    fn chord_beam_anchor_x(&self, position: usize, anchor: AnchorType) -> i32 {
        let index = self.group[position];
        let event = self.events[index].1;
        if self.tremolo_sign {
            // Keep the tremolo anchor edge the two-chord tremolo layout
            // already used (`tremolos::anchor_x`).
            let start = anchor != AnchorType::End;
            return self.events[index].0
                + crate::tremolos::anchor_x(event, self.up, start, self.strokes);
        }
        let Some(chord) = event.chord.as_ref() else {
            return self.events[index].0;
        };
        let has_stem = atoms::has_stem(chord.duration);
        let left = crate::layout::beam_stem_x(self.events[index].0, event, self.up, self.strokes);
        if !has_stem {
            return left;
        }
        match anchor {
            AnchorType::Start => left,
            AnchorType::Middle => left + self.strokes.stem_width / 2,
            AnchorType::End => left + self.strokes.stem_width,
        }
    }

    /// `chordBeamAnchorY` (`beamtremololayout.cpp:1344-1366`): the middle of
    /// the beam, `beamWidth / 2` back from the stem tip.
    fn chord_beam_anchor_y(&self, position: usize) -> i32 {
        let Some(chord) = self.chord(position) else {
            return 0;
        };
        let up_value = if self.up { -1 } else { 1 };
        let note = if self.up {
            down_note(chord)
        } else {
            up_note(chord)
        };
        let note_line = note.map_or(4, |note| note.line);
        let beam_offset = self.beam_width / 2 * up_value;
        note_line * HALF_SP + (self.default_lengths[position] * up_value) - beam_offset
    }

    fn chord_beam_anchor(&self, position: usize, anchor: AnchorType) -> (i32, i32) {
        (
            self.chord_beam_anchor_x(position, anchor),
            self.chord_beam_anchor_y(position),
        )
    }

    fn min_stem_length(&self, position: usize) -> i32 {
        let strokes = self.chord_position_stroke_count(position);
        let index = (strokes - 1).clamp(0, 7) as usize;
        MIN_STEM_LENGTHS[index]
    }

    /// `getTargetStaffLine` (`beamtremololayout.cpp:1061-1092`).
    fn get_target_staff_line(&self, start_position: usize, end_position: usize) -> i32 {
        let is_full_size = true; // normal chords: mag == 1, not grace
        let start_beams = self.chord_position_stroke_count(start_position);
        let end_beams = self.chord_position_stroke_count(end_position);
        let beam_spacing_sp = f64::from(self.beam_spacing) / 4.0;
        let start_target_line = atoms::min_staff_overlap(
            self.up,
            self.staff_lines,
            start_beams,
            false,
            beam_spacing_sp,
            self.use_wide_beams,
            is_full_size,
        );
        let end_target_line = atoms::min_staff_overlap(
            self.up,
            self.staff_lines,
            end_beams,
            false,
            beam_spacing_sp,
            self.use_wide_beams,
            is_full_size,
        );
        // Cross-staff ABOVE/BELOW is dispatched to cross_staff before this
        // path, so the staff distance offset is zero.
        let diff = 0;
        if self.up {
            start_target_line.min(end_target_line) + diff + 1
        } else {
            start_target_line.max(end_target_line) + diff - 1
        }
    }

    /// `getMaxSlope` (`beamtremololayout.cpp:1252-1282`).
    fn get_max_slope(&self) -> i32 {
        let last = self.group.len() - 1;
        let end_x = self.chord_beam_anchor_x(last, AnchorType::Start);
        let start_x = self.chord_beam_anchor_x(0, AnchorType::End);
        max_beam_slope(end_x - start_x)
    }

    /// `getSlopeConstraint` (`beamtremololayout.cpp:1157-1250`).
    fn get_slope_constraint(
        &self,
        start_pos: NotePosition,
        end_pos: NotePosition,
    ) -> SlopeConstraint {
        if self.note_positions.is_empty() {
            return SlopeConstraint::NoConstraint;
        }
        if start_pos == end_pos {
            return SlopeConstraint::Flat;
        } else if self.tremolo_sign {
            return SlopeConstraint::NoConstraint;
        }
        let elements = self.group;
        let note_positions = &self.note_positions;
        if elements.len() > 2 {
            if self.up {
                let higher_end = start_pos.min(end_pos);
                if higher_end > note_positions[0] {
                    return SlopeConstraint::Flat;
                }
                if higher_end == note_positions[0] && higher_end >= note_positions[1] {
                    if higher_end > note_positions[1] {
                        return SlopeConstraint::Flat;
                    }
                    let chord_count = elements.len();
                    if chord_count >= 3 && note_positions.len() >= 3 {
                        let middle_note_higher_than_higher_end = higher_end >= note_positions[2];
                        if middle_note_higher_than_higher_end {
                            return SlopeConstraint::Flat;
                        }
                        let second_note = self.chord(1);
                        let second_to_last_note = self.chord(chord_count - 2);
                        let second_note_same_height_as_higher_end = start_pos < end_pos
                            && second_note.is_some_and(|chord| {
                                NotePosition::new(up_line(chord), start_pos.staff) == higher_end
                            });
                        let second_to_last_note_same_height_as_higher_end = end_pos.line
                            < start_pos.line
                            && second_to_last_note.is_some_and(|chord| {
                                NotePosition::new(up_line(chord), end_pos.staff) == higher_end
                            });
                        if !(second_note_same_height_as_higher_end
                            || second_to_last_note_same_height_as_higher_end)
                        {
                            return SlopeConstraint::Flat;
                        }
                        return SlopeConstraint::SmallSlope;
                    }
                    return SlopeConstraint::Flat;
                }
            } else {
                let lower_end = start_pos.max(end_pos);
                let last_index = note_positions.len() - 1;
                if lower_end < note_positions[last_index] {
                    return SlopeConstraint::Flat;
                }
                if lower_end == note_positions[last_index]
                    && lower_end <= note_positions[last_index - 1]
                {
                    if lower_end < note_positions[last_index - 1] {
                        return SlopeConstraint::Flat;
                    }
                    let chord_count = elements.len();
                    if chord_count >= 3 && note_positions.len() >= 3 {
                        let middle_note_lower_than_lower_end =
                            lower_end <= note_positions[last_index - 2];
                        if middle_note_lower_than_lower_end {
                            return SlopeConstraint::Flat;
                        }
                        let second_note = self.chord(1);
                        let second_to_last_note = self.chord(chord_count - 2);
                        let second_note_same_height_as_lower_end = start_pos.line > end_pos.line
                            && second_note.is_some_and(|chord| {
                                NotePosition::new(down_line(chord), start_pos.staff) == lower_end
                            });
                        let second_to_last_note_same_height_as_lower_end = end_pos.line
                            > start_pos.line
                            && second_to_last_note.is_some_and(|chord| {
                                NotePosition::new(down_line(chord), end_pos.staff) == lower_end
                            });
                        if !(second_note_same_height_as_lower_end
                            || second_to_last_note_same_height_as_lower_end)
                        {
                            return SlopeConstraint::Flat;
                        }
                        return SlopeConstraint::SmallSlope;
                    }
                    return SlopeConstraint::Flat;
                }
            }
        }
        SlopeConstraint::NoConstraint
    }

    /// `computeDesiredSlant` (`beamtremololayout.cpp:1094-1155`).
    #[allow(clippy::too_many_arguments)]
    fn compute_desired_slant(
        &self,
        start_pos: NotePosition,
        end_pos: NotePosition,
        closest_chords: &[usize],
        target_line: i32,
        dictator: i32,
        pointer: i32,
        cross_pos: CrossStaffBeamPosition,
    ) -> i32 {
        if self.no_slope() {
            return 0;
        }
        let mut dictator_extension = target_line - dictator;
        let mut pointer_extension = target_line - pointer;
        if self.up {
            dictator_extension = dictator_extension.min(0);
            pointer_extension = pointer_extension.min(0);
        } else {
            dictator_extension = dictator_extension.max(0);
            pointer_extension = pointer_extension.max(0);
        }
        if dictator + dictator_extension == target_line
            && pointer + pointer_extension == target_line
        {
            return 0;
        }
        if start_pos == end_pos {
            return 0;
        }
        let slope_constrained = self.get_slope_constraint(start_pos, end_pos);
        match slope_constrained {
            SlopeConstraint::Flat => return 0,
            SlopeConstraint::SmallSlope => return if dictator > pointer { -1 } else { 1 },
            SlopeConstraint::NoConstraint => {}
        }

        let max_slope = self.get_max_slope();
        if cross_pos == CrossStaffBeamPosition::Above || cross_pos == CrossStaffBeamPosition::Below
        {
            let beam_dir: i32 = if start_pos == end_pos {
                0
            } else if start_pos > end_pos {
                1
            } else {
                -1
            };
            let closest_size = closest_chords.len();
            let closest_start_pos = if closest_size > 0 {
                self.chord(closest_chords[0])
                    .map_or(NotePosition::new(0, 0), |c| {
                        NotePosition::new(up_line(c), 0)
                    })
            } else {
                NotePosition::new(0, 0)
            };
            let closest_end_pos = if closest_size > 0 {
                self.chord(closest_chords[closest_size - 1])
                    .map_or(NotePosition::new(0, 0), |c| {
                        NotePosition::new(up_line(c), 0)
                    })
            } else {
                NotePosition::new(0, 0)
            };
            let stave_closest_to_beam_dir = if closest_start_pos == closest_end_pos {
                0
            } else if closest_start_pos > closest_end_pos {
                1
            } else {
                -1
            };
            if beam_dir != stave_closest_to_beam_dir
                && beam_dir != 0
                && stave_closest_to_beam_dir != 0
            {
                return 0;
            }
            if stave_closest_to_beam_dir == 0 && beam_dir != 0 && start_pos.staff != end_pos.staff {
                return beam_dir.abs() * if self.up { 1 } else { -1 };
            }
        }

        let interval = (end_pos.line - start_pos.line).abs().min(7) as usize;
        max_slope.min(MAX_SLOPES[interval]) * if self.up { 1 } else { -1 }
    }

    /// `setSmallInnerBeamPos` (`beamtremololayout.cpp:331-371`).
    fn set_small_inner_beam_pos(
        &self,
        dictator: &mut i32,
        pointer: &mut i32,
        is_flat: bool,
        is_small: bool,
    ) {
        if !is_small || !is_flat {
            return;
        }
        let mut note_outside_staff = false;
        let mut beam_count = 0;
        for position in 0..self.group.len() {
            if !self.is_chord(position) {
                continue;
            }
            let Some(chord) = self.chord(position) else {
                continue;
            };
            beam_count = beam_count.max(self.chord_position_stroke_count(position));
            note_outside_staff |=
                (down_line(chord) < -2 && !self.up) || (up_line(chord) >= 11 && self.up);
        }
        if !note_outside_staff {
            return;
        }
        let mag = 1.0_f64;
        let inner_beam = f64::from(*dictator)
            + f64::from(beam_count - 1)
                * f64::from(self.beam_spacing)
                * if self.up { 1.0 } else { -1.0 }
                * mag;
        let above_staff = 1.0_f64;
        let below_staff = f64::from((self.staff_lines - 1) * 4 - 1);
        let mut offset = 0i32;
        if self.up {
            offset = offset.min((below_staff - inner_beam).floor() as i32);
        } else {
            offset = offset.max((above_staff - inner_beam).ceil() as i32);
        }
        *dictator += offset;
        *pointer = *dictator;
    }

    /// `offsetBeamWithAnchorShortening` (`beamtremololayout.cpp:213-289`).
    #[allow(clippy::too_many_arguments)]
    fn offset_beam_with_anchor_shortening(
        &self,
        dictator: &mut i32,
        pointer: &mut i32,
        is_start_dictator: bool,
        stem_length_dictator: i32,
        target_line: i32,
        is_ascending: bool,
    ) {
        let Some(start_position) = (0..self.group.len()).find(|&p| self.is_chord(p)) else {
            return;
        };
        let end_position = (0..self.group.len())
            .rev()
            .find(|&p| self.is_chord(p))
            .unwrap_or(start_position);
        let dictator_beams = self.chord_position_stroke_count(if is_start_dictator {
            start_position
        } else {
            end_position
        });
        let pointer_beams = self.chord_position_stroke_count(if is_start_dictator {
            end_position
        } else {
            start_position
        });
        let dictator_min = MIN_STEM_LENGTHS[(dictator_beams - 1).clamp(0, 7) as usize];
        let mut max_dictator_reduce = stem_length_dictator - dictator_min;
        max_dictator_reduce = max_dictator_reduce.min((*dictator - target_line).abs());

        let is_flat = *dictator == *pointer;
        let start_chord = self.chord(start_position);
        let end_chord = self.chord(end_position);
        let (Some(start_chord), Some(end_chord)) = (start_chord, end_chord) else {
            return;
        };
        let start_pos = NotePosition::new(
            if self.up {
                up_line(start_chord)
            } else {
                down_line(start_chord)
            },
            0,
        );
        let end_pos = NotePosition::new(
            if self.up {
                up_line(end_chord)
            } else {
                down_line(end_chord)
            },
            0,
        );
        let _ = is_ascending;
        let ascending = start_pos > end_pos;
        let toward_beam = if self.up { -1 } else { 1 };
        let mut new_dictator = *dictator;
        let mut new_pointer = *pointer;
        let mut reduce = 0;
        let four_beam_exception = |beams: i32, y_pos: i32| {
            let shifted = y_pos + 400;
            beams >= 4 && shifted % 4 == 2
        };
        let mut guard = 0;
        while !four_beam_exception(dictator_beams, new_dictator)
            && !is_valid_beam_position(
                self.up,
                new_dictator,
                is_start_dictator,
                ascending,
                is_flat,
                self.staff_lines,
                true,
            )
            && guard < LOOP_GUARD
        {
            guard += 1;
            reduce += 1;
            if reduce > max_dictator_reduce {
                new_dictator = *dictator;
                new_pointer = *pointer;
                let mut guard = 0;
                while !is_valid_beam_position(
                    self.up,
                    new_dictator,
                    is_start_dictator,
                    ascending,
                    is_flat,
                    self.staff_lines,
                    true,
                ) && guard < LOOP_GUARD
                {
                    guard += 1;
                    new_dictator += toward_beam;
                    new_pointer += toward_beam;
                }
                break;
            }
            new_dictator -= toward_beam;
            new_pointer -= toward_beam;
        }

        if self.up {
            new_pointer = new_pointer.min(target_line);
        } else {
            new_pointer = new_pointer.max(target_line);
        }
        let mut guard = 0;
        while !four_beam_exception(dictator_beams, new_dictator)
            && !four_beam_exception(pointer_beams, new_pointer)
            && (!is_valid_beam_position(
                self.up,
                new_dictator,
                is_start_dictator,
                ascending,
                is_flat,
                self.staff_lines,
                true,
            ) || !is_valid_beam_position(
                self.up,
                new_pointer,
                !is_start_dictator,
                ascending,
                is_flat,
                self.staff_lines,
                true,
            ))
            && guard < LOOP_GUARD
        {
            guard += 1;
            if is_flat {
                new_dictator += toward_beam;
                new_pointer += toward_beam;
            } else if (new_dictator - new_pointer).abs() == 1 {
                new_dictator += toward_beam;
            } else {
                new_pointer += toward_beam;
            }
        }
        *dictator = new_dictator;
        *pointer = new_pointer;
        if is_flat {
            *pointer = *dictator;
        }
    }

    /// `offsetBeamToRemoveCollisions` (`beamtremololayout.cpp:102-211`).
    #[allow(clippy::too_many_arguments)]
    fn offset_beam_to_remove_collisions(
        &self,
        dictator: &mut i32,
        pointer: &mut i32,
        start_x: i32,
        end_x: i32,
        is_flat: bool,
        is_start_dictator: bool,
    ) {
        if end_x <= start_x {
            return;
        }
        let tolerance = f64::from(self.beam_width) * 0.25 * if self.up { -1.0 } else { 1.0 };
        let is_small = false;
        let mut start_y = f64::from(if is_start_dictator {
            *dictator
        } else {
            *pointer
        }) * f64::from(QS)
            + tolerance;
        let mut end_y = f64::from(if is_start_dictator {
            *pointer
        } else {
            *dictator
        }) * f64::from(QS)
            + tolerance;
        let group_size = self.group.len();
        for position in 0..group_size {
            if !self.is_chord(position) || position == 0 || position == group_size - 1 {
                continue;
            }
            let mut same_line_exception = 0i32;
            let first_is_chord = self.is_chord(0);
            let last_is_chord = self.is_chord(group_size - 1);
            if (position == 1 && first_is_chord) || (position + 2 == group_size && last_is_chord) {
                let inner_chord = self.chord(position).unwrap();
                let outer_position = if position == 1 && first_is_chord {
                    0
                } else {
                    group_size - 1
                };
                let outer_chord = self.chord(outer_position).unwrap();
                let inner_line = if self.up {
                    up_line(inner_chord)
                } else {
                    down_line(inner_chord)
                };
                let outer_line = if self.up {
                    up_line(outer_chord)
                } else {
                    down_line(outer_chord)
                };
                if inner_line == outer_line {
                    same_line_exception = 1;
                } else if group_size == 3 {
                    let other_outer = if outer_position == 0 {
                        group_size - 1
                    } else {
                        0
                    };
                    let Some(other_outer_chord) = self.chord(other_outer) else {
                        continue;
                    };
                    let other_outer_line = if self.up {
                        up_line(other_outer_chord)
                    } else {
                        down_line(other_outer_chord)
                    };
                    if inner_line == other_outer_line {
                        same_line_exception = 1;
                    }
                }
            }
            let (anchor_x, anchor_y) = self.chord_beam_anchor(position, AnchorType::Middle);
            let min_len = self.min_stem_length(position) - same_line_exception;
            let proportion_along_x = f64::from(anchor_x - start_x) / f64::from(end_x - start_x);
            let Some(chord) = self.chord(position) else {
                continue;
            };
            let own_mag = crate::grace::intrinsic_mag(chord);
            let note = if self.up {
                down_note(chord)
            } else {
                up_note(chord)
            };
            let note_anchor = {
                let (line, head) = note.map_or((4, "noteheadBlack"), |n| (n.line, n.head));
                line * HALF_SP + crate::layout::stem_anchor_offset(head, self.up, own_mag)
            };
            let mut guard = 0;
            while guard < LOOP_GUARD {
                guard += 1;
                let slope = (*dictator - *pointer).abs();
                let reduction = if !is_flat {
                    if slope <= 3 {
                        f64::from(QS)
                    } else if slope <= 6 {
                        f64::from(2 * QS)
                    } else {
                        f64::from(3 * QS)
                    }
                } else {
                    0.0
                };
                let desired_y = proportion_along_x * (end_y - start_y) + start_y;
                let anchor_y_f = f64::from(anchor_y);
                let beam_clears_anchor = if self.up {
                    desired_y <= anchor_y_f + reduction + 1e-6
                } else {
                    desired_y >= anchor_y_f - reduction - 1e-6
                };
                let note_anchor_f = f64::from(note_anchor);
                let desired_len =
                    ((desired_y - note_anchor_f) / f64::from(QS)).round().abs() as i32 + 1;
                let required = (f64::from(min_len) * f64::from(own_mag) / 1024.0).round() as i32;
                if beam_clears_anchor && desired_len >= required {
                    break;
                }
                let step = if self.up { -1 } else { 1 };
                if is_flat || (is_small && *dictator == *pointer) {
                    *dictator += step;
                    *pointer += step;
                } else if (*dictator - *pointer).abs() == 1 {
                    *dictator += step;
                } else {
                    *pointer += step;
                }
                start_y = f64::from(if is_start_dictator {
                    *dictator
                } else {
                    *pointer
                }) * f64::from(QS)
                    + tolerance;
                end_y = f64::from(if is_start_dictator {
                    *pointer
                } else {
                    *dictator
                }) * f64::from(QS)
                    + tolerance;
            }
        }
    }

    /// `addMiddleLineSlant` (`beamtremololayout.cpp:513-528`).
    #[allow(clippy::too_many_arguments)]
    fn add_middle_line_slant(
        &self,
        dictator: &mut i32,
        pointer: i32,
        beam_count: i32,
        target_line: i32,
        interval: i32,
        desired_slant: i32,
        is_small: bool,
    ) {
        if interval == 0
            || (!is_small && beam_count > 2 && self.beam_spacing != 4)
            || self.no_slope()
        {
            return;
        }
        let is_on_target_line = pointer == target_line && (pointer - *dictator).abs() < 2;
        if is_on_target_line {
            if desired_slant.abs() == 1
                || interval == 1
                || (beam_count == 2 && self.beam_spacing != 4 && !is_small)
            {
                *dictator = target_line + if self.up { -1 } else { 1 };
            } else {
                *dictator = target_line + if self.up { -2 } else { 2 };
            }
        }
    }

    /// `add8thSpaceSlant` (`beamtremololayout.cpp:530-544`): returns the
    /// vertical delta for the dictator-side anchor, and grows `beam_dist`.
    #[allow(clippy::too_many_arguments)]
    fn add_8th_space_slant(
        &self,
        dictator: i32,
        pointer: i32,
        beam_count: i32,
        interval: i32,
        target_line: i32,
        is_flat: bool,
        beam_dist: &mut i32,
    ) -> i32 {
        if beam_count != 3 || self.no_slope() || self.beam_spacing != 3 {
            return 0;
        }
        if (is_flat && dictator != target_line) || dictator != pointer || interval == 0 {
            return 0;
        }
        if (self.up && (dictator + 4) % 4 == 3) || (!self.up && (dictator + 4) % 4 == 1) {
            return 0;
        }
        *beam_dist += SP / 16;
        if self.up {
            -SP / 8
        } else {
            SP / 8
        }
    }
}

/// The two beam anchors and spacing calculateAnchors produces, in fixed
/// units local to the staff top (`start_y`/`end_y`) and absolute page x.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BeamAnchors {
    pub start_x: i32,
    pub start_y: i32,
    pub end_x: i32,
    pub end_y: i32,
    pub beam_dist: i32,
}

/// // Port of `BeamTremoloLayout::calculateAnchors`
/// (`beamtremololayout.cpp:591-782`), without the cross-staff-between and
/// tablature branches handled elsewhere. `group` holds the indices into
/// `events` of the beam elements (chords and rests) in time order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn calculate_anchors(
    events: &[(i32, &Atom)],
    group: &[usize],
    up: bool,
    tremolo: bool,
    strokes: Strokes,
    staff_lines: i32,
    stems: &mut [Option<(bool, i32)>],
) -> Option<BeamAnchors> {
    if group.is_empty() {
        return None;
    }
    let beam_spacing = if strokes.use_wide_beams { 4 } else { 3 };
    let beam_width = strokes.beam_width;
    let mut default_lengths = Vec::with_capacity(group.len());
    for &index in group {
        let event = events[index].1;
        if event.chord.is_some() {
            let length = default_stem_length(events, index, up);
            stems[index] = Some((up, length));
            default_lengths.push(length);
        } else {
            default_lengths.push(0);
        }
    }
    let start_chord_position = (0..group.len()).find(|&p| events[group[p]].1.chord.is_some())?;
    let end_chord_position = (0..group.len())
        .rev()
        .find(|&p| events[group[p]].1.chord.is_some())
        .unwrap_or(start_chord_position);
    let mut note_positions = Vec::new();
    for &index in group {
        if let Some(chord) = events[index].1.chord.as_ref() {
            for note in &chord.notes {
                note_positions.push(NotePosition::new(note.line, 0));
            }
        }
    }
    note_positions.sort();
    let data = BeamData {
        events,
        group,
        up,
        tremolo_sign: tremolo,
        strokes,
        use_wide_beams: strokes.use_wide_beams,
        staff_lines,
        beam_spacing,
        beam_width,
        default_lengths,
        note_positions,
    };
    let is_grace = data.event(0).grace;
    let is_small = false; // ldata->mag() is 1 for the normal chords reaching here
    let _ = is_grace;
    let start_cr_position = 0;
    let end_cr_position = group.len() - 1;
    let start_anchor = data.chord_beam_anchor(start_chord_position, AnchorType::Start);
    let end_anchor = data.chord_beam_anchor(end_chord_position, AnchorType::End);
    let start_length = data.default_lengths[start_chord_position];
    let end_length = data.default_lengths[end_chord_position];
    let start_anchor_base = start_anchor.1 + if up { start_length } else { -start_length };
    let end_anchor_base = end_anchor.1 + if up { end_length } else { -end_length };
    let start_chord = data.chord(start_chord_position).unwrap();
    let end_chord = data.chord(end_chord_position).unwrap();
    let start_note = if up {
        up_line(start_chord)
    } else {
        down_line(start_chord)
    };
    let end_note = if up {
        up_line(end_chord)
    } else {
        down_line(end_chord)
    };
    let start_pos = NotePosition::new(start_note, 0);
    let end_pos = NotePosition::new(end_note, 0);
    let interval = (start_note - end_note).abs();
    let is_start_dictator = if up {
        start_pos < end_pos
    } else {
        start_pos > end_pos
    };
    let mut dictator = round_div(
        if is_start_dictator {
            start_anchor.1
        } else {
            end_anchor.1
        },
        QS,
    );
    let mut pointer = round_div(
        if is_start_dictator {
            end_anchor.1
        } else {
            start_anchor.1
        },
        QS,
    );
    let target_line = data.get_target_staff_line(start_chord_position, end_chord_position);
    let closest_chords: Vec<usize> = (0..group.len()).filter(|&p| data.is_chord(p)).collect();
    let slant = data.compute_desired_slant(
        start_pos,
        end_pos,
        &closest_chords,
        target_line,
        dictator,
        pointer,
        CrossStaffBeamPosition::Invalid,
    );
    let is_flat = slant == 0;
    let special_slant = if is_flat {
        data.get_slope_constraint(start_pos, end_pos)
    } else {
        SlopeConstraint::NoConstraint
    };
    let force_flat = special_slant == SlopeConstraint::Flat;
    let small_slant = special_slant == SlopeConstraint::SmallSlope;
    if is_flat {
        dictator = if up {
            dictator.min(pointer)
        } else {
            dictator.max(pointer)
        };
        pointer = dictator;
    } else if (dictator > pointer)
        != if is_start_dictator {
            start_pos > end_pos
        } else {
            end_pos > start_pos
        }
    {
        dictator = pointer - slant;
    } else {
        pointer = dictator + slant;
    }
    let is_ascending = start_pos > end_pos;
    let beam_count_d = data.chord_position_stroke_count(if is_start_dictator {
        start_chord_position
    } else {
        end_chord_position
    });
    let beam_count_p = data.chord_position_stroke_count(if is_start_dictator {
        end_chord_position
    } else {
        start_chord_position
    });
    let _ = (start_anchor_base, end_anchor_base);
    let stem_length_dictator = round_div(
        if is_start_dictator {
            start_length
        } else {
            end_length
        },
        QS,
    )
    .abs();
    if end_anchor.0 > start_anchor.0 {
        data.set_small_inner_beam_pos(&mut dictator, &mut pointer, is_flat, is_small);
        if !is_small {
            data.offset_beam_with_anchor_shortening(
                &mut dictator,
                &mut pointer,
                is_start_dictator,
                stem_length_dictator,
                target_line,
                is_ascending,
            );
        }
        data.offset_beam_to_remove_collisions(
            &mut dictator,
            &mut pointer,
            start_anchor.0,
            end_anchor.0,
            is_flat,
            is_start_dictator,
        );
    }
    let beam_count = beam_count_d.max(beam_count_p);
    let elements: Vec<ElementStroke> = (0..group.len())
        .map(|position| ElementStroke {
            is_chord: data.is_chord(position),
            strokes: data.chord_position_stroke_count(position),
        })
        .collect();
    if !is_grace {
        set_valid_beam_positions(
            up,
            is_flat,
            is_ascending,
            is_start_dictator,
            &mut dictator,
            &mut pointer,
            beam_count_d,
            beam_count_p,
            staff_lines,
            beam_spacing,
            &elements,
        );
    }
    if !force_flat {
        data.add_middle_line_slant(
            &mut dictator,
            pointer,
            beam_count,
            target_line,
            interval,
            if small_slant { 1 } else { slant },
            is_small,
        );
    }
    let mut start_y = QS * if is_start_dictator { dictator } else { pointer };
    let mut end_y = QS * if is_start_dictator { pointer } else { dictator };
    let mut beam_dist = beam_spacing * QS;
    // `Beam::userModified()` is not represented in the pivot model: add8th
    // stays enabled.
    let delta = data.add_8th_space_slant(
        dictator,
        pointer,
        beam_count,
        interval,
        target_line,
        is_flat,
        &mut beam_dist,
    );
    if delta != 0 {
        if is_start_dictator {
            start_y += delta;
        } else {
            end_y += delta;
        }
    }
    let start_x = data.chord_beam_anchor_x(start_cr_position, AnchorType::Start);
    let end_x = data.chord_beam_anchor_x(end_cr_position, AnchorType::End);
    Some(BeamAnchors {
        start_x,
        start_y,
        end_x,
        end_y,
        beam_dist,
    })
}
