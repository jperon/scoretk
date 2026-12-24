// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`TLayout::layoutFingering`),
// `src/engraving/rendering/score/chordlayout.cpp`
// (`ChordLayout::layoutChordBaseFingering`) and
// `src/engraving/dom/fingering.cpp` (`Fingering::calculatePlacement`) of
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

//! Fingerings of the notes of a chord.
//!
//! The pivot model has no text style, so every fingering is laid out as
//! MuseScore's `FINGERING` style: relative to the chord, not to the notehead
//! (`Fingering::layoutType`). Coordinates are those of
//! [`crate::articulations`]: unscaled y, 0 on the top line.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Chord, Fingering, Placement, Score};
use scoretk_smufl::{text_advance, text_glyph, units_to_fixed};

use crate::articulations::{geometry, item_boxes, StaffContext};
use crate::atoms::NoteAtom;
use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::grace::{intrinsic_mag, scaled};
use crate::layout::{display_text, notation_text_em, text_em, PageSpec};
use crate::style::{HALF_SP, SP, STAFF_HEIGHT};

/// `fingeringFontSize` (`styledef.cpp:894-990`).
const FONT_SIZE: f64 = 8.0;
/// `fingeringMinDistance` 0.5 sp (`styledef.cpp:1961`).
const MIN_DISTANCE: i32 = SP / 2;
/// Offsets of the `tight` position (`layoutFingering`).
const TIGHT_X: i32 = SP * 8 / 10;
const TIGHT_Y: i32 = SP * 3 / 2;

/// The characters of a fingering, or `None` when it cannot be drawn: an
/// empty text, markup (`<sym>`, `<font>`…) or a character Edwin lacks here.
fn characters(fingering: &Fingering) -> Option<String> {
    if fingering.text.contains('<') {
        return None;
    }
    let text = display_text(&fingering.text);
    let drawable = !text.is_empty()
        && text.chars().all(|c| {
            u16::try_from(c)
                .ok()
                .and_then(|codepoint| text_glyph(codepoint, false, false))
                .is_some()
        });
    drawable.then_some(text)
}

/// Whether the engraving draws this fingering (`omitted.rs`).
pub(crate) fn draws(fingering: &Fingering) -> bool {
    characters(fingering).is_some()
}

/// The drawn fingerings of a chord, with the rank of their note in `notes`.
pub(crate) fn of_notes(
    chord: &Chord,
    notes: &[NoteAtom],
    score: &Score,
) -> Vec<(usize, Fingering)> {
    let mut list = Vec::new();
    for (rank, atom) in notes.iter().enumerate() {
        let Some(note) = chord
            .notes
            .get(atom.id.note as usize)
            .and_then(|id| score.notes.get(id.index()))
        else {
            continue;
        };
        list.extend(
            note.fingerings
                .iter()
                .filter(|f| f.visible && draws(f))
                .map(|f| (rank, f.clone())),
        );
    }
    list
}

/// One fingering waiting for its position.
struct Pending<'a> {
    event: usize,
    note: usize,
    fingering: &'a Fingering,
    above: bool,
}

/// The ink of a text around its origin: `(left, right, height, shift)`,
/// `shift` going from the centre of the ink down to the baseline.
fn ink(text: &str, em_x: i32, em: i32) -> (i32, i32, i32, i32) {
    let (left, right) = crate::layout::text_ink_bounds(text, em_x, false, false);
    let glyphs = text
        .chars()
        .filter_map(|c| u16::try_from(c).ok())
        .filter_map(|c| text_glyph(c, false, false));
    let (mut top, mut bottom) = (i32::MIN, i32::MAX);
    for glyph in glyphs {
        top = top.max(units_to_fixed(glyph.bbox[3]) * em / (4 * SP));
        bottom = bottom.min(units_to_fixed(glyph.bbox[1]) * em / (4 * SP));
    }
    (left, right, top - bottom, (top + bottom) / 2)
}

