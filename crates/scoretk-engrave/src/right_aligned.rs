// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `HorizontalSpacing::minHorizontalDistance`, `computeKerning`,
// `isSameVoiceKerningLimited`, `isNeverKernable`, `isAlwaysKernable`,
// `computeNoteKerningType`, `doComputeKerningType`, `computePadding`,
// `computeVerticalClearance`, `spaceAgainstPreviousSegments` and
// `moveRightAlignedSegments`
// (`src/engraving/rendering/score/horizontalspacing.cpp:327-412, 634-678,
// 1216-1283, 1438-1460, 1614-1646, 1648-1726`) and of the padding table
// (`src/engraving/rendering/paddingtable.cpp:48-246`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), as well as `TLayout::layoutBreath`
// (`src/engraving/rendering/score/tlayout.cpp:1475-1503`), Copyright (C)
// MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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

//! Right-aligned segments of `HorizontalSpacing`: mid-measure clefs and
//! breaths (`Segment::isRightAligned`, `dom/segment.h:325`) are placed from
//! the preceding shapes (`spaceAgainstPreviousSegments`) and right-aligned
//! against the following segment (`moveRightAlignedSegments`).

use alloc::{vec, vec::Vec};

use scoretk_core::model::{ClefType, StyleSettings};

use crate::accidentals::{glyph_box, glyph_shape, head_offsets, Rect};
use crate::atoms::{rest_name, Atom, AtomKind};
use crate::grace::ledger_lines;
use crate::parenthesis::{external_paren_padding, ShapeKind};
use crate::side_shapes::Part;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP, STAFF_HEIGHT, STEM_LENGTH};

/// `computeVerticalClearance` (`horizontalspacing.cpp:1636-1646`): 0,1 sp
/// when the second item is an accidental or a parenthesis, 0,2 sp otherwise.
const CLEARANCE: i32 = SP / 5;
const ACCIDENTAL_CLEARANCE: i32 = SP / 10;
/// `absoluteMinPadding` in `minHorizontalDistance` (`:1218`).
const ABSOLUTE_MIN_PADDING: i32 = SP / 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RightKind {
    Clef,
    Breath,
}

/// The spacing shape of a right-aligned glyph, relative to its segment x
/// (its right edge is 0). A clef uses the cut-out rectangles of
/// `EngravingFont::constructShapeWithCutouts` (`engravingfont.cpp:973-1045`);
/// a legacy Emmentaler score has no SMuFL anchors and uses the plain bounding
/// box (`:993-995`). A breath uses `TLayout::layoutBreath`'s `symBbox`
/// rectangle translated by `pos = (-bbox.right(), posY)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RightAlignedBox {
    /// Shape elements in segment coordinates; the right edge of the glyph is
    /// 0 and the glyph hangs to its left (`tlayout.cpp:1502`).
    pub rects: Vec<Rect>,
    /// X of the glyph's right edge relative to its origin, for placing the
    /// event at `segment_x - right`.
    pub right: i32,
    pub kind: RightKind,
    /// `EngravingItem::mag()` in 1/1024.
    pub mag: i32,
    /// Source track's voice (`0..4`), compared by
    /// `isSameVoiceKerningLimited` (`horizontalspacing.cpp:1624`).
    pub voice: u8,
}

impl RightAlignedBox {
    /// Clef constructor, kept under the historical name used by callers.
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
            kind: RightKind::Clef,
            mag,
            voice: 0,
        }
    }

    /// `TLayout::layoutBreath` (`tlayout.cpp:1475-1503`): the glyph box is
    /// translated to `posX = -bbox.right()` and `posY` is half the height for
    /// a caesura, `-0.5 sp` above the staff, or `+0.5 sp + height` below.
    /// The voice offset for a below-staff item is the staff height, which
    /// corresponds to the direction placement above.
    pub(crate) fn breath(glyph: &str, caesura: bool, below: bool, voice: u8) -> Self {
        let local = glyph_box(glyph);
        let height = local.bottom - local.top;
        let voice_offset = if below { STAFF_HEIGHT } else { 0 };
        let shift = voice_offset
            + if caesura {
                height / 2
            } else if below {
                SP / 2 + height
            } else {
                -SP / 2
            };
        let right = local.right;
        let moved = local.moved(-right, shift);
        Self {
            rects: vec![moved],
            right,
            kind: RightKind::Breath,
            mag: 1024,
            voice,
        }
    }
}

/// The lower bound of a right-aligned segment's x (its right edge), from the
/// shapes that precede it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FromPrevious {
    /// Least x of the segment (right edge of the glyph), in the atoms'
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
pub(crate) fn padded(base: i32, from_mag: i32, to_mag: i32) -> i32 {
    let scaled = base * (from_mag + to_mag) / (2 * 1024);
    scaled.max(ABSOLUTE_MIN_PADDING)
}

