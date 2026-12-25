// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `HorizontalSpacing::minHorizontalDistance`, `computeKerning`,
// `isNeverKernable`, `computeNoteKerningType`, `doComputeKerningType`,
// `computePadding`, `computeVerticalClearance`, `spaceAgainstPreviousSegments`
// and `moveRightAlignedSegments`
// (`src/engraving/rendering/score/horizontalspacing.cpp:327-410, 634-678,
// 1216-1283, 1438-1460, 1614-1646, 1670-1732`) and of the padding table
// (`src/engraving/rendering/paddingtable.cpp:48-246`) of MuseScore Studio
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

//! Room taken by a clef in the middle of a measure.
//!
//! MuseScore spaces a mid-measure clef by element height
//! (`minHorizontalDistance`), then right-aligns the right-aligned clef
//! segment against the following segment (`moveRightAlignedSegments`). The
//! clef glyph itself is drawn `-shape.right()` from its segment x
//! (`tlayout.cpp:1727-1732`), so its right edge is the segment x.

use alloc::{vec, vec::Vec};

use scoretk_core::model::{ClefType, StyleSettings};

use crate::accidentals::{glyph_box, glyph_shape, head_offsets, Rect};
use crate::atoms::{rest_name, Atom, AtomKind};
use crate::grace::ledger_lines;
use crate::parenthesis::{external_paren_padding, ShapeKind};
use crate::side_shapes::Part;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP, STEM_LENGTH};

/// `computeVerticalClearance` (`horizontalspacing.cpp:1636-1646`): 0,1 sp
/// when the second item is an accidental or a parenthesis, 0,2 sp otherwise.
const CLEARANCE: i32 = SP / 5;
const ACCIDENTAL_CLEARANCE: i32 = SP / 10;
/// `absoluteMinPadding` in `minHorizontalDistance` (`:1218`).
const ABSOLUTE_MIN_PADDING: i32 = SP / 10;

/// The spacing shape of a clef glyph, relative to its segment x (its right
/// edge is 0), at its staff height. A Leland glyph uses the cut-out rectangles
/// of `EngravingFont::shapeWithCutouts` (`engravingfont.cpp:973-1045`); a
/// legacy Emmentaler score has no SMuFL anchors and uses the plain bounding
/// box (`:993-995`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClefBox {
    /// Shape elements in segment coordinates; the right edge of the glyph is
    /// 0 and the glyph hangs to its left (`tlayout.cpp:1727-1732`).
    pub rects: Vec<Rect>,
    /// X of the glyph's right edge relative to its origin, for placing the
    /// event at `segment_x - right`.
    pub right: i32,
}

impl ClefBox {
    pub(crate) fn new(name: &str, clef: ClefType, small: bool, leland: bool) -> Self {
        let mag = crate::courtesy::clef_mag(small);
        let local = if leland {
            glyph_shape(name)
        } else {
            vec![glyph_box(name)]
        };
        let mut scaled: Vec<Rect> = local.into_iter().map(|rect| rect.scaled(mag)).collect();
        let right = scaled.iter().map(|rect| rect.right).max().unwrap_or(0);
        let origin_y = crate::clef::origin_offset(clef, SP);
        for rect in &mut scaled {
            rect.left -= right;
            rect.right -= right;
            rect.top += origin_y;
            rect.bottom += origin_y;
        }
        Self {
            rects: scaled,
            right,
        }
    }
}

/// The lower bound of a right-aligned clef segment's x (its right edge), from
/// the shapes that precede it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FromPrevious {
    /// Least x of the clef segment (right edge of the glyph), in the atoms'
    /// absolute fixed staff spaces.
    pub right: i32,
    /// The previous source segment that imposes it.
    pub segment: u16,
    /// The x of that previous chord/rest event (the unit of `Part::right`).
    pub x: i32,
}

