// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/beamlayout.cpp:247-252, 555-623,
// 1323` (`layout1`, `BeamLayout::beamGraceNotes`, beamlets),
// `beamtremololayout.cpp` (the `isGrace` paths of `calculateAnchors`) and
// `stemlayout.cpp:42-182` (`calcDefaultStemLength` of a grace chord) of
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
// <https://www.gnu.org/licenses/>.

//! The beams of grace notes. They never join the beams of the main chords:
//! each side of a main chord beams its own grace notes.
//!
//! Not ported: an explicit beam mode or beam direction of a grace note (the
//! model has none), cross-staff grace beams and `calc4BeamsException`.

use alloc::vec::Vec;

use scoretk_core::model::StemDirection;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::atoms::{duration_ticks, Atom};
use crate::display::{DisplayItem, ItemKind};
use crate::grace::{scaled, GRACE_MAG};
use crate::layout::{is_beamlet_before, staff_len, stem_anchor_offset, BeamAxis, DrawnBeam};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// A quarter space, the unit of `BeamTremoloLayout`.
const QS: i32 = SP / 4;
/// `beamDist` of a normal staff, 0.75 sp.
const BEAM_DIST: i32 = 768;
/// `_maxSlopes` (`beamtremololayout.cpp:40`).
const MAX_SLOPES: [i32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// `minStemLength` (`beamtremololayout.cpp:88-100`).
const MIN_STEM_LENGTHS: [i32; 8] = [11, 13, 15, 18, 21, 24, 27, 30];

/// The runs `beamGraceNotes` beams among the grace notes of one side of a
/// chord, in written order: consecutive notes shorter than a quarter, two at
/// least. `beams` is the number of beams of a note.
pub(crate) fn runs(indices: &[usize], beams: impl Fn(usize) -> u8) -> Vec<Vec<usize>> {
    indices
        .split(|&index| beams(index) == 0)
        .filter(|run| run.len() > 1)
        .map(<[usize]>::to_vec)
        .collect()
}

/// One side of a main chord: voice, measure, chord rank, before.
type Side = (u32, usize, u32, bool);

/// The grace beams of one staff and their directions.
pub(crate) fn drawn(events: &[(i32, &Atom)]) -> Vec<DrawnBeam> {
    let mut sides: Vec<(Side, Vec<usize>)> = Vec::new();
    for (index, (_, event)) in events.iter().enumerate() {
        let Some(grace) = event.id.grace.filter(|_| event.grace) else {
            continue;
        };
        let key = (event.voice, event.measure, event.id.chord, grace.before);
        match sides.iter_mut().find(|(side, _)| *side == key) {
            Some((_, indices)) => indices.push(index),
            None => sides.push((key, alloc::vec![index])),
        }
    }
    let mut beams = Vec::new();
    for ((voice, measure, rank, _), indices) in sides {
        for group in runs(&indices, |index| events[index].1.beams) {
            // `Measure::hasVoices` over the beam's tick, which is the main
            // chord's, and the sum of its notes' lengths.
            let start = events
                .iter()
                .map(|(_, event)| event)
                .find(|event| {
                    !event.grace
                        && event.voice == voice
                        && event.measure == measure
                        && event.id.chord == rank
                })
                .map_or(0, |event| event.tick);
            let length: i32 = group
                .iter()
                .filter_map(|&index| events[index].1.chord.as_ref())
                .map(|chord| duration_ticks(chord.duration, chord.dots))
                .sum();
            let multi_voice = events.iter().any(|(_, event)| {
                event.measure == measure
                    && event.voice != 0
                    && event.tick < start + length
                    && event.tick + event.ticks > start
            });
            // `layout1` (`beamlayout.cpp:247-252`): unlike a main beam, a
            // grace beam ignores the stem direction of its chords.
            let up = match events[group[0]].1.beam_dir {
                Some(StemDirection::Up) => true,
                Some(StemDirection::Down) => false,
                _ => !multi_voice || voice.is_multiple_of(2),
            };
            beams.push(DrawnBeam {
                chords: group.clone(),
                group,
                up,
                tremolo: false,
            });
        }
    }
    beams
}

/// One chord of a grace beam, lengths in 1/1024 sp, lines in half spaces.
struct Member<'a> {
    top: i32,
    bottom: i32,
    lines: Vec<i32>,
    head: &'a str,
    beams: i32,
    /// Left edge of the stem.
    stem_left: i32,
    /// `defaultStemLength`, from the far note.
    length: i32,
}

