// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp` and
// `rendering/paddingtable.cpp` of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust)
// in 2026.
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

//! The left side of a segment, height by height: its accidentals against the
//! right side of what precedes on the staff
//! (`HorizontalSpacing::minHorizontalDistance`,
//! `horizontalspacing.cpp:1216-1283`).
//!
//! Lengths are fixed-point staff spaces, y grows downward from the top staff
//! line, x is relative to the segment.

use alloc::vec::Vec;

use scoretk_core::model::StyleSettings;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::accidentals::{glyph_box, head_offsets, Rect};
use crate::atoms::{flag_name, has_stem, rest_name, Atom, AtomKind};
use crate::grace::ledger_lines;
use crate::style::{HALF_SP, LEDGER_EXTENSION, LEDGER_WIDTH, SP, STEM_WIDTH};

/// `computeVerticalClearance` when the right item is an accidental
/// (`horizontalspacing.cpp:1636-1646`).
const CLEARANCE: i32 = SP / 10;
/// STEM, HOOK and NOTEDOT to ACCIDENTAL (`paddingtable.cpp:86, 98, 246`), and
/// the floor of NOTE to ACCIDENTAL (`:57`).
const NOTE_PADDING: i32 = SP * 35 / 100;
/// REST to ACCIDENTAL (`paddingtable.cpp:109`).
const REST_PADDING: i32 = SP * 45 / 100;
/// Unbeamed stem length (`styledef.cpp`, 3.5 sp).
const STEM_LENGTH: i32 = SP * 7 / 2;

/// The element a [`Part`] belongs to: `minHorizontalDistance` picks the
/// padding and kerning rule from the pair of element types
/// (`horizontalspacing.cpp:1670-1732`, `paddingtable.cpp:60-125, 235-246`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartKind {
    /// A note head (`NOTE`).
    Head,
    /// A stem (`STEM`).
    Stem,
    /// A flag (`HOOK`).
    Hook,
    /// An augmentation dot (`NOTEDOT`).
    Dot,
    /// A ledger line (`LEDGER_LINE`).
    LedgerLine,
    /// A rest (`REST`).
    Rest,
    /// An accidental (`ACCIDENTAL`), on the left side of a following chord.
    Accidental,
    /// A right-facing chord line (`CHORDLINE`).
    ChordLine,
}

/// One box of the right side of a shape and its padding before an accidental.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    pub(crate) kind: PartKind,
    pub(crate) top: i32,
    pub(crate) bottom: i32,
    pub(crate) right: i32,
    pub(crate) padding: i32,
    /// True for the right side of a chord line: its padding is the
    /// `CHORDLINE` row of the padding table (`paddingtable.cpp:190-195`),
    /// 0.35 sp against any item, and it only kerns (`KERNING`) against the
    /// next segment's shape.
    pub(crate) chordline: bool,
}

fn width_of(name: &str) -> i32 {
    glyph(name).map_or(SP, |g| units_to_fixed(g.bbox[2] - g.bbox[0]))
}

