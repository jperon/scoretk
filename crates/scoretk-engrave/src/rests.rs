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

use crate::atoms::{has_stem, rest_name, Atom, AtomKind, NoteAtom};
use crate::beam_anchors::beamed_default_stem_length;
use crate::grace::{intrinsic_mag, scaled, stem_left};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};
use crate::voices::actual_ticks;
use scoretk_core::model::BeamMode;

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

/// One ink rectangle of a glyph shape: x in system coordinates, y downwards
/// (staff-local), like `ShapeElement`'s `RectF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InkBox {
    x0: i32,
    x1: i32,
    top: i32,
    bottom: i32,
}

impl InkBox {
    /// `RectF::height() <= 0`: a flat box contributes no clearance
    /// (`shape.cpp:264,270`).
    fn is_flat(self) -> bool {
        self.bottom <= self.top
    }
}

/// // Port of `mu::engraving::intersects` (`shape.h:192-198`).
fn intersects(a: i32, b: i32, c: i32, d: i32, min_clearance: i32) -> bool {
    if a == b || c == d {
        return false;
    }
    b + min_clearance > c && a < d + min_clearance
}

/// // Port of `Shape::verticalClearance` (`shape.cpp:256-281`): `below` is
/// under `above`; the smallest gap between horizontally intersecting boxes,
/// negative when they overlap. `None` stands for the upstream `DBL_MAX` (no
/// horizontal overlap at all).
fn vertical_clearance(above: &[InkBox], below: &[InkBox], min_horizontal: i32) -> Option<i32> {
    let mut distance: Option<i32> = None;
    for lower in below {
        if lower.is_flat() {
            continue;
        }
        for upper in above {
            if upper.is_flat() {
                continue;
            }
            if intersects(upper.x0, upper.x1, lower.x0, lower.x1, min_horizontal) {
                let gap = lower.top - upper.bottom;
                distance = Some(distance.map_or(gap, |d: i32| d.min(gap)));
            }
        }
    }
    distance
}

/// Top and bottom of a shape's ink (`Shape::top()`/`bottom()`).
fn envelope(shape: &[InkBox]) -> Option<(i32, i32)> {
    let mut boxes = shape.iter().filter(|b| !b.is_flat());
    let first = boxes.next()?;
    let (mut top, mut bottom) = (first.top, first.bottom);
    for b in boxes {
        top = top.min(b.top);
        bottom = bottom.max(b.bottom);
    }
    Some((top, bottom))
}

/// Ink of a rest glyph and its dots at `(x, y)`.
// // Port of `RestLayout::fillShape` (`restlayout.cpp:823-840`).
fn rest_ink(
    event: &Atom,
    x: i32,
    y: i32,
    dot_note_distance: i32,
    dot_dot_distance: i32,
) -> Vec<InkBox> {
    let AtomKind::Rest {
        duration,
        dots,
        measure,
    } = event.kind
    else {
        return Vec::new();
    };
    let mut shape = Vec::new();
    let name = rest_symbol(
        duration,
        measure,
        event.ticks,
        y.div_euclid(SP),
        STAFF_LINES,
    );
    if let Some(glyph) = glyph(name) {
        shape.push(InkBox {
            x0: x + units_to_fixed(glyph.bbox[0]),
            x1: x + units_to_fixed(glyph.bbox[2]),
            top: y - units_to_fixed(glyph.bbox[3]),
            bottom: y - units_to_fixed(glyph.bbox[1]),
        });
    }
    if let Some(dot) = glyph("augmentationDot") {
        let dot_y = y + dot_line(duration) * HALF_SP;
        // `RestLayout::layoutRest` (`restlayout.cpp:139-140`): the style's
        // `dotNoteDistance` / `dotDotDistance`, scaled by the item magnitude.
        let mut dot_x =
            x + rest_width_no_ledger(duration, measure, event.ticks) + dot_note_distance;
        for _ in 0..dots {
            shape.push(InkBox {
                x0: dot_x + units_to_fixed(dot.bbox[0]),
                x1: dot_x + units_to_fixed(dot.bbox[2]),
                top: dot_y - units_to_fixed(dot.bbox[3]),
                bottom: dot_y - units_to_fixed(dot.bbox[1]),
            });
            dot_x += dot_dot_distance;
        }
    }
    shape
}

