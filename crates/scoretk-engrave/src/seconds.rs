// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `ChordLayout::layoutChords2` and of the head x of
// `ChordLayout::layoutChords3` (`src/engraving/rendering/score/chordlayout.cpp`)
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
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

//! Seconds: which heads of a chord go to the other side of the stem, and
//! where. Lengths are fixed-point staff spaces.

use alloc::vec::Vec;

use scoretk_smufl::{anchor, glyph, units_to_fixed};

use crate::atoms::NoteAtom;
use crate::strokes::Strokes;
use crate::style::SP;

/// Which heads are mirrored for a chord whose stem points `up`, one flag per
/// note of the chord, `notes` being sorted from the top one.
///
/// `chordlayout.cpp:2321-2333`: the notes are walked bottom-up for an up stem
/// and top-down otherwise, so that the first one wins a conflict.
/// `:2367-2381`: same or adjacent lines of two visible notes conflict; the
/// side changes on a conflict, and changes back on the first note after it.
pub(crate) fn mirrored_heads(notes: &[NoteAtom], up: bool) -> Vec<bool> {
    let count = notes.len();
    let mut mirrored = alloc::vec![false; count];
    let mut previous: Option<(i32, bool)> = None;
    let mut is_left = up;
    for step in 0..count {
        let index = if up { count - 1 - step } else { step };
        let note = &notes[index];
        let conflict = previous
            .is_some_and(|(line, visible)| (note.line - line).abs() < 2 && !note.hidden && visible);
        if conflict || up != is_left {
            is_left = !is_left;
        }
        mirrored[index] = up != is_left;
        previous = Some((note.line, !note.hidden));
    }
    mirrored
}

/// The signed x of every head relative to its chord, scaled by `mag`
/// (1024 = full size). A mirrored head goes to the right of an up stem and to
/// the left of a down one, over the stem's own width.
///
/// `chordlayout.cpp:2710-2741`: the overlap is the stem width, also for a
/// whole note, and nothing for longer stemless heads; a mirrored head is at
/// `stemPosX - overlap` (up) or `-headBodyWidth + overlap` (down).
/// `StemLayout::stemPosX` (`stemlayout.cpp:187-198`) is the `stemUpSE` anchor
/// of the up note, and `Note::headBodyWidth` (`dom/note.cpp:992-999`) the
/// glyph width plus twice its left bearing.
pub(crate) fn head_shifts(notes: &[NoteAtom], up: bool, mag: i32, strokes: Strokes) -> Vec<i32> {
    let Some(top) = notes.first() else {
        return Vec::new();
    };
    let overlap = if top.head.starts_with("noteheadDoubleWhole") {
        0
    } else {
        strokes.stem_width
    };
    let stem_x = glyph(top.head).map_or(SP, |g| {
        units_to_fixed(anchor(g, "stemUpSE").map_or(g.bbox[2] - g.bbox[0], |a| a.0))
    });
    notes
        .iter()
        .zip(mirrored_heads(notes, up))
        .map(|(note, mirrored)| {
            let shift = if !mirrored {
                0
            } else if up {
                stem_x - overlap
            } else {
                let body = glyph(note.head).map_or(SP, |g| {
                    units_to_fixed(g.bbox[2] - g.bbox[0]) + 2 * units_to_fixed(g.bbox[0])
                });
                overlap - body
            };
            (i64::from(shift) * i64::from(mag) / 1024) as i32
        })
        .collect()
}

/// How far the mirrored heads reach left and right of the unmirrored ones:
/// they belong to the chord's shape (`ChordLayout::fillShape`,
/// `chordlayout.cpp:3352-3469`).
pub(crate) fn extents(notes: &[NoteAtom], up: bool, mag: i32, strokes: Strokes) -> (i32, i32) {
    head_shifts(notes, up, mag, strokes)
        .into_iter()
        .fold((0, 0), |(left, right), x| (left.max(-x), right.max(x)))
}