/// The right side of a chord or rest drawn at `offset` from its segment.
pub(crate) fn right_parts(
    event: &Atom,
    offset: i32,
    flagged: bool,
    style: &StyleSettings,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let accidental_note = (style.accidental_note_distance_sp * SP as f64) as i32;
    if let AtomKind::Rest { duration, .. } = event.kind {
        let line = if duration == 0 { SP } else { 2 * SP };
        let shape = glyph_box(rest_name(duration)).moved(offset, line);
        parts.push(Part {
            kind: PartKind::Rest,
            top: shape.top,
            bottom: shape.bottom,
            right: shape.right,
            padding: REST_PADDING,
            chordline: false,
        });
        return parts;
    }
    let Some(chord) = &event.chord else {
        return parts;
    };
    let dots = i32::from(chord.dots)
        * (width_of("augmentationDot") + (style.dot_note_distance_sp * SP as f64) as i32);
    let head_offsets = head_offsets(chord);
    let mut push = |kind: PartKind, top: i32, bottom: i32, right: i32, padding: i32| {
        parts.push(Part {
            kind,
            top,
            bottom,
            right,
            padding,
            chordline: false,
        });
    };
    // The stem stays beside the unmirrored heads; the dots of every note
    // start after the rightmost head (`chordlayout.cpp:2754-2759`).
    let mut right = offset;
    let dot_origin = chord
        .notes
        .iter()
        .zip(&head_offsets)
        .map(|(note, &head_x)| offset + head_x + width_of(note.head))
        .max()
        .unwrap_or(offset);
    for (note, &head_x) in chord.notes.iter().zip(&head_offsets) {
        let y = note.line * HALF_SP;
        let edge = offset + head_x + width_of(note.head);
        right = right.max(offset + width_of(note.head));
        push(
            PartKind::Head,
            y - HALF_SP,
            y + HALF_SP,
            edge,
            accidental_note.max(NOTE_PADDING),
        );
        if dots > 0 {
            push(
                PartKind::Dot,
                y - HALF_SP,
                y + HALF_SP,
                dot_origin + dots,
                NOTE_PADDING,
            );
        }
        // LEDGER_LINE to ACCIDENTAL (`paddingtable.cpp:68-71`): the ledger
        // length is twice its extension past the head.
        let padding = accidental_note.max(accidental_note.max(NOTE_PADDING) - LEDGER_EXTENSION);
        for ledger in ledger_lines(note.line) {
            let y = ledger * HALF_SP;
            push(
                PartKind::LedgerLine,
                y - LEDGER_WIDTH / 2,
                y + LEDGER_WIDTH / 2,
                edge + LEDGER_EXTENSION,
                padding,
            );
        }
    }
    let lines = chord.notes.iter().map(|note| note.line);
    let (Some(high), Some(low)) = (lines.clone().min(), lines.max()) else {
        return parts;
    };
    if !has_stem(chord.duration) {
        return parts;
    }
    let (top, bottom, stem_right) = if chord.stem_up {
        (high * HALF_SP - STEM_LENGTH, low * HALF_SP, right)
    } else {
        (
            high * HALF_SP,
            low * HALF_SP + STEM_LENGTH,
            offset + STEM_WIDTH,
        )
    };
    push(PartKind::Stem, top, bottom, stem_right, NOTE_PADDING);
    if flagged {
        if let Some(flag) = flag_name(chord.duration, chord.stem_up) {
            let flag = glyph_box(flag);
            let origin = stem_right - STEM_WIDTH;
            let tip = if chord.stem_up { top } else { bottom };
            push(
                PartKind::Hook,
                tip + flag.top,
                tip + flag.bottom,
                origin + flag.right,
                NOTE_PADDING,
            );
        }
    }
    parts
}

/// The accidentals of a chord drawn at `offset` from its segment, including
/// their parentheses or brackets (`TLayout::layoutAccidental`,
/// `tlayout.cpp:521-618`).
pub(crate) fn accidental_rects(event: &Atom, offset: i32, bracket_padding: i32) -> Vec<Rect> {
    let Some(chord) = &event.chord else {
        return Vec::new();
    };
    chord
        .notes
        .iter()
        .filter_map(|note| {
            Some((
                note,
                note.accidental?,
                note.accidental_bracket,
                note.accidental_x?,
            ))
        })
        .flat_map(|(note, name, bracket, x)| {
            crate::accidental_glyph::layout(name, bracket, bracket_padding)
                .shape
                .into_iter()
                .map(move |rect| rect.moved(offset + x, note.line * HALF_SP))
        })
        .collect()
}

/// A chord line's right side as a shape part: padding 0.35 sp against every
/// item (`paddingtable.cpp:190-193`).
pub(crate) fn chordline_part(top: i32, bottom: i32, right: i32) -> Part {
    Part {
        kind: PartKind::ChordLine,
        top,
        bottom,
        right,
        padding: SP * 35 / 100,
        chordline: true,
    }
}

/// The least distance from the segment of `previous` to the one of `current`,
/// if any two of their boxes are level. Accidentals kern: boxes at different
/// heights ignore each other (`computeKerning`,
/// `horizontalspacing.cpp:1614-1634`).
pub(crate) fn distance(previous: &[Part], current: &[Rect]) -> Option<i32> {
    current
        .iter()
        .flat_map(|rect| {
            previous
                .iter()
                .filter(move |part| {
                    part.bottom + CLEARANCE > rect.top && part.top < rect.bottom + CLEARANCE
                })
                .map(move |part| part.right - rect.left + part.padding)
        })
        .max()
}

/// `minHorizontalDistance` where one of the two items is a chord line:
/// `paddingtable.cpp:190-195` fills both its row and its column with 0.35 sp,
/// and `computeVerticalClearance` (`horizontalspacing.cpp:1636-1646`) adds
/// 0.2 sp unless the other item is an accidental. A same-voice pair of
/// note-level items is `NON_KERNING` (`horizontalspacing.cpp:1614-1631`):
/// every pair of boxes counts regardless of vertical overlap.
pub(crate) fn distance_chordline(
    previous: &[Part],
    current: &[Rect],
    same_voice: bool,
) -> Option<i32> {
    let padding = SP * 35 / 100;
    current
        .iter()
        .flat_map(|rect| {
            previous
                .iter()
                .filter(move |part| {
                    same_voice
                        || (part.bottom + SP / 5 > rect.top && part.top < rect.bottom + SP / 5)
                })
                .map(move |part| part.right - rect.left + padding)
        })
        .max()
}
