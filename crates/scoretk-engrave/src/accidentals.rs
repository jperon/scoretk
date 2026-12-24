// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/accidentalslayout.cpp` et
// `accidentalslayout.h`, et de `EngravingFont::constructShapeWithCutouts`
// (`engraving/internal/engravingfont.cpp:973-1045`) de MuseScore Studio 4.7.4,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Stacking of the accidentals of all the chords a staff has at one tick
//! (`AccidentalsLayout`).
//!
//! Lengths are fixed-point staff spaces of the unscaled staff, y grows
//! downward from the top staff line. The style switches that are off by
//! default and that the model does not read
//! (`accidentalOrderFollowsNoteDisplacement`,
//! `alignAccidentalOctavesAcrossSubChords`, `keepAccidentalSecondsTogether`,
//! `alignOffsetOctaveAccidentals`, `styledef.cpp:248-251`) are not ported, nor
//! are brackets and user stacking offsets.

use alloc::vec;
use alloc::vec::Vec;

use scoretk_core::model::StyleSettings;
use scoretk_smufl::{anchor, glyph, units_to_fixed};

use crate::accidental_glyph::{self, AccidentalBracket};
use crate::atoms::ChordAtom;
use crate::layout::{mirrored_heads, staff_len, stem_anchor_offset};
use crate::style::{HALF_SP, LEDGER_EXTENSION, LEDGER_WIDTH, SP, STEM_WIDTH};

// Hardcoded engraving parameters (`accidentalslayout.cpp:55-66`).
const VERTICAL_ACC_TO_ACC: i32 = SP * 15 / 100;
const VERTICAL_SHARP_TO_SHARP: i32 = SP * 5 / 100;
const VERTICAL_ACC_TO_CHORD: i32 = SP / 10;
const ADDITIONAL_PADDING_FOR_VERTICALS: i32 = SP / 10;
const X_POS_SPLIT_THRESHOLD: i32 = SP / 2;
const X_VERTICAL_ALIGNMENT_THRESHOLD: i32 = SP * 75 / 100;
const SHARP_NATURAL_LEDGER_PADDING: i32 = SP / 10;
const REDUCED_FLAT_TO_NOTE_PADDING: i32 = SP * 15 / 100;
const FLAT_KERNING_OF_FOURTH: i32 = -(SP * 15 / 100);
const NATURAL_KERNING_OF_FOURTH: i32 = -(SP * 5 / 100);
/// ACCIDENTAL to LEDGER_LINE (`paddingtable.cpp:216`).
const ACCIDENTAL_TO_LEDGER: i32 = SP * 18 / 100;
/// `accidentalslayout.h:99-100`.
const SMALL_GROUP_LIMIT: usize = 3;
const LARGE_GROUP_LIMIT: usize = 6;
/// `splitIntoSubChords` (`accidentalslayout.cpp:176`).
const LINE_DIFF_OF_SEVENTH: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self {
            left: x0.min(x1),
            top: y0.min(y1),
            right: x0.max(x1),
            bottom: y0.max(y1),
        }
    }

    pub(crate) fn moved(self, x: i32, y: i32) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    pub(crate) fn scaled(self, mag: i32) -> Self {
        Self {
            left: staff_len(self.left, mag),
            top: staff_len(self.top, mag),
            right: staff_len(self.right, mag),
            bottom: staff_len(self.bottom, mag),
        }
    }

    /// `RectF::intersects`: a shared edge is not an intersection.
    fn intersects(self, other: Rect) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

/// `mu::engraving::intersects` (`infrastructure/shape.h:192-198`).
fn overlap(a: i32, b: i32, c: i32, d: i32, clearance: i32) -> bool {
    a != b && c != d && b + clearance > c && a < d + clearance
}

/// The bounding box of a SMuFL glyph, origin at the glyph's own.
pub(crate) fn glyph_box(name: &str) -> Rect {
    let Some(g) = glyph(name) else {
        return Rect::new(0, 0, SP, SP);
    };
    Rect::new(
        units_to_fixed(g.bbox[0]),
        -units_to_fixed(g.bbox[3]),
        units_to_fixed(g.bbox[2]),
        -units_to_fixed(g.bbox[1]),
    )
}