/// Ink of a chord's noteheads and stem at `x`.
// // Port of `Chord::shape()` as used by `RestLayout::resolveRestVSChord`
// (`restlayout.cpp:230-240`): invisibles and arpeggios are removed; the heads
// and stem are the parts that overlap a neighbouring voice's rest.
fn chord_ink(
    event: &Atom,
    x: i32,
    staff_y: i32,
    stem: Option<(bool, i32)>,
    strokes: Strokes,
) -> Vec<InkBox> {
    let Some(chord) = event.chord.as_ref() else {
        return Vec::new();
    };
    let mag = intrinsic_mag(chord);
    let mut shape: Vec<InkBox> = chord
        .notes
        .iter()
        .filter_map(|note| head_box(note, x, staff_y, mag))
        .collect();
    // An unbeamed chord keeps its own direction and length, as `place_chord`
    // draws it; `stem` only carries the beam's override.
    let (up, length) = stem.unwrap_or((chord.stem_up, chord.stem_len));
    // `stemLength` runs from the note at the far side of the stem: the bottom
    // one for an up stem (`StemLayout::stemPos`, `stemlayout.cpp:227-242`).
    let lines = chord.notes.iter().map(|note| note.line);
    let (anchor, head) = (
        if up { lines.max() } else { lines.min() },
        chord.notes.first().and_then(|note| glyph(note.head)),
    );
    if let (true, Some(line), Some(head)) = (has_stem(chord.duration), anchor, head) {
        let anchor_y = staff_y + line * HALF_SP;
        let (top, bottom) = if up {
            (anchor_y - length, anchor_y)
        } else {
            (anchor_y, anchor_y + length)
        };
        // Same horizontal position as `place_chord`: an up stem stands on the
        // SMuFL stem anchor (`StemLayout::stemPosX`, `stemlayout.cpp:187`).
        let head_w = units_to_fixed(head.bbox[2] - head.bbox[0]);
        let x0 = if chord.grace {
            stem_left(x, head_w, up, mag, strokes)
        } else {
            let left = units_to_fixed(head.bbox[0]);
            x - scaled(left, mag)
                + scaled(
                    strokes.stem_left(crate::layout::stem_anchor_x(head.name, up), up),
                    mag,
                )
        };
        shape.push(InkBox {
            x0,
            x1: x0 + scaled(strokes.stem_width, mag),
            top,
            bottom,
        });
    }
    shape
}

/// Box of one notehead of a chord at `x`, `mag` reducing a grace head.
fn head_box(note: &NoteAtom, x: i32, staff_y: i32, mag: i32) -> Option<InkBox> {
    let head = glyph(note.head)?;
    let centre = staff_y + note.line * HALF_SP;
    Some(InkBox {
        x0: x,
        x1: x + scaled(units_to_fixed(head.bbox[2] - head.bbox[0]), mag),
        top: centre - scaled(units_to_fixed(head.bbox[3]), mag),
        bottom: centre - scaled(units_to_fixed(head.bbox[1]), mag),
    })
}

/// Notehead box of `Chord::upNote()`/`downNote()`: for a non-drum staff the
/// back note for up, the front one for down (`chord.cpp:107-160`), and
/// `ChordAtom::notes` is sorted by line (`atoms.rs:1981`).
fn extreme_note_box(event: &Atom, x: i32, staff_y: i32, above: bool) -> Option<InkBox> {
    let chord = event.chord.as_ref()?;
    let note = if above {
        chord.notes.first()?
    } else {
        chord.notes.last()?
    };
    head_box(note, x, staff_y, intrinsic_mag(chord))
}

/// Vertical extent of a rest glyph at `centre`, in staff-local coordinates.
/// // Port of `RestLayout::fillShape` (`restlayout.cpp:145-149`): collision
/// resolution uses the glyph's shape, not its origin.
pub(crate) fn rest_shape(
    event: &Atom,
    centre: i32,
    dot_note_distance: i32,
    dot_dot_distance: i32,
) -> Option<(i32, i32)> {
    envelope(&rest_ink(
        event,
        0,
        centre,
        dot_note_distance,
        dot_dot_distance,
    ))
}

/// Ink boxes `(left, top, right, bottom)` of a rest glyph and its dots,
/// relative to the staff top when `staff_y` is 0. Used by horizontal spacing
/// for a cue note followed by a rest (`RestLayout::fillShape`, same shape as
/// collision resolution).
pub(crate) fn shape_boxes(
    event: &Atom,
    x: i32,
    staff_y: i32,
    offset_voices: bool,
    dot_note_distance: i32,
    dot_dot_distance: i32,
) -> Vec<(i32, i32, i32, i32)> {
    let y = rest_base_y(event, staff_y, offset_voices);
    rest_ink(event, x, y, dot_note_distance, dot_dot_distance)
        .into_iter()
        .map(|b| (b.x0, b.top, b.x1, b.bottom))
        .collect()
}

