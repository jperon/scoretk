// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` (`TLayout::layoutChordLine`),
// `src/engraving/rendering/score/tdraw.cpp` (`TDraw::draw(const ChordLine*)`),
// `src/engraving/dom/chordline.h` (`isToTheLeft`, `isBelow`) and the chordline
// part of `src/engraving/rendering/score/chordlayout.cpp` and
// `src/engraving/rendering/score/horizontalspacing.cpp` of MuseScore Studio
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

//! Chord lines: falls, doits, plops and scoops.
//!
//! Only the four ordinary curved signs are drawn. The model stores the type
//! alone: `<straight>`, `<wavy>` and a hand-edited `<Path>` are not carried,
//! so `TLayout::layoutChordLine`'s straight and wavy branches are not ported.
//!
//! Lengths are fixed-point staff spaces of the unscaled staff, y growing
//! downward from the top staff line (the natural page frame before
//! `scale_staff_range` scales a staff's magnitude). The chord's x is its
//! ink-left head edge, as in `crate::side_shapes`.

use alloc::vec::Vec;

use scoretk_core::model::ChordLineType;
use scoretk_smufl::units_to_fixed;

use crate::accidentals::{glyph_box, Rect};
use crate::atoms::{Atom, ChordAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::grace::{intrinsic_mag, ledger_lines, scaled};
use crate::layout::staff_len;
use crate::side_shapes::{self, Part};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// `1.2 * baseLength`, horizontal part of the curve (`tlayout.cpp:1542`).
const HORIZONTAL_RATIO: f64 = 1.2;
/// `horOffset` 0.33 sp (`tlayout.cpp:1565`).
const HORIZONTAL_OFFSET: f64 = 0.33;
/// `vertOffset` 0.25 sp (`tlayout.cpp:1566`).
const VERTICAL_OFFSET: f64 = 0.25;
/// `chordlineThickness` 0.16 sp (`styledef.cpp:2013`). Values written in
/// scores older than 4.1 are ignored by MuseScore (`style.cpp:413-415`), so
/// there is no legacy default to follow.
const THICKNESS: f64 = 0.16;
/// `BAR_LINE` -> `CHORDLINE` padding, 0.65 sp (`paddingtable.cpp:194-195`).
pub(crate) const BARLINE_PADDING: i32 = SP * 65 / 100;
/// C++ layout coordinates are internal units at 1200 dpi (`dom/mscore.h:70-71`):
/// `DPMM = DPI / INCH`.
const DPMM: f64 = 1200.0 / 25.4;

/// Side and vertical direction of a chord line (`dom/chordline.h:97-98`).
fn directions(kind: ChordLineType) -> (bool, bool) {
    match kind {
        // `isToTheLeft`: PLOP or SCOOP; `isBelow`: SCOOP or FALL.
        ChordLineType::Fall => (false, true),
        ChordLineType::Doit => (false, false),
        ChordLineType::Plop => (true, false),
        ChordLineType::Scoop => (true, true),
    }
}

/// Parameters of one layout, provided by the atom pass or the page pass.
pub(crate) struct Params {
    pub up: bool,
    pub bracket_padding: i32,
    pub dot_note_distance: i32,
    pub dot_dot_distance: i32,
    /// Score spatium in millimetres, for the integer truncation of `setBbox`.
    pub spatium_mm: f64,
    /// `arpeggioNoteDistance`, in fixed staff spaces.
    pub arpeggio_note_distance: i32,
    /// Stroke geometry of the score style.
    pub strokes: Strokes,
}

/// The laid-out line, relative to the chord's ink-left x and the staff's top
/// line, in the natural unscaled frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Metrics {
    pub left: bool,
    /// Position of the path's start point.
    pub pos_x: i32,
    pub pos_y: i32,
    /// Cubic end point relative to the start (`cubicTo(x2, y2)`,
    /// `tlayout.cpp:1546-1559`).
    pub x2: i32,
    pub y2: i32,
    /// Pen width (`chordlineThickness * mag`, `tdraw.cpp:1169`).
    pub width: i32,
    /// The spacing shape: `ldata->bbox().translated(ldata->pos())`
    /// (`chordlayout.cpp:299-310, 682-692`). Its local coordinates went
    /// through the truncated integers of `setBbox(int x1, int y1, int width,
    /// int height)` (`tlayout.cpp:1598-1608`).
    pub shape: Rect,
}