fn fixed(value: f64) -> i32 {
    (value * SP as f64).round() as i32
}

/// `CLEF -> BAR_LINE` padding (`paddingtable.cpp:123`, `clefBarlineDistance`)
/// scaled by the average magnitude (`horizontalspacing.cpp:1438-1460`). The
/// bar line has magnitude 1.0 (`1024`), a clef segment uses `smallClefMag`
/// (`segmentlayout.cpp:42-48`).
pub(crate) fn barline_padding(style: &StyleSettings, small: bool) -> i32 {
    padded(fixed(style.clef_barline_distance_sp), clef_mag(small), 1024)
}

/// `BREATH -> BAR_LINE` padding: `table[BREATH].fill(1.0 * spatium)` and
/// `elem[BREATH] = 1.0 * spatium` (`paddingtable.cpp:176-180`), scaled by the
/// average magnitude of the breath (1.0) and the bar line (1.0).
pub(crate) fn breath_barline_padding() -> i32 {
    padded(SP, 1024, 1024)
}

/// Placement of a right-aligned segment at the end of a measure, combining
/// the lower bound of the preceding shapes (`spaceAgainstPreviousSegments`,
/// `horizontalspacing.cpp:391-412`) with the following bar line
/// (`moveRightAlignedSegments`, `:634-678`).
pub(crate) fn end_placement(
    previous_right: Option<i32>,
    natural_barline: i32,
    barline_padding: i32,
) -> (i32, i32) {
    let from_barline = natural_barline - barline_padding;
    let right = previous_right.map_or(from_barline, |r| r.max(from_barline));
    let barline_base = (right + barline_padding).max(natural_barline);
    (right, barline_base)
}

fn clef_mag(small: bool) -> i32 {
    crate::courtesy::clef_mag(small)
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
    /// Item magnitude (`EngravingItem::mag`), averaged with the box's in
    /// `computePadding` (`horizontalspacing.cpp:1447-1449`).
    pub mag: i32,
    pub voice: u8,
}

fn limited(kind: ShapeKind) -> bool {
    matches!(
        kind,
        ShapeKind::Note
            | ShapeKind::NoteDot
            | ShapeKind::Rest
            | ShapeKind::Stem
            | ShapeKind::ChordLine
            | ShapeKind::Breath
    )
}

fn never_kernable(kind: ShapeKind) -> bool {
    matches!(
        kind,
        ShapeKind::BarLine | ShapeKind::KeySig | ShapeKind::TimeSig
    )
}