/// `EngravingFont::constructShapeWithCutouts` (`engravingfont.cpp:973-1045`):
/// the box of a glyph as up to six rectangles leaving its cut-out corners free.
pub(crate) fn glyph_shape(name: &str) -> Vec<Rect> {
    let bbox = glyph_box(name);
    let found = glyph(name);
    let cut = |corner: &str| {
        found
            .and_then(|g| anchor(g, corner))
            .filter(|&a| a != (0, 0))
            .map(|a| (units_to_fixed(a.0), -units_to_fixed(a.1)))
    };
    let (nw, ne) = (cut("cutOutNW"), cut("cutOutNE"));
    let (sw, se) = (cut("cutOutSW"), cut("cutOutSE"));
    if nw.is_none() && ne.is_none() && sw.is_none() && se.is_none() {
        return vec![bbox];
    }
    let (nw_cut, ne_cut, se_cut) = (nw.is_some(), ne.is_some(), se.is_some());
    let Rect {
        left,
        top,
        right,
        bottom,
    } = bbox;
    let nw = nw.unwrap_or((left, top));
    let ne = ne.unwrap_or((right, top));
    let sw = sw.unwrap_or((left, bottom));
    let se = se.unwrap_or((right, bottom));
    let left_inset = nw.0.max(sw.0);
    let right_inset = ne.0.min(se.0);
    let top_inset = nw.1.max(ne.1);
    let bottom_inset = sw.1.min(se.1);

    let mut rects = vec![Rect::new(sw.0, bottom, se.0, top_inset)];
    if se_cut {
        rects.push(Rect::new(right, se.1, left_inset, ne.1));
    }
    let top_placed = !se_cut || ne_cut;
    if top_placed {
        rects.push(Rect::new(nw.0, top, ne.0, bottom_inset));
    }
    if !top_placed || nw_cut {
        rects.push(Rect::new(left, sw.1, right_inset, nw.1));
    }
    if left_inset > right_inset && top_inset < bottom_inset {
        rects.push(Rect::new(left, bottom_inset, right, top_inset));
    }
    if left_inset < right_inset && top_inset > bottom_inset {
        rects.push(Rect::new(left_inset, bottom, right_inset, top));
    }
    rects
}

/// `AccidentalType` reduced to the types the engraver draws. Every rule
/// below that names a type in `accidentalslayout.cpp` compares this enum
/// exactly: only the two flats kern into a ledger or note below, only a sharp
/// and a natural have a ledger-line exception, only a plain sharp pairs with
/// a sharp clearance, and so on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Flat,
    Natural,
    Sharp,
    DoubleFlat,
    DoubleSharp,
    NaturalFlat,
    NaturalSharp,
    TripleFlat,
    TripleSharp,
}

impl Kind {
    fn of(name: &str) -> Self {
        match name {
            "accidentalFlat" => Self::Flat,
            "accidentalNatural" => Self::Natural,
            "accidentalDoubleFlat" => Self::DoubleFlat,
            "accidentalDoubleSharp" => Self::DoubleSharp,
            "accidentalNaturalFlat" => Self::NaturalFlat,
            "accidentalNaturalSharp" => Self::NaturalSharp,
            "accidentalTripleFlat" => Self::TripleFlat,
            "accidentalTripleSharp" => Self::TripleSharp,
            // `accidental_name` maps the remaining types to `accidentalSharp`.
            _ => Self::Sharp,
        }
    }

    /// `isFlat` in `AccidentalsLayout::computePadding`
    /// (`accidentalslayout.cpp:779-780`): FLAT or FLAT2 only.
    fn is_flat(self) -> bool {
        matches!(self, Self::Flat | Self::DoubleFlat)
    }
}

/// An element of the chords the accidentals must clear (`createChordsShape`,
/// `accidentalslayout.cpp:259-283`).
#[derive(Clone, Copy)]
enum Item {
    Note,
    Ledger,
    Stem,
}

#[derive(Clone, Copy)]
struct Element {
    item: Item,
    rect: Rect,
    /// `EngravingItem::y()`: relative to the chord, so to the staff.
    y: i32,
    mag: i32,
}