/// Vertical extent of a chord's noteheads and stem, staff-local. Only the
/// tests ask for the envelope of a chord: the collision pass needs its boxes.
#[cfg(test)]
pub(crate) fn chord_shape(
    event: &Atom,
    staff_y: i32,
    stem: Option<(bool, i32)>,
    strokes: Strokes,
) -> Option<(i32, i32)> {
    envelope(&chord_ink(event, 0, staff_y, stem, strokes))
}

/// `RestVerticalClearance` (`rest.h:33-58`): how far a rest may still move up
/// (`above`) or down (`below`) before touching something, in staff-space
/// steps.
#[derive(Clone, Copy, Debug)]
struct RestClearance {
    above: i32,
    below: i32,
    locked: bool,
}

impl Default for RestClearance {
    fn default() -> Self {
        Self {
            above: 1000,
            below: 1000,
            locked: false,
        }
    }
}

impl RestClearance {
    fn set_above(&mut self, value: i32) {
        self.above = self.above.min(value).max(0);
    }

    fn set_below(&mut self, value: i32) {
        self.below = self.below.min(value).max(0);
    }
}

/// One segment of the system: measure identity, segment index and the
/// chord/rest event indices sharing it, in voice order.
struct SegmentGroup {
    measure: usize,
    segment: u16,
    events: Vec<usize>,
}

/// Groups the chord/rest events by segment. Segments are identified by
/// `(measure, segment)`: ticks are measure-relative and a measure number
/// alone would mix two measures at the same tick.
fn segment_groups(events: &[(i32, &Atom)]) -> Vec<SegmentGroup> {
    let mut groups: Vec<SegmentGroup> = Vec::new();
    for (index, (_, event)) in events.iter().enumerate() {
        if !matches!(event.kind, AtomKind::Chord | AtomKind::Rest { .. }) {
            continue;
        }
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.measure == event.measure && group.segment == event.segment)
        {
            group.events.push(index);
        } else {
            groups.push(SegmentGroup {
                measure: event.measure,
                segment: event.segment,
                events: vec![index],
            });
        }
    }
    for group in &mut groups {
        group.events.sort_by_key(|&index| events[index].1.voice);
    }
    groups.sort_by_key(|group| (group.measure, group.segment));
    groups
}

/// // Port of `collectChordsOverlappingRests` (`utils.cpp:1222-1256`): chords
/// of previous segments, in tracks that hold no rest at this segment, whose
/// real duration still overlaps the segment's tick.
fn collect_chords_overlapping_rests(
    events: &[(i32, &Atom)],
    group: &SegmentGroup,
    groups: &[SegmentGroup],
    chords: &mut Vec<usize>,
) {
    let has_rest = |voice: u32| {
        group.events.iter().any(|&index| {
            events[index].1.voice == voice && matches!(events[index].1.kind, AtomKind::Rest { .. })
        })
    };
    let tracks: Vec<u32> = (0..4).filter(|&voice| !has_rest(voice)).collect();
    let current_tick = group
        .events
        .iter()
        .map(|&index| events[index].1.tick)
        .min()
        .unwrap_or(0);
    // `segment->prev()` walks towards the measure start: nearest first.
    for previous in groups
        .iter()
        .filter(|previous| previous.measure == group.measure && previous.segment < group.segment)
        .rev()
    {
        for &voice in &tracks {
            for &index in &previous.events {
                let event = events[index].1;
                if event.voice != voice || event.chord.is_none() {
                    continue;
                }
                let (_, end) = event_span(event);
                if end > i64::from(current_tick) {
                    chords.push(index);
                }
            }
        }
    }
}