/// `computePadding` (`horizontalspacing.cpp:1438-1460`): table value scaled
/// by the average magnitude of the two items, floored at `absoluteMinPadding`
/// (`:1240`).
fn padded(base: i32, from_mag: i32, to_mag: i32) -> i32 {
    let scaled = base * (from_mag + to_mag) / (2 * 1024);
    scaled.max(ABSOLUTE_MIN_PADDING)
}

fn clef_mag(small: bool) -> i32 {
    crate::courtesy::clef_mag(small)
}

/// Least clef segment x (right edge) clearing `parts`, mirroring
/// `minHorizontalDistance(prevShape, clefShape)`
/// (`horizontalspacing.cpp:1216-1283`) through `spaceAgainstPreviousSegments`
/// (`:327-412`).
pub(crate) fn from_previous<'a>(
    previous: impl Iterator<Item = (u16, i32, &'a [Part])>,
    clef: &ClefBox,
    small: bool,
    style: &StyleSettings,
) -> Option<FromPrevious> {
    let ledger = Strokes::from_style(style).ledger_extension;
    let mag = clef_mag(small);
    let mut best: Option<FromPrevious> = None;
    for (segment, x, parts) in previous {
        // `minHorizontalDistance(segment, segment)` returns max(d, 0)
        // (`horizontalspacing.cpp:1294-1360`).
        let mut need = 0;
        for part in parts {
            let base_padding = match part.kind {
                // NOTE/REST/STEM -> CLEF (`paddingtable.cpp:60, 111, 236-246`);
                // the STEM and REST rows inherit NOTE.
                ShapeKind::Note | ShapeKind::Rest | ShapeKind::Stem => SP * 4 / 5,
                ShapeKind::Hook => SP / 2,
                ShapeKind::NoteDot => SP,
                ShapeKind::Ledger => (SP * 4 / 5 - ledger / 2).max(SP / 4),
                ShapeKind::ChordLine => SP * 35 / 100,
                // `paddingtable.cpp:116-118` leaves ACCIDENTAL→CLEF at the
                // initial `minPadUnit` 0.1 sp (`:44, 45`).
                ShapeKind::Accidental => ABSOLUTE_MIN_PADDING,
                ShapeKind::Parenthesis => {
                    external_paren_padding(ShapeKind::Parenthesis, ShapeKind::Clef, style)
                }
                // Signs never end a chord or rest segment.
                ShapeKind::BarLine | ShapeKind::Clef | ShapeKind::KeySig | ShapeKind::TimeSig => {
                    ABSOLUTE_MIN_PADDING
                }
            };
            let padding = padded(base_padding, 1024, mag);
            let clearance = if part.kind == ShapeKind::Parenthesis {
                ACCIDENTAL_CLEARANCE
            } else {
                CLEARANCE
            };
            for rect in &clef.rects {
                let intersection =
                    part.bottom + clearance > rect.top && part.top < rect.bottom + clearance;
                let zero_width = rect.left == rect.right;
                let needed = if part.kind == ShapeKind::Note {
                    // `computeNoteKerningType(note, clef)` ->
                    // KERN_UNTIL_RIGHT_EDGE (`:1728-1731`): the padding only
                    // applies when the shapes intersect; otherwise the right
                    // edge of the head alone bounds the clef (`:1272-1274`).
                    if intersection || zero_width {
                        Some(part.right - rect.left + padding)
                    } else {
                        Some(part.right - rect.left)
                    }
                } else if intersection || zero_width {
                    // Every other pair is KERNING (`:1694-1724`): no distance
                    // outside a vertical intersection.
                    Some(part.right - rect.left + padding)
                } else {
                    None
                };
                if let Some(needed) = needed {
                    need = need.max(needed);
                }
            }
        }
        let right = x + need;
        if best.is_none_or(|b| right > b.right) {
            best = Some(FromPrevious { right, segment, x });
        }
    }
    best
}