struct Accidental {
    chord: usize,
    note: usize,
    kind: Kind,
    bracket: AccidentalBracket,
    line: i32,
    mag: i32,
    /// `note->x()`: the head's offset inside its chord (a second).
    note_x: i32,
    /// `note->x() + chord->x()`.
    head_x: i32,
    /// `acc->bbox()`: the layout shape, brackets included.
    bbox: Rect,
    /// `acc->symBbox(acc->symId())`: the main glyph alone, used by
    /// `groupAccidentalsByXPos` (`accidentalslayout.cpp:389-406`).
    main_bbox: Rect,
    shape: Vec<Rect>,
    octaves: Vec<usize>,
    column: i32,
    vertical_subgroup: u8,
    /// Glyph origin relative to the segment.
    x: i32,
}

impl Accidental {
    fn y(&self) -> i32 {
        self.line * HALF_SP
    }

    fn placed_shape(&self, x: i32) -> Vec<Rect> {
        self.shape.iter().map(|r| r.moved(x, self.y())).collect()
    }
}

struct Padding {
    accidental: i32,
    note: i32,
}

/// `createChordsShape` (`accidentalslayout.cpp:259-283`): ledger lines, note
/// heads with their cut-outs and stem of every chord, where `place_chord`
/// draws them.
fn chords_shape(chords: &[(i32, &ChordAtom)]) -> Vec<Element> {
    let mut shape = Vec::new();
    for &(chord_x, chord) in chords {
        if chord.notes.is_empty() {
            continue;
        }
        let mag = crate::grace::intrinsic_mag(chord);
        let offsets = head_offsets(chord);
        for (note, &offset) in chord.notes.iter().zip(&offsets) {
            let x = chord_x + offset;
            let bbox = glyph_box(note.head);
            let head_w = bbox.right - bbox.left;
            let head_left = staff_len(bbox.left, mag);
            let thickness = staff_len(LEDGER_WIDTH, mag);
            for line in crate::grace::ledger_lines(note.line) {
                let y = line * HALF_SP;
                let left = x - staff_len(LEDGER_EXTENSION, mag);
                let width = staff_len(head_w + 2 * LEDGER_EXTENSION, mag);
                shape.push(Element {
                    item: Item::Ledger,
                    rect: Rect::new(left, y - thickness / 2, left + width, y + thickness / 2),
                    y,
                    mag,
                });
            }
            let y = note.line * HALF_SP;
            for rect in glyph_shape(note.head) {
                shape.push(Element {
                    item: Item::Note,
                    rect: rect.scaled(mag).moved(x - head_left, y),
                    y,
                    mag,
                });
            }
        }
        if !crate::atoms::has_stem(chord.duration) {
            continue;
        }
        let up = chord.stem_up;
        let anchor = if up {
            chord.notes.iter().max_by_key(|n| n.line)
        } else {
            chord.notes.iter().min_by_key(|n| n.line)
        };
        let Some(anchor) = anchor else { continue };
        let width = staff_len(STEM_WIDTH, mag);
        let stem_head = if up {
            chord.notes.first()
        } else {
            chord.notes.last()
        }
        .map_or("noteheadBlack", |note| note.head);
        let stem_left_offset = -staff_len(glyph_box(stem_head).left, mag)
            + staff_len(
                crate::layout::stem_anchor_x(stem_head, up) - STEM_WIDTH / 2,
                mag,
            );
        let left = chord_x + stem_left_offset;
        let y = anchor.line * HALF_SP;
        let near = y + staff_len(stem_anchor_offset(anchor.head, up), mag);
        let far = if up {
            y - chord.stem_len
        } else {
            y + chord.stem_len
        };
        shape.push(Element {
            item: Item::Stem,
            rect: Rect::new(left, near, left + width, far),
            y: near.min(far),
            mag,
        });
    }
    shape
}