/// // Port of `RestLayout::resolveRestVSChord` (`restlayout.cpp:201-270`).
#[allow(clippy::too_many_arguments)] // port: events, rests, chords, geometry and state
fn resolve_rest_vs_chord(
    events: &[(i32, &Atom)],
    rests: &[usize],
    chords: &[usize],
    staff_y: i32,
    offset_voices: &[bool],
    stems: &[Option<(bool, i32)>],
    offsets: &mut [i32],
    clearance: &mut [RestClearance],
    dot_note_distance: i32,
    dot_dot_distance: i32,
    strokes: Strokes,
) {
    for &rest_index in rests {
        let rest = events[rest_index].1;
        let is_whole_or_half = match rest.kind {
            AtomKind::Rest {
                duration, measure, ..
            } => is_whole_rest(duration, measure, rest.ticks) || duration == 3,
            _ => false,
        };
        let mut min_clearance = if is_whole_or_half {
            55 * SP / 100
        } else {
            35 * SP / 100
        };
        for &chord_index in chords {
            let chord = events[chord_index].1;
            let rest_above = rest.voice < chord.voice;
            let rest_y =
                rest_base_y(rest, staff_y, offset_voices[rest_index]) + offsets[rest_index];
            let rest_ink = rest_ink(
                rest,
                events[rest_index].0,
                rest_y,
                dot_note_distance,
                dot_dot_distance,
            );
            let chord_ink = chord_ink(
                chord,
                events[chord_index].0,
                staff_y,
                // `resolveVerticalRestConflicts` runs while the measure is
                // laid out (`measurelayout.cpp:1071`), long before the beams
                // of the finished system fit the stems: a beamed stem has
                // the beam's direction but still its default length.
                stems
                    .get(chord_index)
                    .copied()
                    .flatten()
                    .map(|(up, _)| (up, beamed_default_stem_length(chord, up))),
                strokes,
            );
            if chord_ink.is_empty() {
                continue;
            }
            let same_segment = rest.measure == chord.measure && rest.segment == chord.segment;
            let clearance_value = if same_segment {
                if rest_above {
                    vertical_clearance(&rest_ink, &chord_ink, 0)
                } else {
                    vertical_clearance(&chord_ink, &rest_ink, 0)
                }
            } else {
                let Some(limit) =
                    extreme_note_box(chord, events[chord_index].0, staff_y, rest_above)
                else {
                    continue;
                };
                let Some((rest_top, rest_bottom)) = envelope(&rest_ink) else {
                    continue;
                };
                min_clearance = 0;
                Some(if rest_above {
                    limit.top - rest_bottom
                } else {
                    rest_top - limit.bottom
                })
            };
            let Some(clearance_value) = clearance_value else {
                continue;
            };
            let margin = clearance_value - min_clearance;
            let margin_steps = margin.div_euclid(SP);
            if rest_above {
                clearance[rest_index].set_below(margin_steps);
            } else {
                clearance[rest_index].set_above(margin_steps);
            }
            if margin > 0 {
                continue;
            }
            clearance[rest_index].locked = true;
            let Some((rest_top, rest_bottom)) =
                rest_shape(rest, rest_y, dot_note_distance, dot_dot_distance)
            else {
                continue;
            };
            let out_above_staff = rest_above && rest_bottom + margin < min_clearance;
            let out_below_staff =
                !rest_above && rest_top - margin > (STAFF_LINES - 1) * SP - min_clearance;
            // Whole and half rests only move by whole lines
            // (`restlayout.cpp:255-266`).
            let use_half_space_steps = (out_above_staff || out_below_staff) && !is_whole_or_half;
            let step = if use_half_space_steps { SP / 2 } else { SP };
            let steps = (-margin + step - 1) / step;
            let up_sign = if rest_above { -1 } else { 1 };
            offsets[rest_index] += steps * step * up_sign;
            // `updateSymbol` is implicit: the glyph is re-derived from the
            // moved y by `rest_ink`/`rest_glyph`.
        }
    }
}

/// Steps each rest takes when they move apart: `floor`/`ceil` of the needed
/// steps, capped by both clearances; a blocked rest gives its steps to the
/// other (`restlayout.cpp:327-345`).
fn split_steps(steps: i32, max_step1: i32, max_step2: i32) -> (i32, i32) {
    let mut step1 = steps / 2;
    let mut step2 = steps - step1;
    let max_step1 = max_step1.max(0);
    let max_step2 = max_step2.max(0);
    if step1 > max_step1 {
        step2 += step1 - max_step1; // First rest is locked, move the second more.
    }
    if step2 > max_step2 {
        step1 += step2 - max_step2; // Second rest is locked, move the first more.
    }
    (step1.min(max_step1), step2.min(max_step2))
}