/// Places the fingerings of one staff on one system, after the articulations
/// and before the tuplets and slurs (`systemlayout.cpp:1225-1250`). Each one
/// is avoided by the next. `last_of_part` is true on the last staff of a part
/// with several staves.
pub(crate) fn place_system(
    out: &mut DisplayList,
    context: &StaffContext,
    spec: &PageSpec,
    last_of_part: bool,
) {
    let em = notation_text_em(
        spec,
        text_em(FONT_SIZE, spec.spatium_mm, true, spec.user_text_scale),
    );
    for (host, &(_, event)) in context.events.iter().enumerate() {
        if event.grace {
            continue;
        }
        // The grace chords' notes come first, then the chord's.
        let mut chords: Vec<usize> = (0..context.events.len())
            .filter(|&index| {
                let other = context.events[index].1;
                other.grace
                    && other.measure == event.measure
                    && other.segment == event.segment
                    && other.voice == event.voice
            })
            .collect();
        chords.push(host);
        // `layoutChordBaseFingering` (`chordlayout.cpp:3028-3056`): notes
        // from the bottom one; those below the staff are taken backwards.
        let mut pending: Vec<Pending> = Vec::new();
        for index in chords {
            let other = context.events[index].1;
            if other.fingerings.is_empty() {
                continue;
            }
            let Some(chord) = geometry(context, index) else {
                continue;
            };
            for (note, fingering) in other.fingerings.iter().rev() {
                // `Fingering::calculatePlacement` (`fingering.cpp`).
                let above = match fingering.placement {
                    Some(placement) => placement == Placement::Above,
                    None if chord.has_voices => chord.up,
                    None => !last_of_part,
                };
                let item = Pending {
                    event: index,
                    note: *note,
                    fingering,
                    above,
                };
                if above {
                    pending.push(item);
                } else {
                    pending.insert(0, item);
                }
            }
        }
        for item in pending {
            place(out, context, &item, em);
        }
    }
}

/// // Port of `TLayout::layoutFingering` (`tlayout.cpp:2239-2393`), the
/// // `FINGERING` style with `autoplace`.
fn place(out: &mut DisplayList, context: &StaffContext, item: &Pending, em: i32) {
    let (x, event) = context.events[item.event];
    let (Some(atom), Some(chord)) = (event.chord.as_ref(), geometry(context, item.event)) else {
        return;
    };
    let (Some(note), Some(head), Some(text)) = (
        atom.notes.get(item.note),
        chord.heads.get(item.note),
        characters(item.fingering),
    ) else {
        return;
    };
    let em_x = scaled(em, context.mag);
    let (left, right, height, shift) = ink(&text, em_x, em);
    // `headWidth` is `Note::bboxRightPos()`; a mirrored head does not move
    // the fingering.
    let head_width =
        scoretk_smufl::glyph(note.head).map_or(0, |g| units_to_fixed(g.bbox[2] - g.bbox[0]));
    let size = scaled(intrinsic_mag(atom), context.mag);
    let mut center = x + scaled(head_width, size) / 2;
    let note_y = head.line * HALF_SP;
    // `tight`: one note in a voice that is not alone and has no beam.
    let tight = chord.has_voices && atom.notes.len() == 1 && !chord.beamed;
    let staff_y = context.y + event.dy;
    let cy = if tight {
        if chord.stem.is_some() {
            let dx = scaled(TIGHT_X, context.mag);
            center += if item.above { -dx } else { dx };
        }
        note_y + if item.above { -TIGHT_Y } else { TIGHT_Y }
    } else {
        let span = (center - (right - left) / 2, center + (right - left) / 2);
        let mut boxes = Vec::new();
        for drawn in &out.items[context.staff_start..] {
            // A bar line through several staves is not in the skyline.
            if drawn.kind == ItemKind::BarLine
                && matches!(drawn.geometry, Geometry::Rect { h, .. } if h > STAFF_HEIGHT + SP)
            {
                continue;
            }
            item_boxes(drawn, out, staff_y, span, &mut boxes);
        }
        if item.above {
            let mut bottom = note_y + height / 2;
            // `sk.minDistance(staff->skyline().north())`.
            if let Some(skyline) = boxes.iter().map(|b| b.1).min() {
                if bottom > skyline {
                    bottom = skyline - height / 4;
                }
            }
            let stem = chord.stem.filter(|_| chord.up && chord.beamed);
            let top = stem.map_or_else(
                || {
                    let up_head = chord.up_head();
                    (up_head.line * HALF_SP - up_head.height / 2).min(0)
                },
                |stem| stem.tip,
            );
            bottom.min(top - MIN_DISTANCE) - height / 2
        } else {
            let mut top = note_y - height / 2;
            if let Some(skyline) = boxes.iter().map(|b| b.3).max() {
                if skyline > top {
                    top = skyline + height / 4;
                }
            }
            let stem = chord.stem.filter(|_| !chord.up && chord.beamed);
            let bottom = stem.map_or_else(
                || {
                    let down_head = chord.down_head();
                    (down_head.line * HALF_SP + down_head.height / 2).max((chord.lines - 1) * SP)
                },
                |stem| stem.tip,
            );
            top.max(bottom + MIN_DISTANCE) + height / 2
        }
    };
    let baseline = staff_y + cy + shift;
    let mut pen = center - (left + right) / 2;
    out.set_measure(event.measure, context.part);
    out.set_note(Some(note.id));
    for codepoint in text.chars().filter_map(|c| u16::try_from(c).ok()) {
        out.push(DisplayItem::text_styled(
            ItemKind::Fingering,
            codepoint,
            pen,
            baseline,
            em,
            false,
            false,
        ));
        pen += text_advance(codepoint, em_x, false, false);
    }
    out.set_note(None);
}