/// The x of each head relative to its chord, as `place_chord` sets it.
pub(crate) fn head_offsets(chord: &ChordAtom) -> Vec<i32> {
    let mag = crate::grace::intrinsic_mag(chord);
    chord
        .notes
        .iter()
        .zip(mirrored_heads(chord))
        .map(|(note, mirrored)| {
            let width = glyph_box(note.head);
            let width = staff_len(width.right - width.left, mag);
            match (mirrored, chord.stem_up) {
                (false, _) => 0,
                (true, true) => -width,
                (true, false) => width,
            }
        })
        .collect()
}

/// `minAccidentalToChordDistance` with `computePadding`,
/// `kerningLimitationsIntoChord` and `additionalPaddingForVerticals`
/// (`accidentalslayout.cpp:745-810, 937-950`): how far left of the segment the
/// accidental's origin must go to clear the chords.
fn chord_distance(acc: &Accidental, shape: &[Rect], chords: &[Element], padding: &Padding) -> i32 {
    let shape_right = shape.iter().map(|r| r.right).max().unwrap_or(0);
    let shape_top = shape.iter().map(|r| r.top).min().unwrap_or(0);
    let shape_bottom = shape.iter().map(|r| r.bottom).max().unwrap_or(0);
    let mut distance = 0;
    for part in shape {
        for element in chords {
            let chord = element.rect;
            if overlap(
                part.top,
                part.bottom,
                chord.top,
                chord.bottom,
                VERTICAL_ACC_TO_CHORD,
            ) {
                let below = element.y > acc.y();
                let mag = (acc.mag + element.mag) / 2;
                let mut pad = match element.item {
                    Item::Ledger if acc.kind.is_flat() && below => 0,
                    Item::Ledger
                        if acc.kind == Kind::Sharp && element.y > acc.y() + SP * 11 / 10 =>
                    {
                        0
                    }
                    Item::Note if acc.kind.is_flat() && below => REDUCED_FLAT_TO_NOTE_PADDING,
                    Item::Ledger => staff_len(ACCIDENTAL_TO_LEDGER, mag),
                    Item::Note | Item::Stem => staff_len(padding.note, mag),
                };
                if acc.kind == Kind::Natural
                    && acc.bracket == AccidentalBracket::None
                    && matches!(element.item, Item::Stem)
                {
                    pad += ADDITIONAL_PADDING_FOR_VERTICALS;
                }
                distance = distance.max(part.right - chord.left + pad);
            }
            if matches!(element.item, Item::Ledger)
                && matches!(acc.kind, Kind::Natural | Kind::Sharp)
                && element.y > shape_top
                && element.y < shape_bottom
            {
                distance = distance.max(shape_right - chord.left + SHARP_NATURAL_LEDGER_PADDING);
            }
        }
    }
    distance
}

/// `isExceptionOfNaturalsSixth` (`accidentalslayout.cpp:899-903`).
fn naturals_sixth(a: &Accidental, b: &Accidental) -> bool {
    a.kind == Kind::Natural && b.kind == Kind::Natural && (b.line - a.line).abs() == 5
}

/// `verticalPadding` (`accidentalslayout.cpp:1140-1145`).
fn vertical_padding(a: &Accidental, b: &Accidental) -> i32 {
    let clearance = if a.kind == Kind::Sharp && b.kind == Kind::Sharp {
        VERTICAL_SHARP_TO_SHARP
    } else {
        VERTICAL_ACC_TO_ACC
    };
    staff_len(clearance, (a.mag + b.mag) / 2)
}

/// `canFitInSameColumn` (`accidentalslayout.cpp:905-915`).
fn same_column(a: &Accidental, b: &Accidental) -> bool {
    if naturals_sixth(a, b) {
        return true;
    }
    let (first, second) = (a.bbox.moved(0, a.y()), b.bbox.moved(0, b.y()));
    !overlap(
        first.top,
        first.bottom,
        second.top,
        second.bottom,
        vertical_padding(a, b),
    )
}

/// `isExceptionOfFourth` (`accidentalslayout.cpp:876-895`): a flat a fourth
/// above another flat or a natural kerns under it, except when either sign is
/// a square bracket at full size.
fn exception_of_fourth(a: &Accidental, b: &Accidental) -> bool {
    if (a.bracket == AccidentalBracket::Bracket || b.bracket == AccidentalBracket::Bracket)
        && a.mag == 1024
        && b.mag == 1024
    {
        return false;
    }
    a.kind.is_flat() && (b.kind.is_flat() || b.kind == Kind::Natural) && a.line - b.line == 3
}

