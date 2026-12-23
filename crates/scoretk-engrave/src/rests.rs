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

/// Vertical extent of a rest glyph at its natural line, in staff-local
/// coordinates. // Port of `RestLayout::fillShape` (`restlayout.cpp:145-149`):
/// collision resolution uses the glyph's shape, not its origin.
pub(crate) fn rest_shape(event: &Atom, centre: i32) -> Option<(i32, i32)> {
    let AtomKind::Rest { duration, .. } = event.kind else {
        return None;
    };
    let glyph = glyph(rest_name(duration))?;
    Some((
        centre + units_to_fixed(glyph.bbox[1]),
        centre + units_to_fixed(glyph.bbox[3]),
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
        top = top.min(centre + units_to_fixed(head.bbox[1]));
        bottom = bottom.max(centre + units_to_fixed(head.bbox[3]));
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
    let voice_offset = |voice: u32, index: usize| {
        if offset_voices.get(index).copied().unwrap_or(false) {
            if voice.is_multiple_of(2) {
                -SP
            } else {
                SP
            }
        } else {
            0
        }
    };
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
        let centre = staff_y + HALF_SP + voice_offset(event.voice, index);
        let AtomKind::Rest { duration, .. } = event.kind else {
            continue;
        };
        let whole_or_half = matches!(duration, 1 | 2);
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
            let (rest_top, rest_bottom) =
                rest_shape(event, centre + offsets[index]).unwrap_or((centre, centre));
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
                rest_top - margin > 3 * SP - min_clearance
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
            let first_y =
                staff_y + HALF_SP + voice_offset(first_event.voice, first) + offsets[first];
            let second_y =
                staff_y + HALF_SP + voice_offset(second_event.voice, second) + offsets[second];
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
    let rest_signature = |event: &Atom| match event.kind {
        AtomKind::Rest {
            duration,
            dots,
            measure,
        } => Some((duration, dots, measure)),
        _ => None,
    };
    let mut skip = vec![false; events.len()];
    // Every voice of one segment holds the same rest: superpose them.
    let mut start = 0;
    while start < events.len() {
        let first = events[start].1;
        let mut end = start + 1;
        while end < events.len()
            && events[end].1.measure == first.measure
            && events[end].1.segment == first.segment
        {
            end += 1;
        }
        let chord_rests: Vec<usize> = (start..end)
            .filter(|&index| {
                matches!(
                    events[index].1.kind,
                    AtomKind::Chord | AtomKind::Rest { .. }
                )
            })
            .collect();
        let same_x = chord_rests
            .iter()
            .all(|&index| (events[index].0 - events[chord_rests[0]].0).abs() <= SP / 4);
        let mut voices: Vec<u32> = chord_rests
            .iter()
            .map(|&index| events[index].1.voice)
            .collect();
        voices.sort_unstable();
        voices.dedup();
        if chord_rests.len() >= 2 && same_x && voices.len() >= 2 {
            let signature = rest_signature(events[chord_rests[0]].1);
            // La fusion automatique (Merge_rests_engraver) ne porte que sur
            // les silences ordinaires ; les silences de mesure restent gérés
            // par la propriété mergeMatchingRests (test
            // merged_and_moved_rests_keep_their_source).
            let ordinary = signature.is_some_and(|(_, _, measure)| !measure);
            if ordinary
                && signature.is_some()
                && chord_rests
                    .iter()
                    .all(|&index| rest_signature(events[index].1) == signature)
            {
                let keep = chord_rests
                    .iter()
                    .copied()
                    .min_by_key(|&index| events[index].1.voice)
                    .unwrap();
                for &index in &chord_rests {
                    offset_voices[index] = false;
                    skip[index] = index != keep;
                }
            }
        }
        start = end;
    }
    if !merge_matching {
        return skip;
    }
    for index in 0..events.len() {
        if skip[index] {
            continue;
        }
        let Some(rest_sig) = rest_signature(events[index].1) else {
            continue;
        };
        let Some(other) = (0..events.len()).find(|&other| {
            other != index
                && !skip[other]
                && (events[other].0 - events[index].0).abs() <= SP / 4
                && events[other].1.voice != events[index].1.voice
                && rest_signature(events[other].1) == Some(rest_sig)
        }) else {
            continue;
        };
        offset_voices[index] = false;
        offset_voices[other] = false;
        // One rest per segment: keep the lower voice's glyph, which is the
        // first one MuseScore visits in `measure->el()` track order.
        if events[index].1.voice > events[other].1.voice {
            skip[index] = true;
        } else {
            skip[other] = true;
        }
    }
    skip
}