fn rounded(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

fn offset_fixed(fraction: f64) -> i32 {
    rounded(fraction * f64::from(SP))
}

fn thickness(own: i32) -> i32 {
    rounded(THICKNESS * f64::from(own))
}

/// The shape elements of the chord, relative to its ink-left head x.
///
/// `ChordLayout::fillShape` (`chordlayout.cpp:3352-3469`) adds the notes
/// (heads, dots and accidentals), the stem, the hook, the arpeggio, the
/// ledger lines and the attached elements. The chord line itself, harmony and
/// lyrics are removed before `layoutChordLine` reads the shape
/// (`tlayout.cpp:1575-1585`).
fn shape_boxes(
    event: &Atom,
    chord: &ChordAtom,
    params: &Params,
    own: i32,
) -> (Vec<Rect>, Vec<Rect>) {
    let mut boxes = Vec::new();
    let mut dots = Vec::new();
    let shifts = crate::seconds::head_shifts(&chord.notes, params.up, own, params.strokes);
    let left_bearing = |name: &str| scaled(glyph_box(name).left, own);
    let in_place = if params.up {
        chord.notes.last()
    } else {
        chord.notes.first()
    };
    let reference_left = in_place.map_or(0, |note| left_bearing(note.head));
    let origin = |note: &crate::atoms::NoteAtom, shift: i32| {
        if shift == 0 {
            -left_bearing(note.head)
        } else {
            -reference_left + shift
        }
    };

    // Dots: `placeDots` (`chordlayout.cpp:2490-2562`) and its x cursor
    // `dotPosX` (`chordlayout.cpp:2728-2759`).
    let dot_origin = chord
        .notes
        .iter()
        .zip(&shifts)
        .filter_map(|(note, &shift)| {
            let head = scoretk_smufl::glyph(note.head)?;
            let body = units_to_fixed(head.bbox[2] + head.bbox[0]);
            Some(origin(note, shift) + scaled(body, own))
        })
        .max()
        .unwrap_or(0);

    for (note, &shift) in chord.notes.iter().zip(&shifts) {
        let y = note.line * HALF_SP;
        let head = glyph_box(note.head)
            .scaled(own)
            .moved(origin(note, shift), y);
        boxes.push(head);
        // Ledger lines (`ChordLayout::layoutLedgerLines`, `chordlayout.cpp:1363-1419`).
        let ledger_thickness = scaled(params.strokes.ledger_width, own);
        for ledger in ledger_lines(note.line) {
            let ly = ledger * HALF_SP;
            boxes.push(Rect {
                left: head.left - scaled(params.strokes.ledger_extension, own),
                top: ly - ledger_thickness / 2,
                right: head.right + scaled(params.strokes.ledger_extension, own),
                bottom: ly + ledger_thickness / 2,
            });
        }
        if chord.dots > 0 && !chord.shared_head && !note.hidden {
            for index in 0..usize::from(chord.dots) {
                let dx = dot_origin
                    + scaled(
                        params.dot_note_distance + index as i32 * params.dot_dot_distance,
                        own,
                    );
                let dy = (note.line + note.dot_offset) * HALF_SP;
                let dot = glyph_box("augmentationDot").scaled(own).moved(dx, dy);
                dots.push(dot);
                boxes.push(dot);
            }
        }
    }
    // Accidentals are children of the notes (`fillNoteShape`,
    // `tlayout.cpp:4126-4128`) and already positioned by `AccidentalsLayout`.
    boxes.extend(side_shapes::accidental_rects(
        event,
        0,
        params.bracket_padding,
    ));
    // The arpeggio is part of the chord shape (`chordlayout.cpp:3404-3408`).
    if let Some(extent) = crate::arpeggios::extent(
        event,
        params.bracket_padding,
        params.arpeggio_note_distance,
        params.strokes,
    ) {
        if let (Some(top), Some(bottom)) = (chord.notes.first(), chord.notes.last()) {
            boxes.push(Rect {
                left: -extent,
                top: top.line * HALF_SP - HALF_SP,
                right: 0,
                bottom: bottom.line * HALF_SP + HALF_SP,
            });
        }
    }
    // A stem lies inside the head's width and a hook lies several spaces
    // away from the head, outside the height band of the chord line
    // (`tlayout.cpp:1558-1566`): neither changes the edge at that height.
    (boxes, dots)
}

/// Lays out the chord line of `event`, in the natural unscaled frame.
pub(crate) fn layout(event: &Atom, chord: &ChordAtom, params: &Params) -> Option<Metrics> {
    let kind = event_chord_line(event)?;
    let (left, below) = directions(kind);
    let top = chord.notes.first()?;
    let own = intrinsic_mag(chord);
    let note_y = top.line * HALF_SP;
    let vertical = offset_fixed(VERTICAL_OFFSET);
    let y = note_y + if below { vertical } else { -vertical };
    let base = own;
    let x2 = if left {
        -rounded(HORIZONTAL_RATIO * f64::from(base))
    } else {
        rounded(HORIZONTAL_RATIO * f64::from(base))
    };
    let y2 = if below { base } else { -base };
    let y_below = y + base;

    let (boxes, dots) = shape_boxes(event, chord, params, own);
    let overlap = |rect: &Rect| rect.bottom > y && rect.top < y_below;
    let mut edge = if left { i32::MAX } else { i32::MIN };
    for rect in boxes.iter().filter(|rect| overlap(rect)) {
        if left {
            edge = edge.min(rect.left);
        } else {
            edge = edge.max(rect.right);
        }
    }
    if edge == i32::MAX || edge == i32::MIN {
        edge = 0;
    }
    if !left {
        // "Always place lines to the right of dots" (`tlayout.cpp:1588-1598`):
        // `xMin` starts at `chordShape.left()`, then takes the right edge of
        // each dot.
        let mut x_min = boxes.iter().map(|rect| rect.left).min().unwrap_or(0);
        for dot in &dots {
            x_min = x_min.max(dot.right);
        }
        edge = edge.max(x_min);
    }
    let horizontal = offset_fixed(HORIZONTAL_OFFSET);
    let pos_x = if left {
        edge - horizontal
    } else {
        edge + horizontal
    };

    // `setBbox(int x1, int y1, int width, int height)` (`tlayout.cpp:
    // 1599-1608`): the path's bounding rectangle is truncated to whole
    // internal units before being stored in the layout data. Internal units
    // are 1200 dpi; one score staff space is `spatium_mm * DPMM` of them.
    let sp_internal = params.spatium_mm * DPMM;
    let base_internal = sp_internal * f64::from(own) / f64::from(SP);
    let (r_x, r_y, r_w, r_h) = if left {
        (
            -HORIZONTAL_RATIO * base_internal,
            if below { 0.0 } else { -base_internal },
            HORIZONTAL_RATIO * base_internal,
            base_internal,
        )
    } else {
        (
            0.0,
            if below { 0.0 } else { -base_internal },
            HORIZONTAL_RATIO * base_internal,
            base_internal,
        )
    };
    let trunc = |value: f64| (value as i32) as f64;
    let to_fixed = |value: f64| rounded(value * f64::from(SP) / sp_internal);
    let x1 = trunc(r_x);
    let y1 = trunc(r_y);
    let width = trunc(r_w);
    let height = trunc(r_h);
    let left_fixed = to_fixed(x1);
    let top_fixed = to_fixed(y1);
    let right_fixed = to_fixed(x1 + width);
    let bottom_fixed = to_fixed(y1 + height);
    let shape = Rect {
        left: pos_x + left_fixed,
        top: y + top_fixed,
        right: pos_x + right_fixed,
        bottom: y + bottom_fixed,
    };

    Some(Metrics {
        left,
        pos_x,
        pos_y: y,
        x2,
        y2,
        width: thickness(own),
        shape,
    })
}

fn event_chord_line(event: &Atom) -> Option<ChordLineType> {
    event.chord_line
}

/// Right-side spacing part of a right-facing chord line, relative to the
/// segment x (`offset = event.x - x`).
pub(crate) fn right_part(event: &Atom, offset: i32, params: &Params) -> Option<Part> {
    let chord = event.chord.as_ref()?;
    let metrics = layout(event, chord, params)?;
    if metrics.left {
        return None;
    }
    Some(side_shapes::chordline_part(
        metrics.shape.top,
        metrics.shape.bottom,
        metrics.shape.right + offset,
    ))
}

/// Left-side spacing rectangle of a left-facing chord line, relative to the
/// segment x.
pub(crate) fn left_rect(event: &Atom, offset: i32, params: &Params) -> Option<Rect> {
    let chord = event.chord.as_ref()?;
    let metrics = layout(event, chord, params)?;
    if !metrics.left {
        return None;
    }
    Some(metrics.shape.moved(offset, 0))
}

/// All shape boxes of the chord other than the chord line itself, relative
/// to the segment x: the current shape a previous chord line must kern
/// against (`Shape` of the segment, `horizontalspacing.cpp:1228-1263`).
pub(crate) fn shape_rects(event: &Atom, offset: i32, params: &Params) -> Vec<Rect> {
    let Some(chord) = event.chord.as_ref() else {
        return Vec::new();
    };
    let own = intrinsic_mag(chord);
    let (boxes, _) = shape_boxes(event, chord, params, own);
    boxes
        .into_iter()
        .map(|rect| rect.moved(offset, 0))
        .collect()
}

/// Draws the chord lines of one staff of a system.
#[allow(clippy::too_many_arguments)] // page-local helper, same fields as layout
pub(crate) fn place_system(
    out: &mut DisplayList,
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    y: i32,
    mag: i32,
    part: usize,
    bracket_padding: i32,
    dot_note_distance: i32,
    dot_dot_distance: i32,
    spatium_mm: f64,
    arpeggio_note_distance: i32,
    strokes: Strokes,
) {
    for (index, &(x, event)) in events.iter().enumerate() {
        let Some(chord) = event.chord.as_ref().filter(|_| event.chord_line.is_some()) else {
            continue;
        };
        if chord.notes.is_empty() {
            continue;
        }
        let up = stems
            .get(index)
            .copied()
            .flatten()
            .map_or(chord.stem_up, |(up, _)| up);
        let params = Params {
            up,
            bracket_padding,
            dot_note_distance,
            dot_dot_distance,
            spatium_mm,
            arpeggio_note_distance,
            strokes,
        };
        let Some(metrics) = layout(event, chord, &params) else {
            continue;
        };
        out.set_measure(event.measure, part);
        out.set_note(Some(event.id));
        // x offsets follow the staff magnitude now (the shared segment grid
        // does not scale); y offsets are emitted in the natural frame and
        // `scale_staff_range` scales them with the staff.
        let start_x = x + staff_len(metrics.pos_x, mag);
        let start_y = y + event.dy + metrics.pos_y;
        let x2 = staff_len(metrics.x2, mag);
        let y2 = metrics.y2;
        let (c1, c2, end) = if metrics.left {
            (
                (start_x, start_y + y2 / 2),
                (start_x + x2 / 2, start_y + y2),
                (start_x + x2, start_y + y2),
            )
        } else {
            (
                (start_x + x2 / 2, start_y),
                (start_x + x2, start_y + y2 / 2),
                (start_x + x2, start_y + y2),
            )
        };
        out.push(DisplayItem::stroke(
            ItemKind::ChordLine,
            (start_x, start_y),
            c1,
            c2,
            end,
            metrics.width,
        ));
        out.set_note(None);
    }
}