/// `minAccidentalToAccidentalGroupDistance` with `isExceptionOfFourth`,
/// `kerningOfFourth` and `additionalPaddingForVerticals`
/// (`accidentalslayout.cpp:812-897, 920-950`). Updates the column of
/// accidental `index`.
fn group_distance(
    all: &mut [Accidental],
    index: usize,
    mut shape: Vec<Rect>,
    group: &[(usize, Rect)],
    padding: &Padding,
) -> i32 {
    let acc = &all[index];
    let mut column = acc.column;
    let mut distance = 0;
    // `safetyNet` (`accidentalslayout.cpp:820`).
    for _ in 0..50 {
        let mut current = 0;
        let mut collision = false;
        let right = shape.iter().map(|r| r.right).max().unwrap_or(0);
        for &(other, element) in group {
            let other = &all[other];
            if exception_of_fourth(acc, other) {
                let kerning = if other.kind == Kind::Natural {
                    NATURAL_KERNING_OF_FOURTH
                } else {
                    FLAT_KERNING_OF_FOURTH
                };
                let needed = right - element.left + kerning;
                if needed > current {
                    collision = true;
                    current = needed;
                }
                column = column.max(other.column + 1);
                continue;
            }
            let vertical = vertical_padding(acc, other);
            let horizontal = staff_len(padding.accidental, (acc.mag + other.mag) / 2);
            // "If the tolerance for detecting intersections is the same as
            // the padding, we may randomly detect wrong intersections".
            let tolerance = horizontal * 999 / 1000;
            let grown = Rect {
                left: element.left - tolerance,
                top: element.top - vertical,
                right: element.right + tolerance,
                bottom: element.bottom + vertical,
            };
            if !shape.iter().any(|r| r.intersects(grown)) {
                continue;
            }
            collision = true;
            if !naturals_sixth(acc, other) {
                column = column.max(other.column + 1);
            }
            let line_difference = other.line - acc.line;
            let extra = if acc.kind == Kind::Natural
                && acc.bracket == AccidentalBracket::None
                && matches!(other.kind, Kind::Natural | Kind::Flat | Kind::DoubleFlat)
                && (-2..=5).contains(&line_difference)
            {
                ADDITIONAL_PADDING_FOR_VERTICALS
            } else {
                0
            };
            for part in &shape {
                if overlap(part.top, part.bottom, element.top, element.bottom, vertical) {
                    current = current.max(part.right - element.left + horizontal + extra);
                }
            }
        }
        for part in &mut shape {
            *part = part.moved(-current, 0);
        }
        distance += current;
        if !collision {
            break;
        }
    }
    all[index].column = column;
    distance
}

/// `groupAccidentalsByXPos`, `splitAccordingToAccidDisplacement` and
/// `moveOctavesToSecondGroup` (`accidentalslayout.cpp:343-440`). The keys are
/// not rounded to MuseScore's drawing unit.
fn priority_groups(
    all: &mut [Accidental],
    members: &[usize],
    chords: &[Element],
    padding: &Padding,
) -> Vec<Vec<usize>> {
    let mut keyed: Vec<(i32, usize)> = members
        .iter()
        .map(|&index| {
            let acc = &all[index];
            let rough = [acc.main_bbox.moved(0, acc.y())];
            let x = -chord_distance(acc, &rough, chords, padding);
            (x + acc.main_bbox.right - acc.main_bbox.left, index)
        })
        .collect();
    keyed.sort_by_key(|&(x, _)| x);
    let split = keyed
        .windows(2)
        .find(|pair| pair[1].0 - pair[0].0 > X_POS_SPLIT_THRESHOLD)
        .map_or(i32::MAX, |pair| pair[1].0);
    let mut groups = [Vec::new(), Vec::new()];
    for (x, index) in keyed {
        let group = usize::from(x < split);
        all[index].vertical_subgroup = group as u8;
        groups[group].push(index);
    }
    let [mut first, mut second] = groups;
    if first.len() > 1 && !second.is_empty() {
        let mut kept = Vec::new();
        for index in first {
            if all[index].octaves.iter().any(|o| second.contains(o)) {
                all[index].vertical_subgroup = 1;
                second.push(index);
            } else {
                kept.push(index);
            }
        }
        first = kept;
    }
    let mut groups = vec![first, second];
    groups.retain(|group| !group.is_empty());
    for group in &mut groups {
        sort_top_down(all, group);
    }
    groups
}

