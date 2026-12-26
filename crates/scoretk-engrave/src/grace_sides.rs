// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of the grace-note contribution to the segment shape in
// `ChordLayout::appendGraceNotes` (`chordlayout.cpp:2900-2927`),
// `Segment::createShape` (`segment.cpp:2701-2713`),
// `GraceNotesGroup::addToShape` (`chord.cpp:2801-2816`) and
// `ChordLayout::fillShape` (`chordlayout.cpp:3352-3444`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! Left side of a segment contributed by the grace notes written before its
//! main chord.
//!
//! `ChordLayout::appendGraceNotes` attaches `Chord::graceNotesBefore()` to its
//! own chord/rest segment as the segment's `preAppendedItem`
//! (`chordlayout.cpp:2902-2917`), and `Segment::createShape` adds the whole
//! `GraceNotesGroup` to that segment's staff shape (`segment.cpp:2701-2713`)
//! through `GraceNotesGroup::addToShape` (`chord.cpp:2801-2816`, each grace
//! chord's shape translated by its position). The elements are those of
//! `ChordLayout::fillShape` (`chordlayout.cpp:3352-3444`): note heads,
//! accidentals, ledger lines and stems. A grace chord has magnitude
//! `graceNoteMag` (`chord.cpp:2053-2077`, `segmentlayout.cpp:100-112`), which
//! enters the padding average of `computePadding`
//! (`horizontalspacing.cpp:1447-1449`). Grace-note hooks are not included,
//! like the hooks of an ordinary following chord in `following_left_parts`;
//! neither is the stem slash (`chordlayout.cpp:3389-3391`), which starts
//! inside the width of the head and never bounds the left side.

use alloc::vec::Vec;

use crate::atoms::Atom;
use crate::clef_spacing::LeftPart;
use crate::grace::{chord_shapes, Kind, GRACE_MAG};
use crate::parenthesis::ShapeKind;
use crate::strokes::Strokes;

/// Appends the left-side boxes of every before-grace chord of `events`,
/// relative to the segment cursor `x`.
pub(crate) fn extend_left_parts(
    events: &[Atom],
    x: i32,
    bracket_padding: i32,
    strokes: Strokes,
    out: &mut Vec<LeftPart>,
) {
    for event in events {
        if !event.grace
            || event.staff_move != 0
            || !event.id.grace.is_some_and(|grace| grace.before)
        {
            continue;
        }
        let Some(chord) = &event.chord else {
            continue;
        };
        let mut shapes = Vec::new();
        chord_shapes(
            chord,
            event.voice,
            event.x - x,
            GRACE_MAG,
            false,
            bracket_padding,
            None,
            None,
            strokes,
            &mut shapes,
        );
        for shape in shapes {
            let kind = match shape.kind {
                Kind::Head => ShapeKind::Note,
                Kind::Accidental => ShapeKind::Accidental,
                Kind::Ledger => ShapeKind::Ledger,
                Kind::Stem => ShapeKind::Stem,
                Kind::Hook | Kind::Rest | Kind::StemSlash => continue,
            };
            out.push(LeftPart {
                kind,
                left: shape.left,
                right: shape.right,
                top: shape.top,
                bottom: shape.bottom,
                mag: shape.mag(),
                voice: event.voice as u8,
            });
        }
    }
}