/// One element of the left side of a following segment relative to its own x.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LeftPart {
    pub kind: ShapeKind,
    pub left: i32,
    /// Right edge; only used for the zero-width collision rule (`:1254`).
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    /// Item magnitude (`EngravingItem::mag`), averaged with the clef's in
    /// `computePadding` (`horizontalspacing.cpp:1447-1449`).
    pub mag: i32,
}

fn width_of(name: &str) -> i32 {
    let b = glyph_box(name);
    b.right - b.left
}

/// The left-side boxes of the chord/rest events of one segment, relative to
/// the segment cursor `x` (as `right_parts` does for the right side).
pub(crate) fn following_left_parts(
    events: &[Atom],
    x: i32,
    bracket_padding: i32,
    strokes: Strokes,
) -> Vec<LeftPart> {
    let mut out = Vec::new();
    for event in events {
        if event.grace || event.staff_move != 0 {
            continue;
        }
        let offset = event.x - x;
        if let AtomKind::Rest { duration, .. } = event.kind {
            let line = if duration == 0 { SP } else { 2 * SP };
            let shape = glyph_box(rest_name(duration)).moved(offset, line);
            out.push(LeftPart {
                kind: ShapeKind::Rest,
                left: shape.left,
                right: shape.right,
                top: shape.top,
                bottom: shape.bottom,
                mag: 1024,
            });
            continue;
        }
        let Some(chord) = &event.chord else {
            continue;
        };
        for rect in crate::side_shapes::accidental_rects(event, offset, bracket_padding) {
            out.push(LeftPart {
                kind: ShapeKind::Accidental,
                left: rect.left,
                right: rect.right,
                top: rect.top,
                bottom: rect.bottom,
                mag: 1024,
            });
        }
        // Left notehead parentheses (`ParenthesisLayout::
        // layoutChordParentheses`, `parenthesislayout.cpp:65-87`).
        for rect in crate::parenthesis::left_rects(chord, offset) {
            out.push(LeftPart {
                kind: ShapeKind::Parenthesis,
                left: rect.left,
                right: rect.right,
                top: rect.top,
                bottom: rect.bottom,
                mag: 1024,
            });
        }
        let head_offsets = head_offsets(chord, strokes);
        for (note, &head_x) in chord.notes.iter().zip(&head_offsets) {
            let y = note.line * HALF_SP;
            let head_left = offset + head_x;
            let head_width = width_of(note.head);
            out.push(LeftPart {
                kind: ShapeKind::Note,
                left: head_left,
                right: head_left + head_width,
                top: y - HALF_SP,
                bottom: y + HALF_SP,
                mag: 1024,
            });
            for ledger in ledger_lines(note.line) {
                let y = ledger * HALF_SP;
                out.push(LeftPart {
                    kind: ShapeKind::Ledger,
                    left: head_left - strokes.ledger_extension,
                    right: head_left + head_width + strokes.ledger_extension,
                    top: y - strokes.ledger_width / 2,
                    bottom: y + strokes.ledger_width / 2,
                    mag: 1024,
                });
            }
        }
        // The stem is part of the chord shape (`ChordLayout::fillShape`,
        // `chordlayout.cpp:3392-3394`): CLEF -> STEM is 0.75 sp
        // (`paddingtable.cpp:241`). Same box as `right_parts`.
        if crate::atoms::has_stem(chord.duration) {
            let lines = chord.notes.iter().map(|note| note.line);
            if let (Some(high), Some(low)) = (lines.clone().min(), lines.max()) {
                let head_right = chord
                    .notes
                    .iter()
                    .zip(&head_offsets)
                    .map(|(note, &head_x)| offset + head_x + width_of(note.head))
                    .max()
                    .unwrap_or(offset);
                let (left, right, top, bottom) = if chord.stem_up {
                    (
                        head_right - strokes.stem_width,
                        head_right,
                        high * HALF_SP - STEM_LENGTH,
                        low * HALF_SP,
                    )
                } else {
                    (
                        offset,
                        offset + strokes.stem_width,
                        high * HALF_SP,
                        low * HALF_SP + STEM_LENGTH,
                    )
                };
                out.push(LeftPart {
                    kind: ShapeKind::Stem,
                    left,
                    right,
                    top,
                    bottom,
                    mag: 1024,
                });
            }
        }
    }
    // `ChordLayout::appendGraceNotes` (`chordlayout.cpp:2902-2917`) and
    // `Segment::createShape` (`segment.cpp:2701-2713`): before-grace notes
    // belong to the left side of this segment's shape.
    crate::grace_sides::extend_left_parts(events, x, bracket_padding, strokes, &mut out);
    out
}