/// `sortTopDown` (`accidentalslayout.cpp:1117-1129`).
fn sort_top_down(all: &[Accidental], group: &mut [usize]) {
    group.sort_by(|&a, &b| {
        all[a]
            .line
            .cmp(&all[b].line)
            .then(all[b].head_x.cmp(&all[a].head_x))
    });
}

/// `findAndInsertOctave` (`accidentalslayout.cpp:681-712`).
fn insert_octaves(
    all: &[Accidental],
    index: usize,
    placed: &mut Vec<usize>,
    remaining: &mut Vec<usize>,
    accept_above: bool,
    accept_below: bool,
) -> bool {
    let line = all[index].line;
    let mut found = false;
    for &octave in &all[index].octaves {
        let other = all[octave].line;
        if !((other < line && accept_above) || (other > line && accept_below)) {
            continue;
        }
        if let Some(position) = remaining.iter().position(|&i| i == octave) {
            remaining.remove(position);
            placed.push(octave);
            found = true;
        }
    }
    found
}

/// `computeStandardOrdering` (`accidentalslayout.cpp:552-577`): alternately
/// from the top and from the bottom, octaves together.
fn standard_order(all: &[Accidental], group: &[usize]) -> Vec<usize> {
    let mut remaining = group.to_vec();
    let mut placed = Vec::with_capacity(group.len());
    let mut top = true;
    while !remaining.is_empty() {
        let index = take(&mut remaining, top);
        placed.push(index);
        if insert_octaves(all, index, &mut placed, &mut remaining, true, true) {
            top = true;
        } else {
            top = !top;
        }
    }
    placed
}

fn take(remaining: &mut Vec<usize>, top: bool) -> usize {
    let position = if top { 0 } else { remaining.len() - 1 };
    remaining.remove(position)
}

/// `computeCompactOrdering` (`accidentalslayout.cpp:579-650`): every
/// accidental is followed by those which fit in its column.
fn compact_order(all: &[Accidental], group: &[usize]) -> Vec<usize> {
    let total = group.len();
    let bottom = group[total - 1];
    let mut remaining = group.to_vec();
    let mut placed = Vec::with_capacity(total);
    let mut top = true;
    while !remaining.is_empty() {
        let mut current = take(&mut remaining, top);
        placed.push(current);
        let mut fits = false;
        let mut hit_bottom = false;
        if insert_octaves(all, current, &mut placed, &mut remaining, !top, top) {
            fits = true;
            current = placed[placed.len() - 1];
            hit_bottom = current == bottom;
        }
        let mut order = remaining.clone();
        if !top {
            order.reverse();
        }
        for other in order {
            let (line, next) = (all[current].line, &all[other]);
            if (top && next.line < line) || (!top && next.line > line) {
                continue;
            }
            if !same_column(&all[current], next) || !next.octaves.is_empty() {
                continue;
            }
            fits = true;
            placed.push(other);
            current = other;
            hit_bottom |= other == bottom;
            remaining.retain(|&i| i != other);
        }
        if hit_bottom || (fits && total <= LARGE_GROUP_LIMIT) {
            top = true;
        } else {
            top = !top;
        }
    }
    placed
}