/// // Port of `RestLayout::resolveRestVSRest` (`restlayout.cpp:278-362`),
/// without the beam part (a rest is never beamed in this model).
#[allow(clippy::too_many_arguments)] // dot distances come from the score style
fn resolve_rest_vs_rest(
    events: &[(i32, &Atom)],
    rests: &[usize],
    staff_y: i32,
    offset_voices: &[bool],
    offsets: &mut [i32],
    clearance: &mut [RestClearance],
    dot_note_distance: i32,
    dot_dot_distance: i32,
) {
    for position in 0..rests.len() - 1 {
        let first = rests[position];
        let second = rests[position + 1];
        let first_event = events[first].1;
        let second_event = events[second].1;
        let first_y = rest_base_y(first_event, staff_y, offset_voices[first]) + offsets[first];
        let second_y = rest_base_y(second_event, staff_y, offset_voices[second]) + offsets[second];
        let first_shape = rest_ink(
            first_event,
            events[first].0,
            first_y,
            dot_note_distance,
            dot_dot_distance,
        );
        let second_shape = rest_ink(
            second_event,
            events[second].0,
            second_y,
            dot_note_distance,
            dot_dot_distance,
        );
        let first_above = first_event.voice < second_event.voice;
        let Some(clearance_value) = (if first_above {
            vertical_clearance(&first_shape, &second_shape, 0)
        } else {
            vertical_clearance(&second_shape, &first_shape, 0)
        }) else {
            continue;
        };
        let margin = clearance_value - 55 * SP / 100;
        let margin_steps = margin.div_euclid(SP);
        if first_above {
            clearance[first].set_below(margin_steps);
            clearance[second].set_above(margin_steps);
        } else {
            clearance[first].set_above(margin_steps);
            clearance[second].set_below(margin_steps);
        }
        if margin > 0 {
            continue;
        }
        let steps = (-margin + SP - 1) / SP;
        let max_step1 = if first_above {
            clearance[first].above
        } else {
            clearance[first].below
        };
        let max_step2 = if first_above {
            clearance[second].below
        } else {
            clearance[second].above
        };
        let (step1, step2) = split_steps(steps, max_step1, max_step2);
        offsets[first] += step1 * SP * if first_above { -1 } else { 1 };
        offsets[second] += step2 * SP * if first_above { 1 } else { -1 };
    }
}

/// Rest offsets from `RestLayout::resolveVerticalRestConflicts`
/// (`restlayout.cpp:178-199`): a rest first moves away from the chords of the
/// other voice (`:201-270`) and then away from the other voice's rest
/// (`:278-362`). `computeVoiceOffset` has already put the two voices on
/// opposite sides of their natural line; these are the remaining collision
/// corrections, indexed like the system's event list.
pub(crate) fn plan_rest_offsets(
    events: &[(i32, &Atom)],
    offset_voices: &[bool],
    stems: &[Option<(bool, i32)>],
    skipped: &[bool],
    strokes: Strokes,
    dot_note_distance: i32,
    dot_dot_distance: i32,
) -> Vec<i32> {
    // Collisions are resolved relative to the staff top, as upstream: the
    // staff limits and the ledger-line variants depend on it.
    let staff_y = 0;
    let mut offsets = vec![0; events.len()];
    let mut clearance = vec![RestClearance::default(); events.len()];
    let groups = segment_groups(events);
    // One `resolveVerticalRestConflicts` call per segment
    // (`restlayout.cpp:178-199`).
    for group in &groups {
        // `collectChordsAndRest` (`utils.cpp:1198-1220`): full-measure rests
        // are not part of the rest list (approximated here by the measure
        // flag), and a merged duplicate is not laid out.
        let rests: Vec<usize> = group
            .events
            .iter()
            .copied()
            .filter(|&index| {
                matches!(events[index].1.kind, AtomKind::Rest { measure: false, .. })
                    && !skipped.get(index).copied().unwrap_or(false)
            })
            .collect();
        if rests.is_empty() {
            continue;
        }
        let mut chords: Vec<usize> = group
            .events
            .iter()
            .copied()
            .filter(|&index| events[index].1.chord.is_some())
            .collect();
        collect_chords_overlapping_rests(events, group, &groups, &mut chords);
        for &index in &rests {
            clearance[index] = RestClearance::default();
        }
        if !chords.is_empty() {
            resolve_rest_vs_chord(
                events,
                &rests,
                &chords,
                staff_y,
                offset_voices,
                stems,
                &mut offsets,
                &mut clearance,
                dot_note_distance,
                dot_dot_distance,
                strokes,
            );
        }
        if rests.len() >= 2 {
            resolve_rest_vs_rest(
                events,
                &rests,
                staff_y,
                offset_voices,
                &mut offsets,
                &mut clearance,
                dot_note_distance,
                dot_dot_distance,
            );
        }
    }
    align_rests(events, offset_voices, skipped, &clearance, &mut offsets);
    offsets
}

