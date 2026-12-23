// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/restlayout.cpp` of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026: the `EngravingItem` graph is replaced by the
// page's atom list, and the glyph shapes by plain vertical intervals.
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

//! Vertical placement of rests: natural line, voice offset, collision
//! resolution and matching-rest merges.
//!
//! // Port of `RestLayout::layoutRest` and `resolveVerticalRestConflicts`
//! (`restlayout.cpp`). Coordinates are fixed 1/1024 staff spaces relative to
//! the staff's top line, y growing downwards; glyph `bbox` values are SMuFL
//! font units with y growing upwards, so a glyph box is
//! `top = centre - bbox[3]`, `bottom = centre - bbox[1]`.

use alloc::vec;
use alloc::vec::Vec;

use scoretk_smufl::{glyph, units_to_fixed};

use crate::atoms::{rest_name, Atom, AtomKind, ChordAtom};
use crate::style::{HALF_SP, SP};

/// Staff lines of the engraved staves. // `StaffType::lines()`: the page only
/// draws five-line staves.
const STAFF_LINES: i32 = 5;

/// // Port of `RestLayout::computeNaturalLine` (`restlayout.cpp:770-774`):
/// the middle line, rounded down for an odd number of lines.
fn natural_line(lines: i32) -> i32 {
    if lines % 2 != 0 {
        lines / 2
    } else {
        (lines + 1) / 2
    }
}

/// One spatium step per voice, up for voices 0 and 2, down for 1 and 3.
// // Port of the tail of `RestLayout::computeVoiceOffset`
// (`restlayout.cpp:757-765`), with the default `multiVoiceRestTwoSpaceOffset`
// false (one space).
fn voice_offset(offset_voices: bool, voice: u32) -> i32 {
    if !offset_voices {
        return 0;
    }
    if voice.is_multiple_of(2) {
        -1
    } else {
        1
    }
}

/// // Port of `Rest::isWholeRest` (`rest.cpp:364-369`): a whole rest, or a
/// measure rest shorter than two whole notes.
fn is_whole_rest(duration: u8, measure: bool, ticks: i32) -> bool {
    duration == 2 && !(measure && ticks >= 2 * 1920)
}

/// // Port of `Rest::isBreveRest` (`rest.cpp:371-376`): a breve, or a measure
/// rest of two whole notes or more.
fn is_breve_rest(duration: u8, measure: bool, ticks: i32) -> bool {
    duration == 1 || (measure && ticks >= 2 * 1920)
}

/// // Port of `RestLayout::computeWholeOrBreveRestOffset`
/// (`restlayout.cpp:767-782`), in one-space steps.
fn whole_or_breve_offset(
    duration: u8,
    measure: bool,
    ticks: i32,
    voice_offset: i32,
    lines: i32,
) -> i32 {
    if is_whole_rest(duration, measure, ticks) {
        // A whole rest sits one line above the middle line, except when the
        // voice offset already puts it there or below.
        let move_to_line_above = lines > 5
            || ((lines > 1 || voice_offset == -1 || voice_offset == 2)
                && !(voice_offset == -2 || voice_offset == 1));
        if move_to_line_above {
            return -1;
        }
    } else if is_breve_rest(duration, measure, ticks) && lines == 1 {
        return 1;
    }
    0
}

/// Line of a rest's glyph origin: `naturalLine + voiceOffset +
/// wholeRestOffset` (`restlayout.cpp:157-160`).
fn rest_line(event: &Atom, offset_voices: bool, lines: i32) -> i32 {
    let voice = voice_offset(offset_voices, event.voice);
    let AtomKind::Rest {
        duration, measure, ..
    } = event.kind
    else {
        return natural_line(lines) + voice;
    };
    natural_line(lines)
        + voice
        + whole_or_breve_offset(duration, measure, event.ticks, voice, lines)
}

/// y of a rest's glyph origin, staff-local (`ldata->setPosY(finalLine *
/// lineDist * spatium)`, `restlayout.cpp:162`).
fn rest_base_y(event: &Atom, staff_y: i32, offset_voices: bool) -> i32 {
    staff_y + rest_line(event, offset_voices, STAFF_LINES) * SP
}

/// Glyph origin of a rest, for the page pass.
pub(crate) fn rest_origin(event: &Atom, staff_y: i32, offset_voices: bool) -> i32 {
    rest_base_y(event, staff_y, offset_voices)
}

/// Real duration of an event, in MuseScore ticks: `Atom::ticks` is the
/// nominal `ChordRest::ticks()` and ignores the n-olet ratios, while
/// `actualTicks()` divides by each tuplet ratio (`durationelement.cpp:84-114`).
fn actual_ticks(event: &Atom) -> i64 {
    let mut ticks = i64::from(event.ticks);
    for tuplet in &event.tuplets {
        if tuplet.ratio_num > 0 {
            ticks = ticks * tuplet.ratio_den / tuplet.ratio_num;
        }
    }
    ticks
}