/// `determineStackingOrder` and `computeOrderingWithLeastColumns`
/// (`accidentalslayout.cpp:512-550`).
fn stacking_order(all: &[Accidental], group: &[usize]) -> Vec<usize> {
    if group.len() <= SMALL_GROUP_LIMIT {
        return standard_order(all, group);
    }
    if group.len() > LARGE_GROUP_LIMIT {
        return compact_order(all, group);
    }
    let columns = |order: &[usize]| {
        let mut column = vec![0; order.len()];
        let mut max = 0;
        for i in 1..order.len() {
            column[i] = max;
            for j in (0..i).rev() {
                if column[j] < max {
                    continue;
                }
                if !same_column(&all[order[i]], &all[order[j]]) {
                    max += 1;
                    column[i] = max;
                }
            }
        }
        max
    };
    let standard = standard_order(all, group);
    let compact = compact_order(all, group);
    if columns(&compact) < columns(&standard) {
        compact
    } else {
        standard
    }
}

/// `splitIntoSubChords` and `mergeAdjacentSubGroupsIfTooSmall`
/// (`accidentalslayout.cpp:173-226`); `order` is sorted top down.
fn sub_chords(all: &[Accidental], order: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut previous = 0;
    for &index in order {
        match groups.last_mut() {
            Some(group) if all[index].line - previous < LINE_DIFF_OF_SEVENTH => group.push(index),
            _ => groups.push(vec![index]),
        }
        previous = all[index].line;
    }
    let mut i = 0;
    while i + 1 < groups.len() {
        let small = groups[i].len() + groups[i + 1].len() <= SMALL_GROUP_LIMIT;
        if small && all[groups[i + 1][0]].note_x <= SP / 2 {
            let next = groups.remove(i + 1);
            groups[i].extend(next);
            i = 0;
        } else {
            i += 1;
        }
    }
    groups
}

/// `stackAccidental` and `checkZeroColumn` (`accidentalslayout.cpp:291-325`).
fn stack(
    all: &mut [Accidental],
    index: usize,
    chords: &[Element],
    placed: &mut Vec<usize>,
    group: &mut Vec<(usize, Rect)>,
    padding: &Padding,
) {
    let mut x = chord_distance(&all[index], &all[index].placed_shape(0), chords, padding);
    let shape = all[index].placed_shape(-x);
    x += group_distance(all, index, shape, group, padding);
    all[index].x = -x;
    if all[index].column == 0 {
        let right = all[index].bbox.right - x;
        all[index].column = placed
            .iter()
            .filter(|&&other| right < all[other].bbox.left + all[other].x)
            .map(|&other| all[other].column + 1)
            .max()
            .unwrap_or(0);
    }
    group.extend(all[index].placed_shape(-x).into_iter().map(|r| (index, r)));
    placed.push(index);
}

/// `verticallyAlignAccidentals`, `collectVerticalSets` and `alignVerticalSets`
/// (`accidentalslayout.cpp:953-1103`).
fn align(all: &mut [Accidental], order: &[usize], sub_chords: &[Vec<usize>], padding: &Padding) {
    let mut grouped = vec![false; all.len()];
    let mut sets: Vec<Vec<usize>> = Vec::new();
    for (i, &first) in order.iter().enumerate() {
        if grouped[first] {
            continue;
        }
        let mut set = vec![first];
        for &other in &order[i + 1..] {
            let (a, b) = (&all[first], &all[other]);
            if a.kind == b.kind
                && !grouped[other]
                && a.mag == b.mag
                && a.column == b.column
                && a.vertical_subgroup == b.vertical_subgroup
                && (a.x - b.x).abs() < X_VERTICAL_ALIGNMENT_THRESHOLD
            {
                set.push(other);
                grouped[first] = true;
                grouped[other] = true;
            }
        }
        if set.len() > 1 {
            sets.push(set);
        }
    }
    if sets.is_empty() {
        return;
    }
    sets.sort_by_key(|set| all[set[0]].column);
    let mut columns: Vec<Vec<usize>> = Vec::new();
    for &index in sub_chords.iter().flatten() {
        let column = all[index].column as usize;
        if columns.len() <= column {
            columns.resize(column + 1, Vec::new());
        }
        columns[column].push(index);
    }
    for set in &sets {
        let right = set
            .iter()
            .map(|&i| all[i].bbox.right + all[i].x)
            .min()
            .unwrap_or(0);
        for &i in set {
            all[i].x = right - all[i].bbox.right;
        }
        // Re-check the outer ones for collisions.
        let current = all[set[0]].column as usize;
        let mut group = Vec::new();
        for column in columns.iter().skip(current) {
            for &index in column {
                let mut x = all[index].x;
                if !set.contains(&index) {
                    let shape = all[index].placed_shape(x);
                    x -= group_distance(all, index, shape, &group, padding);
                    all[index].x = x;
                }
                group.extend(all[index].placed_shape(x).into_iter().map(|r| (index, r)));
            }
        }
    }
}