/// `calcDefaultStemLength` (`stemlayout.cpp:42-160`) of a beamed grace chord
/// whose heads lie from line `top` to line `bottom`.
fn default_length(top: i32, bottom: i32, head: &str, up: bool, beams: i32) -> i32 {
    let default = 14
        + match beams {
            ..=2 => 0,
            3 => 2,
            _ => (beams - 3) * 3,
        };
    // `stemlayout.cpp:67-69`: `extraHeight` is the far note's SMuFL anchor
    // divided by the chord's intrinsic magnitude, so in quarter spaces it is
    // the raw anchor at magnitude 1.
    let anchor = (stem_anchor_offset(head, up, 1024).abs() * 4 / SP).max(0);
    let shortest = 10 + anchor;
    let end = if up {
        top * 2 - default
    } else {
        bottom * 2 + default
    };
    // `stemEndPositionMag`, in 1/1024 qs.
    let end_mag = if up {
        top * 2 * 1024 - default * GRACE_MAG
    } else {
        bottom * 2 * 1024 + default * GRACE_MAG
    };
    // `minStaffOverlap` of a chord that is not full size: the second line
    // from the far side of the staff.
    let middle = if up { 12 } else { 4 };
    let (outside, inside) = if up {
        (-3 * 1024 - end_mag, end > middle)
    } else {
        (end_mag - 19 * 1024, end < middle)
    };
    let mut ideal = default;
    if outside >= 0 {
        // `maxReduction` without hook, no exception below full size. The
        // extension is rounded away from the staff (`floor` up, `ceil` down).
        const REDUCTIONS: [[i32; 5]; 4] = [
            [1, 2, 3, 4, 4],
            [0, 1, 2, 3, 3],
            [0, 1, 1, 1, 1],
            [0, 0, 0, 1, 1],
        ];
        let half_spaces = (((outside + 1023) / 1024) / 2).min(4) as usize;
        let reduction = REDUCTIONS
            .get(beams as usize)
            .map_or(0, |row| row[half_spaces]);
        ideal = (ideal - reduction).max(shortest);
    } else if !inside {
        // `stemOpticalAdjustment`.
        if beams <= 2 && (end + 4) % 4 == 2 {
            ideal -= 1;
        }
        ideal = ideal.max(shortest);
    }
    // `calcMinStemLength`, beamed.
    let mut minimum = [10, 9, 8, 7][beams.min(3) as usize] + beams * 3 - 1;
    let line = top;
    if beams >= 4 && ((up && line > 0) || (!up && line < 8)) {
        minimum += 1;
    }
    let stem = ideal.max(minimum);
    let mut length = (bottom - top) * 2 * QS + scaled(stem * QS, GRACE_MAG);
    // Reach the middle target with the reduced stem.
    let tip = if up {
        bottom * HALF_SP - length
    } else {
        top * HALF_SP + length
    };
    let extra = if up {
        tip - middle * QS
    } else {
        middle * QS - tip
    };
    length += extra.max(0);
    length
}