/// `[start, end)` of an event in its measure, in MuseScore ticks. A measure
/// rest occupies the whole measure (`ChordRest::ticks()` is the measure
/// length), so it overlaps every event of that measure.
fn event_span(event: &Atom) -> (i64, i64) {
    if matches!(event.kind, AtomKind::Rest { measure: true, .. }) {
        return (i64::from(event.tick), i64::MAX);
    }
    let start = i64::from(event.tick);
    (start, start + actual_ticks(event))
}

/// // Port of `Measure::hasVoices` (`measure.cpp:2360-2419`): true when a
/// chord or rest of voices 2 to 4 of the **same measure** overlaps the rest's
/// interval. Ticks are measure-relative, so measures are compared by identity,
/// never by tick alone.
fn has_voices(events: &[(i32, &Atom)], index: usize) -> bool {
    let rest = events[index].1;
    let (start, end) = event_span(rest);
    events.iter().enumerate().any(|(other, (_, event))| {
        other != index
            && event.measure == rest.measure
            && event.voice >= 1
            && matches!(event.kind, AtomKind::Chord | AtomKind::Rest { .. })
            && {
                let (other_start, other_end) = event_span(event);
                other_start < end && start < other_end
            }
    })
}

/// Per-event `RestLayout::computeVoiceOffset` decision (`restlayout.cpp:694-
/// 765`), before the matching-rest merge: a rest of voice 2 or more, or a rest
/// whose measure has voices under it, is offset.
pub(crate) fn plan_voice_offsets(events: &[(i32, &Atom)]) -> Vec<bool> {
    events
        .iter()
        .enumerate()
        .map(|(index, (_, event))| {
            matches!(event.kind, AtomKind::Rest { .. })
                && (event.voice > 0 || has_voices(events, index))
        })
        .collect()
}

/// Glyph drawn at `y`, after the voice and collision moves: the line is
/// re-derived from the final position (`RestLayout::updateSymbol`,
/// `restlayout.cpp:784-794`).
pub(crate) fn rest_glyph(event: &Atom, y: i32) -> &'static str {
    let AtomKind::Rest {
        duration, measure, ..
    } = event.kind
    else {
        return "restQuarter";
    };
    rest_symbol(
        duration,
        measure,
        event.ticks,
        y.div_euclid(SP),
        STAFF_LINES,
    )
}

/// Width of a rest without its ledger line (`symWidthNoLedgerLines`).
pub(crate) fn rest_no_ledger_width(event: &Atom) -> i32 {
    let AtomKind::Rest {
        duration, measure, ..
    } = event.kind
    else {
        return SP;
    };
    rest_width_no_ledger(duration, measure, event.ticks)
}

/// Half-space line of a rest's dots (`Rest::getDotline`).
pub(crate) fn rest_dot_line(event: &Atom) -> i32 {
    match event.kind {
        AtomKind::Rest { duration, .. } => dot_line(duration),
        _ => 0,
    }
}

/// Base SMuFL glyph of a rest, before the ledger-line variant.
// // Port of `Rest::getSymbol` (`rest.cpp:246-284`) without the `line` test: a
// measure rest of two whole notes or more is drawn as a breve.
fn rest_base_name(duration: u8, measure: bool, ticks: i32) -> &'static str {
    if duration == 2 && measure && ticks >= 2 * 1920 {
        "restDoubleWhole"
    } else {
        rest_name(duration)
    }
}

/// // Port of `Rest::getSymbol` (`rest.cpp:246-284`): the glyph depends on the
/// line it ends on, with a ledger-line variant off the staff.
fn rest_symbol(duration: u8, measure: bool, ticks: i32, line: i32, lines: i32) -> &'static str {
    let base = rest_base_name(duration, measure, ticks);
    if line < 0 || line >= lines {
        return match base {
            "restWhole" => "restWholeLegerLine",
            "restHalf" => "restHalfLegerLine",
            "restDoubleWhole" => "restDoubleWholeLegerLine",
            _ => base,
        };
    }
    base
}

/// // Port of `Rest::symWidthNoLedgerLines` (`rest.cpp:286-299`): the width of
/// the base glyph, without the ledger line.
fn rest_width_no_ledger(duration: u8, measure: bool, ticks: i32) -> i32 {
    glyph(rest_base_name(duration, measure, ticks))
        .map(|glyph| units_to_fixed(glyph.bbox[2] - glyph.bbox[0]))
        .unwrap_or(SP)
}