/// `AccidentalsLayout::layoutAccidentals` (`accidentalslayout.cpp:70-170`) for
/// the chords, each with its x offset from the segment, that a staff has at
/// one tick. Returns for every note of every chord the x of its accidental
/// relative to the chord, `None` without one or for a redundant one (same
/// sign on the same line).
pub(crate) fn positions(
    chords: &[(i32, &ChordAtom)],
    style: &StyleSettings,
) -> Vec<Vec<Option<i32>>> {
    let mut result: Vec<Vec<Option<i32>>> = chords
        .iter()
        .map(|(_, chord)| vec![None; chord.notes.len()])
        .collect();
    let padding = Padding {
        accidental: (style.accidental_distance_sp * SP as f64) as i32,
        note: (style.accidental_note_distance_sp * SP as f64) as i32,
    };
    let bracket_padding = (style.bracketed_accidental_padding_sp * SP as f64) as i32;
    let mut all: Vec<Accidental> = Vec::new();
    for (chord_index, &(chord_x, chord)) in chords.iter().enumerate() {
        let mag = crate::grace::intrinsic_mag(chord);
        for (note_index, (note, note_x)) in chord.notes.iter().zip(head_offsets(chord)).enumerate()
        {
            let Some(name) = note.accidental else {
                continue;
            };
            let kind = Kind::of(name);
            if all.iter().any(|a| a.kind == kind && a.line == note.line) {
                continue;
            }
            let bracket = note.accidental_bracket;
            let layout = accidental_glyph::layout(name, bracket, bracket_padding);
            all.push(Accidental {
                chord: chord_index,
                note: note_index,
                kind,
                bracket,
                line: note.line,
                mag,
                note_x,
                head_x: chord_x + note_x,
                bbox: layout.bbox.scaled(mag),
                main_bbox: glyph_box(name).scaled(mag),
                shape: layout.shape.iter().map(|r| r.scaled(mag)).collect(),
                octaves: Vec::new(),
                column: 0,
                vertical_subgroup: 0,
                x: 0,
            });
        }
    }
    if all.is_empty() {
        return result;
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    sort_top_down(&all, &mut order);
    // `findOctavesAndSeconds` (`accidentalslayout.cpp:155-171`); seconds only
    // matter to `keepAccidentalSecondsTogether`.
    for &first in &order {
        let octaves: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&other| {
                other != first
                    && all[other].kind == all[first].kind
                    && (all[other].line - all[first].line) % 7 == 0
            })
            .collect();
        all[first].octaves = octaves;
    }
    let shape = chords_shape(chords);
    let mut sub_chords = sub_chords(&all, &order);
    let mut placed = Vec::new();
    let mut group = Vec::new();
    for members in &mut sub_chords {
        let mut stacked = Vec::new();
        for priority in priority_groups(&mut all, members, &shape, &padding) {
            stacked.extend(stacking_order(&all, &priority));
        }
        for &index in &stacked {
            stack(&mut all, index, &shape, &mut placed, &mut group, &padding);
        }
        *members = stacked;
    }
    align(&mut all, &order, &sub_chords, &padding);
    for acc in &all {
        result[acc.chord][acc.note] = Some(acc.x - chords[acc.chord].0);
    }
    result
}

/// Stores the result of [`positions`] in a chord; a redundant sign is dropped.
pub(crate) fn apply(chord: &mut ChordAtom, positions: &[Option<i32>]) {
    for (note, &position) in chord.notes.iter_mut().zip(positions) {
        if position.is_none() {
            note.accidental = None;
        }
        note.accidental_x = position;
    }
}