/// `round(value / quarter space)`, half away from zero.
fn quarters(value: i32) -> i32 {
    (value + value.signum() * QS / 2) / QS
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slope {
    Free,
    Flat,
    Small,
}

/// `getSlopeConstraint` (`beamtremololayout.cpp:1060-1215`). `start` and
/// `end` are the lines next to the beam of the outer chords.
fn slope_constraint(members: &[Member], up: bool, start: i32, end: i32) -> Slope {
    if start == end {
        return Slope::Flat;
    }
    if members.len() <= 2 {
        return Slope::Free;
    }
    // Lines seen from the beam: the smaller, the closer to it.
    let side = if up { 1 } else { -1 };
    let near = |member: &Member| side * if up { member.top } else { member.bottom };
    let mut lines: Vec<i32> = members
        .iter()
        .flat_map(|member| member.lines.iter().map(|&line| side * line))
        .collect();
    lines.sort_unstable();
    let higher = (side * start).min(side * end);
    if higher > lines[0] {
        return Slope::Flat;
    }
    if higher != lines[0] || higher < lines[1] {
        return Slope::Free;
    }
    if higher > lines[1] || lines.len() < 3 || higher >= lines[2] {
        return Slope::Flat;
    }
    let second = side * start < side * end && near(&members[1]) == higher;
    let second_to_last = side * end < side * start && near(&members[members.len() - 2]) == higher;
    if second || second_to_last {
        Slope::Small
    } else {
        Slope::Flat
    }
}

/// Draws one grace beam and gives its chords their stems: the `isGrace` paths
/// of `calculateAnchors` (`beamtremololayout.cpp:640-790`), which neither
/// shorten the anchors nor snap the beam to the staff lines.
#[allow(clippy::too_many_arguments)] // beam inputs, output list, stems and anchors
pub(crate) fn plan(
    events: &[(i32, &Atom)],
    group: &[usize],
    up: bool,
    system_y: i32,
    mag: i32,
    items: &mut Vec<DisplayItem>,
    stems: &mut [Option<(bool, i32)>],
    axes: &mut [Option<BeamAxis>],
    strokes: Strokes,
) {
    let stem_width = scaled(strokes.stem_width, GRACE_MAG);
    let members: Vec<Member> = group
        .iter()
        .filter_map(|&index| {
            let (x, event) = events[index];
            let chord = event.chord.as_ref()?;
            let lines: Vec<i32> = chord.notes.iter().map(|note| note.line).collect();
            let top = *lines.iter().min()?;
            let bottom = *lines.iter().max()?;
            // The head next to the beam, as `stemUpSE` of the far note.
            let head = chord.notes.first()?.head;
            let head_w = glyph(head).map(|g| units_to_fixed(g.bbox[2])).unwrap_or(SP);
            let beams = i32::from(event.beams);
            Some(Member {
                top,
                bottom,
                lines,
                head,
                beams,
                stem_left: if up {
                    x + scaled(head_w, GRACE_MAG) - stem_width
                } else {
                    x
                },
                length: default_length(top, bottom, head, up, beams),
            })
        })
        .collect();
    if members.len() != group.len() || members.len() < 2 {
        return;
    }
    let (first, last) = (&members[0], &members[members.len() - 1]);
    let x1 = first.stem_left;
    let x2 = last.stem_left + stem_width;
    if x2 <= x1 {
        return;
    }
    let side = if up { 1 } else { -1 };
    // `chordBeamAnchorY`: the default tip, half a full beam towards the note.
    let anchor = |member: &Member| {
        let note = if up { member.bottom } else { member.top };
        note * HALF_SP - side * (member.length - strokes.beam_width / 2)
    };
    let near = |member: &Member| if up { member.top } else { member.bottom };
    let (start, end) = (near(first), near(last));
    // `getTargetStaffLine`, a quarter space past `minStaffOverlap`.
    let target = if up { 13 } else { 3 };
    let start_dictator = if up { start < end } else { start > end };
    let (start_y, end_y) = (quarters(anchor(first)), quarters(anchor(last)));
    let mut dictator = if start_dictator { start_y } else { end_y };
    let mut pointer = if start_dictator { end_y } else { start_y };

    // `computeDesiredSlant`.
    let constraint = slope_constraint(&members, up, start, end);
    let beyond = |y: i32| side * (y - target) >= 0;
    let slant = if (beyond(dictator) && beyond(pointer)) || constraint == Slope::Flat {
        0
    } else if constraint == Slope::Small {
        if dictator > pointer {
            -1
        } else {
            1
        }
    } else {
        // `getMaxSlope` over the space between the outer stems.
        let width = last.stem_left - (first.stem_left + stem_width);
        let max_slope = match width {
            w if w < 3 * SP => 1,
            w if w < 5 * SP => 2,
            w if w < 15 * SP / 2 => 3,
            w if w < 10 * SP => 4,
            w if w < 15 * SP => 5,
            w if w < 20 * SP => 6,
            _ => 7,
        };
        side * max_slope.min(MAX_SLOPES[(start - end).unsigned_abs().min(7) as usize])
    };
    let flat = slant == 0;
    if flat {
        dictator = if up {
            dictator.min(pointer)
        } else {
            dictator.max(pointer)
        };
        pointer = dictator;
    } else if (dictator > pointer)
        != if start_dictator {
            start > end
        } else {
            end > start
        }
    {
        dictator = pointer - slant;
    } else {
        pointer = dictator + slant;
    }

    let beam_count = members.iter().map(|member| member.beams).max().unwrap_or(0);
    // `setSmallInnerBeamPos`: a flat beam far outside the staff keeps its
    // innermost beam half a space inside it.
    let far = members
        .iter()
        .any(|member| (!up && member.bottom < -2) || (up && member.top >= 11));
    if flat && far {
        let inner = dictator * 1024 + (beam_count - 1) * side * 3 * GRACE_MAG;
        if up {
            dictator += (15 * 1024 - inner).div_euclid(1024).min(0);
        } else {
            dictator -= (inner - 1024).div_euclid(1024).min(0);
        }
        pointer = dictator;
    }

    // `offsetBeamToRemoveCollisions`.
    for (position, member) in members.iter().enumerate().skip(1).take(members.len() - 2) {
        // `sameLineException`.
        let at_end = position == 1 || position + 2 == members.len();
        let outer = if position == 1 { first } else { last };
        let other = if position == 1 { last } else { first };
        let same_line = at_end
            && (near(member) == near(outer) || (members.len() == 3 && near(member) == near(other)));
        let minimum =
            MIN_STEM_LENGTHS[(member.beams - 1).clamp(0, 7) as usize] - i32::from(same_line);
        let required = (minimum * GRACE_MAG + 512) / 1024;
        let default = anchor(member);
        let far_note = if up { member.bottom } else { member.top };
        let note_anchor = far_note * HALF_SP + stem_anchor_offset(member.head, up, GRACE_MAG);
        let x = member.stem_left + stem_width / 2;
        let tolerance = -side * strokes.beam_width / 4;
        loop {
            let y1 = if start_dictator { dictator } else { pointer } * QS + tolerance;
            let y2 = if start_dictator { pointer } else { dictator } * QS + tolerance;
            let desired = y1 + (i64::from(y2 - y1) * i64::from(x - x1) / i64::from(x2 - x1)) as i32;
            let reduction = match (dictator - pointer).abs() {
                _ if flat => 0,
                0..=3 => QS,
                4..=6 => 2 * QS,
                _ => 3 * QS,
            };
            if side * (desired - default) <= reduction
                && quarters((desired - note_anchor).abs()) + 1 >= required
            {
                break;
            }
            if flat || dictator == pointer {
                dictator -= side;
                pointer -= side;
            } else if (dictator - pointer).abs() == 1 {
                dictator -= side;
            } else {
                pointer -= side;
            }
        }
    }

    // `addMiddleLineSlant`, unless the constraint forced the beam flat.
    let interval = (start - end).abs();
    let forced = flat && constraint == Slope::Flat;
    if !forced && interval != 0 && pointer == target && (pointer - dictator).abs() < 2 {
        let desired = if flat && constraint == Slope::Small {
            1
        } else {
            slant
        };
        let step = if desired.abs() == 1 || interval == 1 {
            1
        } else {
            2
        };
        dictator = target - side * step;
    }
    // `add8thSpaceSlant`: three beams, flat.
    let mut dictator_y = dictator * QS;
    let mut beam_dist = scaled(BEAM_DIST, GRACE_MAG);
    let quarter = (dictator + 4) % 4;
    if beam_count == 3
        && dictator == pointer
        && interval != 0
        && (!flat || dictator == target)
        && quarter != if up { 3 } else { 1 }
    {
        dictator_y -= side * SP / 8;
        beam_dist += SP / 16;
    }

    let y1 = if start_dictator {
        dictator_y
    } else {
        pointer * QS
    };
    let y2 = if start_dictator {
        pointer * QS
    } else {
        dictator_y
    };
    let beam_y = |x: i32| y1 + (i64::from(y2 - y1) * i64::from(x - x1) / i64::from(x2 - x1)) as i32;
    // Anchors of the grace beam in final page coordinates, read by the stem
    // slash (`tlayout.cpp:5261-5264`).
    let first_index = group[0];
    let last_index = group[group.len() - 1];
    let start_x = events[first_index].0 + staff_len(x1 - events[first_index].0, mag);
    let end_x = events[last_index].0 + staff_len(x2 - events[last_index].0, mag);
    let start_y = system_y + staff_len(y1, mag);
    let end_y = system_y + staff_len(y2, mag);
    for &index in group {
        axes[index] = Some(((start_x, start_y), (end_x, end_y)));
    }
    let width = scaled(strokes.beam_width, GRACE_MAG);
    let mut slab = |from: (usize, i32), to: (usize, i32), offset: i32| {
        let x_of = |(index, x): (usize, i32)| events[index].0 + staff_len(x - events[index].0, mag);
        items.push(DisplayItem::beam(
            ItemKind::Beam,
            x_of(from),
            system_y + beam_y(from.1) + offset - width / 2,
            x_of(to),
            system_y + beam_y(to.1) + offset - width / 2,
            width,
        ));
    };
    for level in 0..beam_count {
        let offset = side * level * beam_dist;
        let mut position = 0;
        while position < members.len() {
            if members[position].beams <= level {
                position += 1;
                continue;
            }
            let from = position;
            while position + 1 < members.len() && members[position + 1].beams > level {
                position += 1;
            }
            let left = members[from].stem_left;
            let right = members[position].stem_left + stem_width;
            if from != position {
                slab((group[from], left), (group[position], right), offset);
            } else {
                // `createBeamletSegment` (`beamlayout.cpp:1316-1325`).
                let length = scaled(strokes.beam_min_len, GRACE_MAG);
                let (a, b) = if is_beamlet_before(events, group, from, level) {
                    (left + stem_width - length, left + stem_width)
                } else {
                    (left, left + length)
                };
                slab((group[from], a), (group[from], b), offset);
            }
            position += 1;
        }
    }
    for (member, &index) in members.iter().zip(group) {
        let far_note = if up { member.bottom } else { member.top };
        let tip = beam_y(member.stem_left + stem_width / 2);
        stems[index] = Some((up, (side * (far_note * HALF_SP - tip)).max(0)));
    }
}