/// `minHorizontalDistance(clefShape, followingShape)`
/// (`horizontalspacing.cpp:1216-1283`): the distance from the clef segment x
/// (its right edge) to the following segment x.
pub(crate) fn to_following(
    clef: &ClefBox,
    small: bool,
    following: &[LeftPart],
    clef_note: i32,
    style: &StyleSettings,
) -> i32 {
    let ledger = Strokes::from_style(style).ledger_extension;
    let mag = clef_mag(small);
    let mut distance = 0;
    for part in following {
        let clearance = if matches!(part.kind, ShapeKind::Accidental | ShapeKind::Parenthesis) {
            ACCIDENTAL_CLEARANCE
        } else {
            CLEARANCE
        };
        let base_padding = match part.kind {
            ShapeKind::Note | ShapeKind::Rest => clef_note,
            ShapeKind::Accidental => SP * 3 / 5,
            // `paddingtable.cpp:117-118`: max(clefKeyRightMargin -
            // ledgerLineLength / 2, ledgerPad).
            ShapeKind::Ledger => (clef_note - ledger / 2).max(SP / 4),
            ShapeKind::Stem => 3 * SP / 4,
            ShapeKind::ChordLine => SP * 35 / 100,
            // CLEF→HOOK and CLEF→NOTEDOT keep the table's 0.1 sp default.
            ShapeKind::Hook | ShapeKind::NoteDot => SP / 10,
            ShapeKind::Parenthesis => {
                external_paren_padding(ShapeKind::Clef, ShapeKind::Parenthesis, style)
            }
            // Signs never open a chord or rest segment.
            ShapeKind::BarLine | ShapeKind::Clef | ShapeKind::KeySig | ShapeKind::TimeSig => {
                SP / 10
            }
        };
        let padding = padded(base_padding, mag, part.mag);
        for rect in &clef.rects {
            let intersection =
                rect.bottom + clearance > part.top && rect.top < part.bottom + clearance;
            let zero_width = rect.left == rect.right || part.left == part.right;
            let needed = if part.kind == ShapeKind::Note {
                // `doComputeKerningType(CLEF, NOTE)` -> KERN_UNTIL_RIGHT_EDGE
                // (`:1715-1716`); every other following element is KERNING.
                if intersection || zero_width {
                    Some(rect.right - part.left + padding)
                } else {
                    Some(rect.right - part.left)
                }
            } else if intersection || zero_width {
                Some(rect.right - part.left + padding)
            } else {
                None
            };
            if let Some(needed) = needed {
                distance = distance.max(needed);
            }
        }
    }
    distance.max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clef_box_uses_the_glyph_height() {
        let f = ClefBox::new("fClef", ClefType::F, true, true);
        let g = ClefBox::new("gClef", ClefType::G, true, true);
        assert!(f.rects.iter().any(|r| r.bottom > r.top));
        assert!(g.rects.iter().any(|r| r.bottom > r.top));
        assert!(g.right > 0);
        assert!(g.rects.iter().all(|r| r.right <= 0));
    }

    #[test]
    fn no_previous_shape_means_no_right_aligned_clef() {
        assert!(from_previous(
            core::iter::empty(),
            &ClefBox::new("fClef", ClefType::F, true, true),
            true,
            &StyleSettings::for_version(4)
        )
        .is_none());
    }
}