/// // Port of `Rest::getDotline` (`rest.cpp:339-361`), in half spaces from the
/// rest origin, positive downwards.
pub(crate) fn dot_line(duration: u8) -> i32 {
    match duration {
        7 | 8 => -3,  // 32nd, 64th
        9..=12 => -5, // 128th and shorter
        2 => 1,       // whole and measure rests
        _ => -1,
    }
}

/// Vertical extent of a rest glyph at `centre`, in staff-local coordinates.
/// // Port of `RestLayout::fillShape` (`restlayout.cpp:145-149`): collision
/// resolution uses the glyph's shape, not its origin.
pub(crate) fn rest_shape(event: &Atom, centre: i32) -> Option<(i32, i32)> {
    let AtomKind::Rest {
        duration, measure, ..
    } = event.kind
    else {
        return None;
    };
    let line = centre.div_euclid(SP);
    let name = rest_symbol(duration, measure, event.ticks, line, STAFF_LINES);
    let glyph = glyph(name)?;
    Some((
        centre - units_to_fixed(glyph.bbox[3]),
        centre - units_to_fixed(glyph.bbox[1]),
    ))
}

/// Vertical extent of a chord's noteheads and stem, staff-local.
/// // Port of `Chord::shape()` as used by `RestLayout::resolveRestVSChord`
/// (`restlayout.cpp:230-240`): invisible elements and arpeggios are removed;
/// the head and stem are the parts that overlap a neighbouring voice's rest.
pub(crate) fn chord_shape(
    event: &Atom,
    staff_y: i32,
    stem: Option<(bool, i32)>,
) -> Option<(i32, i32)> {
    let chord: &ChordAtom = event.chord.as_ref()?;
    let mut top = i32::MAX;
    let mut bottom = i32::MIN;
    for note in &chord.notes {
        let head = glyph(note.head)?;
        let centre = staff_y + note.line * HALF_SP;
        top = top.min(centre - units_to_fixed(head.bbox[3]));
        bottom = bottom.max(centre - units_to_fixed(head.bbox[1]));
    }
    if let Some((up, length)) = stem {
        let anchor = if up {
            staff_y + chord.notes.first()?.line * HALF_SP
        } else {
            staff_y + chord.notes.last()?.line * HALF_SP
        };
        if up {
            top = top.min(anchor - length);
        } else {
            bottom = bottom.max(anchor + length);
        }
    }
    (top <= bottom).then_some((top, bottom))
}

/// Rest offsets from `RestLayout::resolveVerticalRestConflicts`
/// (`restlayout.cpp:178-199`): a rest first moves away from the chords of the
/// other voice (`:201-270`) and then away from the other voice's rest
/// (`:278-362`). `computeVoiceOffset` has already put the two voices on
/// opposite sides of their natural line; these are the remaining collision
/// corrections, indexed like the system's event list.
pub(crate) fn plan_rest_offsets(
    events: &[(i32, &Atom)],
    staff_y: i32,
    offset_voices: &[bool],
    stems: &[Option<(bool, i32)>],
    skipped: &[bool],
) -> Vec<i32> {
    let offset = |index: usize| offset_voices.get(index).copied().unwrap_or(false);
    let mut offsets = vec![0; events.len()];
    // A merged duplicate is not drawn, so it must not push the surviving
    // rest either (`RestLayout::resolveVerticalRestConflicts` only lays out
    // the rests that are kept).
    let rests: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|&(index, (_, event))| {
            matches!(event.kind, AtomKind::Rest { .. })
                && !skipped.get(index).copied().unwrap_or(false)
        })
        .map(|(index, _)| index)
        .collect();
    for &index in &rests {
        let (rx, event) = events[index];
        let centre = rest_base_y(event, staff_y, offset(index)) + offsets[index];
        let AtomKind::Rest { duration, .. } = event.kind else {
            continue;
        };
        let whole_or_half = is_whole_rest(
            duration,
            matches!(event.kind, AtomKind::Rest { measure: true, .. }),
            event.ticks,
        ) || duration == 3;
        let min_clearance = if whole_or_half {
            55 * SP / 100
        } else {
            35 * SP / 100
        };
        for (other, (cx, chord_event)) in events.iter().enumerate() {
            if other == index || chord_event.chord.is_none() || chord_event.voice == event.voice {
                continue;
            }
            // The upstream pass is per segment (`collectChordsAndRest`,
            // `restlayout.cpp:178`); our events share one x per segment.
            if (cx - rx).abs() > SP / 4 {
                continue;
            }
            let Some((top, bottom)) =
                chord_shape(chord_event, staff_y, stems.get(other).copied().flatten())
            else {
                continue;
            };
            let (rest_top, rest_bottom) = rest_shape(
                event,
                rest_base_y(event, staff_y, offset(index)) + offsets[index],
            )
            .unwrap_or((centre, centre));
            let rest_above = event.voice < chord_event.voice;
            let clearance = if rest_above {
                top - rest_bottom
            } else {
                rest_top - bottom
            };
            let margin = clearance - min_clearance;
            if margin >= 0 {
                continue;
            }
            let up_sign = if rest_above { -1 } else { 1 };
            // Half-space steps once the rest leaves the staff
            // (`restlayout.cpp:255-266`).
            let outside = if rest_above {
                rest_bottom + margin < min_clearance
            } else {
                rest_top - margin > (STAFF_LINES - 1) * SP - min_clearance
            };
            let step = if outside { SP / 2 } else { SP };
            let steps = (-margin + step - 1) / step;
            offsets[index] += steps * step * up_sign;
        }
    }
    // Two rests of the same segment also move apart (`resolveRestVSRest`).
    for (position, &first) in rests.iter().enumerate() {
        for &second in rests.iter().skip(position + 1) {
            if (events[first].0 - events[second].0).abs() > SP / 4 {
                continue;
            }
            let first_event = events[first].1;
            let second_event = events[second].1;
            let first_above = first_event.voice < second_event.voice;
            let first_y = rest_base_y(first_event, staff_y, offset(first)) + offsets[first];
            let second_y = rest_base_y(second_event, staff_y, offset(second)) + offsets[second];
            let (Some((a0, a1)), Some((b0, b1))) = (
                rest_shape(first_event, first_y),
                rest_shape(second_event, second_y),
            ) else {
                continue;
            };
            let clearance = if first_above { b0 - a1 } else { a0 - b1 };
            let margin = clearance - 55 * SP / 100;
            if margin >= 0 {
                continue;
            }
            let steps = (-margin + SP - 1) / SP;
            let first_steps = steps / 2;
            let second_steps = steps - first_steps;
            let sign = if first_above { -1 } else { 1 };
            offsets[first] += first_steps * SP * sign;
            offsets[second] -= second_steps * SP * sign;
        }
    }
    offsets
}