/// Brings the rests of one voice that follow each other to the outermost of
/// their positions, within the clearance left by the collision pass.
///
/// // Port of `RestLayout::alignRests`, `computeRestGroups` and
/// `computeInterruptionPoints` (`restlayout.cpp:415-575`). Invisible and gap
/// rests are not in the event list: the tick hole they leave ends the group.
fn align_rests(
    events: &[(i32, &Atom)],
    offset_voices: &[bool],
    skipped: &[bool],
    clearance: &[RestClearance],
    offsets: &mut [i32],
) {
    let drawn = |index: usize| !skipped.get(index).copied().unwrap_or(false);
    let is_rest = |index: usize| matches!(events[index].1.kind, AtomKind::Rest { .. });
    let mut order: Vec<usize> = (0..events.len())
        .filter(|&index| {
            (is_rest(index) || events[index].1.chord.is_some()) && !events[index].1.grace
        })
        .collect();
    order.sort_by_key(|&index| {
        let event = events[index].1;
        (event.measure, event.voice, event.tick)
    });
    // A merged rest interrupts every voice at its start and end.
    let mut merged_points = Vec::new();
    for &index in order.iter().filter(|&&index| !drawn(index)) {
        let (start, end) = event_span(events[index].1);
        merged_points.push((events[index].1.measure, start));
        merged_points.push((events[index].1.measure, end));
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut previous: Option<usize> = None;
    let mut group_open = false;
    for &index in &order {
        let event = events[index].1;
        let start = i64::from(event.tick);
        let prior = previous
            .map(|previous| (previous, events[previous].1))
            .filter(|(_, prior)| prior.measure == event.measure && prior.voice == event.voice);
        previous = Some(index);
        // `interruptHere`: a value longer than an eighth, or a beam start;
        // never a rest following another rest.
        let interrupts = match prior {
            None => true,
            Some((prior_index, prior)) => {
                (event_span(prior).1 < start)
                    || (!(is_rest(index) && is_rest(prior_index))
                        && (event.ticks > 240 || event.beam_mode == BeamMode::Begin))
            }
        };
        if interrupts || merged_points.contains(&(event.measure, start)) {
            group_open = false;
        }
        if !is_rest(index) || !drawn(index) {
            continue;
        }
        if !group_open {
            groups.push(Vec::new());
            group_open = true;
        }
        if let Some(group) = groups.last_mut() {
            group.push(index);
        }
    }
    let has_other_voices = |measure: usize| {
        order
            .iter()
            .any(|&index| events[index].1.measure == measure && events[index].1.voice >= 1)
    };
    for group in groups {
        if group.len() <= 1 || !has_other_voices(events[group[0]].1.measure) {
            continue;
        }
        let upwards = events[group[0]].1.voice == 0;
        let y = |index: usize, offsets: &[i32]| {
            rest_base_y(events[index].1, 0, offset_voices[index]) + offsets[index]
        };
        let positions = group.iter().map(|&index| y(index, offsets));
        let Some(outer) = (if upwards {
            positions.min()
        } else {
            positions.max()
        }) else {
            continue;
        };
        for &index in &group {
            // Measure rests are left out of the collision pass: no room.
            let room = if matches!(events[index].1.kind, AtomKind::Rest { measure: true, .. }) {
                0
            } else if upwards {
                clearance[index].above
            } else {
                clearance[index].below
            };
            let room = (room - 1).max(0) * SP;
            let required = outer - y(index, offsets);
            offsets[index] += if required.abs() <= room {
                required
            } else if upwards {
                -room
            } else {
                room
            };
        }
    }
}

/// Left edge of a full-measure rest, centred between the header and the end
/// of the measure. // Port of `measurelayout.cpp:1479-1482, 1501-1514`.
pub(crate) fn full_rest_x(header_end: i32, measure_end: i32, name: &str) -> i32 {
    // The left edge of the glyph box is centred, not its origin: the
    // ledger-line variants start left of it.
    let (left, width) = glyph(name)
        .map(|glyph| {
            let [x0, _, x1, _] = glyph.bbox;
            (units_to_fixed(x0), units_to_fixed(x1 - x0))
        })
        .unwrap_or((0, SP));
    header_end + ((measure_end - header_end - width) / 2).max(0) - left
}

/// Moves the full-measure rest of one measure, by whole lines, away from the
/// notes and rests of the other voices; `range` holds the measure's events.
///
/// // Port of `RestLayout::checkFullMeasureRestCollisions`
/// (`restlayout.cpp:582-669`). The measure shape holds the chords and the
/// other rests only: hooks, ledger lines, clefs and signatures are left out.
#[allow(clippy::too_many_arguments)] // port: events, measure bounds and state
pub(crate) fn plan_full_measure_rest(
    events: &[(i32, &Atom)],
    range: core::ops::Range<usize>,
    header_end: i32,
    measure_end: i32,
    offset_voices: &[bool],
    stems: &[Option<(bool, i32)>],
    skipped: &[bool],
    offsets: &mut [i32],
    strokes: Strokes,
    dot_note_distance: i32,
    dot_dot_distance: i32,
) {
    let is_full =
        |index: usize| matches!(events[index].1.kind, AtomKind::Rest { measure: true, .. });
    let drawn = |index: &usize| !skipped.get(*index).copied().unwrap_or(false);
    // The first chord/rest segment, searched in voice order.
    let Some(rest_index) = range
        .clone()
        .filter(|&index| is_full(index) && drawn(&index))
        .min_by_key(|&index| (events[index].1.segment, events[index].1.voice))
    else {
        return;
    };
    let rest = events[rest_index].1;
    // `Measure::hasVoices(staffIdx)`.
    if !has_voices(events, rest_index) {
        return;
    }
    let offset_voice = |index: usize| offset_voices.get(index).copied().unwrap_or(false);
    let mut measure_ink = Vec::new();
    for index in range.filter(|index| !is_full(*index) && drawn(index)) {
        let (x, event) = events[index];
        if event.chord.is_some() {
            let stem = stems.get(index).copied().flatten();
            measure_ink.extend(chord_ink(event, x, 0, stem, strokes));
        } else {
            let y = rest_base_y(event, 0, offset_voice(index)) + offsets[index];
            measure_ink.extend(rest_ink(event, x, y, dot_note_distance, dot_dot_distance));
        }
    }
    let y = rest_base_y(rest, 0, offset_voice(rest_index)) + offsets[rest_index];
    let x = full_rest_x(header_end, measure_end, rest_glyph(rest, y));
    let shape = rest_ink(rest, x, y, dot_note_distance, dot_dot_distance);
    let align_above = rest.voice == 0;
    let clearance = if align_above {
        vertical_clearance(&shape, &measure_ink, 4 * SP)
    } else {
        vertical_clearance(&measure_ink, &shape, 4 * SP)
    };
    let min_clearance = 3 * SP / 4;
    let Some(clearance) = clearance.filter(|&clearance| clearance < min_clearance) else {
        return;
    };
    let y_move = (min_clearance - clearance + SP - 1) / SP * SP;
    offsets[rest_index] += if align_above { -y_move } else { y_move };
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_blocked_rest_reports_its_move_on_the_other() {
        // `restlayout.cpp:327-345`: the steps are split floor/ceil, capped by
        // each rest's vertical clearance, and a capped rest gives its share
        // to the other one.
        assert_eq!(split_steps(2, 1000, 1000), (1, 1));
        assert_eq!(split_steps(2, 0, 1000), (0, 2), "first rest blocked");
        assert_eq!(split_steps(2, 1000, 0), (2, 0), "second rest blocked");
        assert_eq!(split_steps(3, 1000, 1), (2, 1));
    }

    use super::*;
    use crate::identity::NoteIdentity;

    fn chord(up: bool, grace: bool) -> Atom {
        let note = |line| crate::atoms::NoteAtom {
            hidden: false,
            spelling: (14, 60),
            line,
            head: "noteheadBlack",
            accidental: None,
            accidental_bracket: Default::default(),
            accidental_x: None,
            id: NoteIdentity::default(),
            parentheses: false,
            dot_offset: 0,
        };
        Atom {
            chord: Some(crate::atoms::ChordAtom {
                duration: 4,
                dots: 0,
                grace,
                slash: false,
                stem_up: up,
                stem_len: 7 * HALF_SP,
                notes: vec![note(2), note(6)],
                shared_head: false,
                note_parens: Vec::new(),
            }),
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        }
    }

    /// The stem box is where `place_chord` draws the stem: right of the head
    /// for an up stem, `stem_len` beyond the note at the other end of the
    /// chord, and present without a beam too.
    #[test]
    fn chord_ink_stem_matches_the_drawn_stem() {
        let (x, y) = (4 * SP, 5 * SP);
        let head_w = units_to_fixed(glyph("noteheadBlack").unwrap().bbox[2]);
        let strokes = Strokes::default();
        for up in [true, false] {
            for grace in [false, true] {
                let event = chord(up, grace);
                let mag = intrinsic_mag(event.chord.as_ref().unwrap());
                let (left, width) = if grace {
                    (
                        stem_left(x, head_w, up, mag, strokes),
                        scaled(strokes.stem_width, mag),
                    )
                } else if up {
                    (x + head_w - strokes.stem_width, strokes.stem_width)
                } else {
                    (x, strokes.stem_width)
                };
                for beam in [None, Some((up, 9 * HALF_SP))] {
                    let length = beam.map_or(7 * HALF_SP, |(_, length)| length);
                    let (top, bottom) = if up {
                        (y + 6 * HALF_SP - length, y + 6 * HALF_SP)
                    } else {
                        (y + 2 * HALF_SP, y + 2 * HALF_SP + length)
                    };
                    let stem = InkBox {
                        x0: left,
                        x1: left + width,
                        top,
                        bottom,
                    };
                    let ink = chord_ink(&event, x, y, beam, Strokes::default());
                    assert!(
                        ink.contains(&stem),
                        "up {up} grace {grace} beam {beam:?}: {stem:?} not in {ink:?}"
                    );
                    let head = ink[0];
                    assert_eq!(head.x1 - head.x0 < head_w, grace, "grace heads shrink");
                }
            }
        }
    }

    /// Collisions are resolved in staff coordinates, wherever the staff is on
    /// the page: a short rest leaving the staff moves by half spaces
    /// (`restlayout.cpp:250-262`).
    #[test]
    fn a_rest_leaving_the_staff_moves_by_half_spaces() {
        let rest = Atom {
            ticks: 480,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let mut high = chord(true, false);
        high.voice = 1;
        high.x = 4 * SP;
        high.ticks = 480;
        if let Some(chord) = high.chord.as_mut() {
            chord.notes.truncate(1);
            chord.notes[0].line = -2;
        }
        let events = [(4 * SP, &rest), (4 * SP, &high)];
        let offsets = plan_rest_offsets(
            &events,
            &[true, false],
            &[None, None],
            &[],
            Strokes::default(),
            512,
            665,
        );
        assert_eq!(offsets[0], -9 * HALF_SP);
    }

    /// Rests are cleared before the beams of the finished system fit the
    /// stems (`measurelayout.cpp:1071`): the fitted length does not count.
    #[test]
    fn a_rest_ignores_the_fitted_length_of_a_beamed_stem() {
        let rest = Atom {
            ticks: 480,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration: 4,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let mut low = chord(true, false);
        low.voice = 1;
        low.x = 4 * SP;
        low.ticks = 480;
        let events = [(4 * SP, &rest), (4 * SP, &low)];
        let offset = |length| {
            plan_rest_offsets(
                &events,
                &[true, false],
                &[None, Some((true, length))],
                &[],
                Strokes::default(),
                512,
                665,
            )[0]
        };
        assert_ne!(offset(3 * SP), 0);
        assert_eq!(offset(3 * SP), offset(12 * SP));
    }

    /// Rests following each other in a voice share the outermost position
    /// (`RestLayout::alignRests`, `restlayout.cpp:415-447`).
    #[test]
    fn consecutive_rests_of_a_voice_are_aligned() {
        let rest = |duration, tick, ticks| Atom {
            tick,
            ticks,
            voice: 1,
            ..Atom::at_segment(
                4 * SP,
                AtomKind::Rest {
                    duration,
                    dots: 0,
                    measure: false,
                },
                0,
            )
        };
        let (quarter, half) = (rest(4, 0, 480), rest(3, 480, 960));
        let mut low = chord(false, false);
        low.ticks = 480;
        if let Some(chord) = low.chord.as_mut() {
            chord.notes.truncate(1);
            chord.notes[0].line = 10;
        }
        let events = [(4 * SP, &quarter), (8 * SP, &half), (4 * SP, &low)];
        let offsets = plan_rest_offsets(
            &events,
            &[true, true, false],
            &[None; 3],
            &[],
            Strokes::default(),
            512,
            665,
        );
        let y = |index: usize| rest_base_y(events[index].1, 0, true) + offsets[index];
        assert!(offsets[0] > 0, "the chord pushes the first rest down");
        assert_eq!(y(1), y(0));
    }
}