fn always_kernable(kind: ShapeKind) -> bool {
    matches!(kind, ShapeKind::Parenthesis | ShapeKind::ChordLine)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kern {
    Kerning,
    NonKerning,
    UntilRightEdge,
}

fn kerning(prev: ShapeKind, target: RightKind, same_voice: bool) -> Kern {
    match target {
        RightKind::Clef => {
            if never_kernable(prev) && !always_kernable(prev) {
                Kern::NonKerning
            } else if prev == ShapeKind::Note {
                // `computeNoteKerningType(note, clef)` (`:1728-1731`).
                Kern::UntilRightEdge
            } else {
                Kern::Kerning
            }
        }
        RightKind::Breath => {
            let prev_limited = limited(prev);
            if prev_limited && same_voice {
                // `isSameVoiceKerningLimited` (`:1648-1663`): BREATH and
                // NOTE/NOTEDOT/REST/STEM/CHORDLINE.
                return Kern::NonKerning;
            }
            if never_kernable(prev) && !always_kernable(prev) {
                // `isNeverKernable` (`:1665-1683`).
                return Kern::NonKerning;
            }
            // `doComputeKerningType(const Breath*, ...)` (`:1700-1726`)
            // defaults to KERNING for every other item.
            Kern::Kerning
        }
    }
}

fn kerning_from_target(target: RightKind, next: ShapeKind, same_voice: bool) -> Kern {
    match target {
        RightKind::Clef => {
            if never_kernable(next) && !always_kernable(next) {
                Kern::NonKerning
            } else if next == ShapeKind::Note {
                // `doComputeKerningType(CLEF, NOTE)` (`:1715-1716`).
                Kern::UntilRightEdge
            } else {
                Kern::Kerning
            }
        }
        RightKind::Breath => {
            if limited(next) && same_voice {
                return Kern::NonKerning;
            }
            if never_kernable(next) && !always_kernable(next) {
                return Kern::NonKerning;
            }
            Kern::Kerning
        }
    }
}

fn padding_from(prev: ShapeKind, target: RightKind, style: &StyleSettings) -> i32 {
    let ledger = Strokes::from_style(style).ledger_extension;
    match target {
        RightKind::Clef => match prev {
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
            // `paddingtable.cpp:140-152`: KEYSIG and TIMESIG -> CLEF both
            // keep the table's 1.0 sp.
            ShapeKind::KeySig | ShapeKind::TimeSig => SP,
            ShapeKind::BarLine => fixed(style.clef_left_margin_sp),
            ShapeKind::Clef => 3 * SP / 4,
            ShapeKind::Breath => SP,
            // `ARPEGGIO` only fills its NOTE/LEDGER/ACCIDENTAL row entries
            // (`paddingtable.cpp:166-168`); CLEF keeps the 0.1 sp initial unit.
            ShapeKind::Arpeggio => ABSOLUTE_MIN_PADDING,
        },
        RightKind::Breath => match prev {
            // `paddingtable.cpp:176-180`: every row/column BREATH is 1.0 sp,
            // except CHORDLINE's later fill/column and external parentheses.
            ShapeKind::ChordLine => SP * 35 / 100,
            ShapeKind::Parenthesis => {
                external_paren_padding(ShapeKind::Parenthesis, ShapeKind::Breath, style)
            }
            _ => SP,
        },
    }
}

fn padding_to(target: RightKind, next: ShapeKind, clef_note: i32, style: &StyleSettings) -> i32 {
    let ledger = Strokes::from_style(style).ledger_extension;
    match target {
        RightKind::Clef => match next {
            ShapeKind::Note | ShapeKind::Rest => clef_note,
            ShapeKind::Accidental => SP * 3 / 5,
            // `paddingtable.cpp:117-118`: max(clefKeyRightMargin -
            // ledgerLineLength / 2, ledgerPad).
            ShapeKind::Ledger => (clef_note - ledger / 2).max(SP / 4),
            ShapeKind::Stem => 3 * SP / 4,
            ShapeKind::ChordLine => SP * 35 / 100,
            ShapeKind::Hook | ShapeKind::NoteDot => SP / 10,
            ShapeKind::Parenthesis => {
                external_paren_padding(ShapeKind::Clef, ShapeKind::Parenthesis, style)
            }
            ShapeKind::BarLine => fixed(style.clef_barline_distance_sp),
            ShapeKind::KeySig => fixed(style.clef_key_distance_sp),
            ShapeKind::TimeSig => fixed(style.clef_timesig_distance_sp),
            ShapeKind::Clef => 3 * SP / 4,
            ShapeKind::Breath => SP,
            // `paddingtable.cpp:120`: CLEF -> ARPEGGIO = 0.65 sp.
            ShapeKind::Arpeggio => 13 * SP / 20,
        },
        RightKind::Breath => match next {
            ShapeKind::ChordLine => SP * 35 / 100,
            ShapeKind::Parenthesis => {
                external_paren_padding(ShapeKind::Breath, ShapeKind::Parenthesis, style)
            }
            // `paddingtable.cpp:176-180` keeps BREATH -> ARPEGGIO at 1.0 sp.
            _ => SP,
        },
    }
}

/// Least right-aligned segment x (right edge) clearing `previous`, mirroring
/// `minHorizontalDistance(prevShape, box)` (`horizontalspacing.cpp:1216-1283`)
/// through `spaceAgainstPreviousSegments` (`:327-412`).
pub(crate) fn from_previous<'a>(
    previous: impl Iterator<Item = (u32, u16, i32, &'a [Part])>,
    box_: &RightAlignedBox,
    style: &StyleSettings,
) -> Option<FromPrevious> {
    let mut best: Option<FromPrevious> = None;
    for (voice, segment, x, parts) in previous {
        // `minHorizontalDistance(segment, segment)` returns max(d, 0)
        // (`horizontalspacing.cpp:1294-1360`).
        let mut need = 0;
        for part in parts {
            let base_padding = padding_from(part.kind, box_.kind, style);
            let padding = padded(base_padding, 1024, box_.mag);
            let kern = kerning(part.kind, box_.kind, voice == u32::from(box_.voice));
            let clearance = if part.kind == ShapeKind::Parenthesis {
                ACCIDENTAL_CLEARANCE
            } else {
                CLEARANCE
            };
            for rect in &box_.rects {
                let intersection =
                    part.bottom + clearance > rect.top && part.top < rect.bottom + clearance;
                let zero_width = rect.left == rect.right;
                let needed = match kern {
                    // `minHorizontalDistance` (`:1252-1257`): NON_KERNING
                    // always adds the padding.
                    Kern::NonKerning => Some(part.right - rect.left + padding),
                    Kern::UntilRightEdge if !intersection && !zero_width => {
                        Some(part.right - rect.left)
                    }
                    _ if intersection || zero_width => Some(part.right - rect.left + padding),
                    _ => None,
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

/// Right-side shape of a key or time signature event before a right-aligned
/// clef (`Segment::createShape`, `segment.cpp:2701-2713`;
/// `TLayout::layoutKeySig`, `tlayout.cpp:3611-3617`).
pub(crate) fn sign_right_parts(
    kind: &AtomKind,
    style: &StyleSettings,
) -> Vec<crate::side_shapes::Part> {
    let header_style = crate::header_layout::HeaderStyle::from_style(style);
    let (right, item_kind) = match kind {
        AtomKind::KeySig {
            fifths,
            prev_fifths,
            naturals,
            clef,
        } => (
            header_style.key_width(*fifths, *prev_fifths, *naturals, *clef),
            ShapeKind::KeySig,
        ),
        AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } => (
            crate::header_layout::time_sig_width(*time_type, *numerator, *denominator),
            ShapeKind::TimeSig,
        ),
        _ => return Vec::new(),
    };
    alloc::vec![crate::side_shapes::Part {
        top: 0,
        bottom: 4 * SP,
        right,
        padding: 0,
        kind: item_kind,
        chordline: false,
    }]
}

fn width_of(name: &str) -> i32 {
    let b = glyph_box(name);
    b.right - b.left
}

/// The left-side boxes of the chord/rest events of one segment, relative to
/// the segment cursor `x`.
pub(crate) fn following_left_parts(
    events: &[Atom],
    x: i32,
    bracket_padding: i32,
    note_distance: i32,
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
                voice: event.voice as u8,
            });
            continue;
        }
        let Some(chord) = &event.chord else {
            continue;
        };
        // The arpeggio is part of the chord shape (`chordlayout.cpp:3376-
        // 3410`): its left edge reaches `extent` left of the chord origin.
        if let Some(extent) =
            crate::arpeggios::extent(event, bracket_padding, note_distance, strokes)
        {
            let ys = chord.notes.iter().map(|note| note.line);
            let top = ys.clone().min().map_or(0, |line| line * HALF_SP - HALF_SP);
            let bottom = ys.max().map_or(0, |line| line * HALF_SP + HALF_SP);
            out.push(LeftPart {
                kind: ShapeKind::Arpeggio,
                left: offset - extent,
                right: offset,
                top,
                bottom,
                mag: 1024,
                voice: event.voice as u8,
            });
        }
        for rect in crate::side_shapes::accidental_rects(event, offset, bracket_padding) {
            out.push(LeftPart {
                kind: ShapeKind::Accidental,
                left: rect.left,
                right: rect.right,
                top: rect.top,
                bottom: rect.bottom,
                mag: 1024,
                voice: event.voice as u8,
            });
        }
        for rect in crate::parenthesis::left_rects(chord, offset) {
            out.push(LeftPart {
                kind: ShapeKind::Parenthesis,
                left: rect.left,
                right: rect.right,
                top: rect.top,
                bottom: rect.bottom,
                mag: 1024,
                voice: event.voice as u8,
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
                voice: event.voice as u8,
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
                    voice: event.voice as u8,
                });
            }
        }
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
                    voice: event.voice as u8,
                });
            }
        }
    }
    crate::grace_sides::extend_left_parts(events, x, bracket_padding, strokes, &mut out);
    out
}