/// Matching rests in every voice of a segment are merged into one rest.
///
/// // Port of `Rest_collision::process` (`lily/rest-collision.cc`): when every
/// voice of the column holds a rest, the rests are superposed on the neutral
/// line and only one glyph is drawn. MuseScore reaches the same result through
/// `RestLayout::computeVoiceOffset` (`restlayout.cpp:724-753`), which also
/// merges matching rests when the staff's `<mergeMatchingRests>` property is
/// on. Returns the events to skip; also clears `offset_voices` for the merged
/// rests.
pub(crate) fn plan_rest_merges(
    events: &[(i32, &Atom)],
    offset_voices: &mut [bool],
    merge_matching: bool,
) -> Vec<bool> {
    let mut skip = vec![false; events.len()];
    if !merge_matching {
        return skip;
    }
    // // Port of the merge block of `RestLayout::computeVoiceOffset`
    // (`restlayout.cpp:724-753`), run per segment: a rest merges only when
    // *every* other voice present at the segment holds a matching rest; a
    // chord or a different rest breaks the loop and nothing merges.
    let match_key = |event: &Atom| match event.kind {
        AtomKind::Rest {
            duration,
            dots,
            measure,
        } => Some((duration, dots, measure, actual_ticks(event))),
        _ => None,
    };
    let mut groups: Vec<(usize, u16, Vec<usize>)> = Vec::new();
    for (index, (_, event)) in events.iter().enumerate() {
        match groups
            .iter_mut()
            .find(|group| group.0 == event.measure && group.1 == event.segment)
        {
            Some(group) => group.2.push(index),
            None => groups.push((event.measure, event.segment, vec![index])),
        }
    }
    for (_, _, group) in groups {
        let elements: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&index| {
                matches!(
                    events[index].1.kind,
                    AtomKind::Chord | AtomKind::Rest { .. }
                )
            })
            .collect();
        if elements.len() < 2 {
            continue;
        }
        let Some(key) = match_key(events[elements[0]].1) else {
            continue;
        };
        if !elements
            .iter()
            .all(|&index| match_key(events[index].1) == Some(key))
        {
            continue;
        }
        // One rest per segment: keep the lower voice's glyph, the first one
        // MuseScore visits in `measure->el()` track order.
        let keep = elements
            .iter()
            .copied()
            .min_by_key(|&index| events[index].1.voice)
            .unwrap();
        for &index in &elements {
            offset_voices[index] = false;
            skip[index] = index != keep;
        }
    }
    skip
}
