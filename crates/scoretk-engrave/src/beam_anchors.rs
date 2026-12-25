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
//! (`BeamTremoloLayout::calculateAnchors`, `beamtremololayout.cpp`).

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

pub(crate) fn get_outer_beam_pos_offset(
    inner_beam: i32,
    beam_count: i32,
    staff_lines: i32,
    is_up: bool,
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

fn is_64th_beam_exception(beam_spacing: i32, y_pos: i32, staff_lines: i32) -> bool {
    if beam_spacing == 4 {
        return false;
    }
    y_pos == 2 || y_pos == staff_lines * 4 - 2 || y_pos == staff_lines * 4 - 6 || y_pos == -2
}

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
    while !is_beam_valid && guard < 64 {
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
                inner_beam + offset,
                beam_count,
                staff_lines,
                is_up,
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
) {
    let mut are_beams_valid = false;
    let has3 = beam_count_d >= 3 || beam_count_p >= 3;
    let mut guard3 = 0;
    while !are_beams_valid && has3 && beam_spacing != 4 && guard3 < 64 {
        guard3 += 1;
        let dictator_inner =
            *dictator + (beam_count_d - 1) * if is_up { beam_spacing } else { -beam_spacing };
        let outer_dictator_offset = get_outer_beam_pos_offset(
            dictator_inner,
            beam_count_d,
            staff_lines,
            is_up,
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
    // Guard against infinite loops: cap iterations.
    let mut guard = 0;
    while !are_beams_valid && guard < 64 {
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
            for &bc in &[beam_count_d, beam_count_p] {
                curr_offset = find_valid_beam_offset(
                    is_up,
                    *dictator,
                    bc,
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

/// The beams of one staff and their directions. Shared by `plan_beams` and by
/// the curve pass, which needs the final stem of a beamed chord before any
/// system exists: `BeamLayout::createBeams` runs while the measure is laid out
/// (`measurelayout.cpp:1041`), before ties and slurs take their direction.
/// `getMaxSlope` (`beamtremololayout.cpp:1252-1271`), in quarter spaces, for
/// a beam `width_sp` staff spaces long.
pub(crate) fn max_beam_slope(width_sp: i32) -> i32 {
    match width_sp {
        ..3 => 1,
        3..5 => 2,
        5..7 => 3,
        7..10 => 4,
        10..15 => 5,
        15..20 => 6,
        _ => 7,
    }
}