/// `minHorizontalDistance(box, followingShape)` (`horizontalspacing.cpp:
/// 1216-1283`): the distance from the right-aligned segment x (its right
/// edge) to the following segment x.
pub(crate) fn to_following(
    box_: &RightAlignedBox,
    following: &[LeftPart],
    clef_note: i32,
    style: &StyleSettings,
) -> i32 {
    let mut distance = 0;
    for part in following {
        let clearance = if matches!(part.kind, ShapeKind::Accidental | ShapeKind::Parenthesis) {
            ACCIDENTAL_CLEARANCE
        } else {
            CLEARANCE
        };
        let base_padding = padding_to(box_.kind, part.kind, clef_note, style);
        let padding = padded(base_padding, box_.mag, part.mag);
        let kern = kerning_from_target(
            box_.kind,
            part.kind,
            usize::from(box_.voice) == usize::from(part.voice),
        );
        for rect in &box_.rects {
            let intersection =
                rect.bottom + clearance > part.top && rect.top < part.bottom + clearance;
            let zero_width = rect.left == rect.right || part.left == part.right;
            let needed = match kern {
                Kern::NonKerning => Some(rect.right - part.left + padding),
                Kern::UntilRightEdge if !intersection && !zero_width => {
                    Some(rect.right - part.left)
                }
                _ if intersection || zero_width => Some(rect.right - part.left + padding),
                _ => None,
            };
            if let Some(needed) = needed {
                distance = distance.max(needed);
            }
        }
    }
    distance.max(0)
}
