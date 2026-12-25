// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/ornament.cpp` (`showCueNote`, `updateCueNote`),
// `src/engraving/rendering/score/tlayout.cpp`
// (`TLayout::layoutOrnamentCueNote`), `src/engraving/rendering/score/
// parenthesislayout.cpp` (`ParenthesisLayout::setChordValues,
// layoutParentheses, createPathAndShape`), `src/engraving/rendering/score/
// chordlayout.cpp` (`ChordLayout::fillShape, updateLedgerLines`),
// `src/engraving/rendering/score/horizontalspacing.cpp`
// (`HorizontalSpacing::minHorizontalDistance, computePadding, computeKerning`)
// and `src/engraving/rendering/paddingtable.cpp` of MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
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

//! The small cue note drawn after a trill's ornament when `Ornament::
//! showCueNote()` is true: its head, accidental, parentheses and ledger lines,
//! its position against the parent chord (`TLayout::layoutOrnamentCueNote`)
//! and the shape it adds to horizontal spacing and to the skyline.

use alloc::vec;
use alloc::vec::Vec;

use scoretk_core::model::{StyleSettings, TrillCueNote};
use scoretk_smufl::{glyph, units_to_fixed};

use crate::accidental_glyph::{self, AccidentalBracket};
use crate::accidentals::{glyph_box, Rect};
use crate::atoms::{Atom, AtomKind, ChordAtom, NoteAtom};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::grace::{ledger_lines, push_glyph, push_path, scaled};
use crate::header_layout::HeaderStyle;
pub(crate) use crate::parenthesis::{chord_shape, min_horizontal_distance, Shape, ShapeKind};
use crate::parenthesis::{
    midpoint_thickness, paren_curve_points, parenthesis_shape, push_ledgers, scaled_rect,
    shoulder_width,
};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// `smallNoteMag` (`styledef.cpp:472`), in 1/1024: the cue chord is small
/// (`Ornament::updateCueNote`, `dom/ornament.cpp:416`). Rounded like
/// `graceNoteMag` (`grace.rs::GRACE_MAG`).
const CUE_MAG: i32 = 717;

/// Parentheses of the cue note, relative to the cue chord origin and its note
/// centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CueParens {
    pub left_x: i32,
    pub right_x: i32,
    /// Top of the parenthesis path relative to the note centre (`startY` in
    /// `ParenthesisLayout::setChordValues`, `parenthesislayout.cpp:471`).
    pub start_dy: i32,
    pub height: i32,
    pub mid: i32,
    pub shoulder: i32,
}

/// Drawing and spacing data of one trill cue note, attached to the chord
/// event of the trill's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrillCueAtom {
    pub(crate) line: i32,
    pub(crate) head: &'static str,
    pub(crate) accidental: Option<&'static str>,
    pub(crate) accidental_bracket: AccidentalBracket,
    /// Accidental origin relative to the cue chord origin, intrinsic
    /// magnitude included.
    pub(crate) accidental_x: Option<i32>,
    pub(crate) parens: Option<CueParens>,
    /// Cue chord origin relative to the parent chord's origin
    /// (`TLayout::layoutOrnamentCueNote`, `tlayout.cpp:4256-4268`).
    pub(crate) x: i32,
}

#[allow(clippy::too_many_arguments)] // cue note fields and its placement
fn cue_shape(
    line: i32,
    head: &'static str,
    accidental: Option<&'static str>,
    bracket: AccidentalBracket,
    accidental_x: Option<i32>,
    parens: Option<&CueParens>,
    voice: u8,
    bracket_padding: i32,
    strokes: Strokes,
) -> Vec<Shape> {
    let mag = CUE_MAG;
    let mut out = Vec::new();
    let y_line = line * HALF_SP;
    let head_box = glyph_box(head);
    out.push(Shape {
        kind: ShapeKind::Note,
        rect: scaled_rect(head_box, mag).moved(0, y_line),
        mag,
        voice,
    });
    if let (Some(name), Some(ax)) = (accidental, accidental_x) {
        let layout = accidental_glyph::layout(name, bracket, bracket_padding);
        for rect in &layout.shape {
            out.push(Shape {
                kind: ShapeKind::Accidental,
                rect: scaled_rect(*rect, mag).moved(ax, y_line),
                mag,
                voice,
            });
        }
    }
    push_ledgers(&mut out, head, 0, line, mag, voice, strokes);
    if let Some(parens) = parens {
        let top_y = y_line + parens.start_dy;
        out.extend(parenthesis_shape(
            -1,
            parens.left_x,
            top_y,
            parens.height,
            parens.mid,
            parens.shoulder,
            mag,
            voice,
        ));
        out.extend(parenthesis_shape(
            1,
            parens.right_x,
            top_y,
            parens.height,
            parens.mid,
            parens.shoulder,
            mag,
            voice,
        ));
    }
    out
}

/// Builds the cue atom and places it against the parent chord(s) `parents`
/// (`TLayout::layoutOrnamentCueNote`, `tlayout.cpp:4230-4268`).
pub(crate) fn layout_cue(
    cue: &TrillCueNote,
    line: i32,
    head: &'static str,
    style: &StyleSettings,
    voice: u8,
) -> TrillCueAtom {
    let accidental = cue.accidental.filter(|acc| acc.visible).and_then(|acc| {
        crate::atoms::accidental_name(acc.kind).map(|name| (name, AccidentalBracket::of(&acc)))
    });
    let (acc_name, acc_bracket) = match accidental {
        Some((name, bracket)) => (Some(name), bracket),
        None => (None, AccidentalBracket::None),
    };
    // Standalone accidental layout (`AccidentalsLayout::layoutAccidentals`
    // with the single cue chord, `accidentalslayout.cpp:75-110`).
    let accidental_x = acc_name.and_then(|name| {
        let note = NoteAtom {
            line,
            head,
            accidental: Some(name),
            accidental_bracket: acc_bracket,
            accidental_x: None,
            spelling: (cue.tpc, cue.pitch),
            id: crate::identity::NoteIdentity::default(),
            hidden: false,
            parentheses: false,
            dot_offset: 0,
        };
        let chord = ChordAtom {
            duration: 2,
            dots: 0,
            grace: true,
            slash: false,
            stem_up: true,
            stem_len: 0,
            notes: vec![note],
            shared_head: false,
            note_parens: Vec::new(),
        };
        crate::accidentals::positions(&[(0, &chord)], style)[0][0]
    });
    let bracket_padding = (style.bracketed_accidental_padding_sp * f64::from(SP)) as i32;
    let mut parens = None;
    if cue.parentheses {
        let head_box = scaled_rect(glyph_box(head), CUE_MAG);
        let y_line = line * HALF_SP;
        let head_top = y_line + head_box.top;
        let height = (head_box.bottom - head_box.top) + CUE_MAG / 2;
        let start_dy = (head_top - y_line) - CUE_MAG / 4;
        let mid = midpoint_thickness(height, CUE_MAG, style);
        let shoulder = shoulder_width(height, CUE_MAG, style);
        let dummy = cue_shape(
            line,
            head,
            acc_name,
            acc_bracket,
            accidental_x,
            None,
            voice,
            bracket_padding,
            Strokes::from_style(style),
        );
        let y_top = y_line + start_dy;
        let left_shape = parenthesis_shape(-1, 0, y_top, height, mid, shoulder, CUE_MAG, voice);
        let left_padding = min_horizontal_distance(&left_shape, &dummy, true, style).unwrap_or(0);
        let left_x = -left_padding;
        let mut with_left = dummy.clone();
        with_left.extend(parenthesis_shape(
            -1, left_x, y_top, height, mid, shoulder, CUE_MAG, voice,
        ));
        let right_shape = parenthesis_shape(1, 0, y_top, height, mid, shoulder, CUE_MAG, voice);
        let right_x = min_horizontal_distance(&with_left, &right_shape, true, style).unwrap_or(0);
        parens = Some(CueParens {
            left_x,
            right_x,
            start_dy,
            height,
            mid,
            shoulder,
        });
    }
    TrillCueAtom {
        line,
        head,
        accidental: acc_name,
        accidental_bracket: acc_bracket,
        accidental_x,
        parens,
        x: 0,
    }
}

/// Ink boxes of a rest as horizontal spacing sees it (`Rest::shape()` /
/// `RestLayout::fillShape`, `restlayout.cpp:652-672`), relative to the staff
/// top and the rest segment's origin.
pub(crate) fn rest_shape(
    event: &Atom,
    offset_voices: bool,
    voice: u8,
    style: &StyleSettings,
) -> Vec<Shape> {
    let dot_note = (style.dot_note_distance_sp * f64::from(SP)) as i32;
    let dot_dot = (style.dot_dot_distance_sp * f64::from(SP)) as i32;
    crate::rests::shape_boxes(event, 0, 0, offset_voices, dot_note, dot_dot)
        .into_iter()
        .map(|(x0, y0, x1, y1)| Shape {
            kind: ShapeKind::Rest,
            rect: Rect {
                left: x0,
                top: y0,
                right: x1,
                bottom: y1,
            },
            mag: 1024,
            voice,
        })
        .collect()
}

/// The bar line at the end of a measure (`TLayout::updateBarlineShape`,
/// `tlayout.cpp:1143-1188`): its left edge is the measure content end and it
/// spans the staff height. A non-zero width keeps `ShapeElement::isNull`
/// false; only its left edge and height enter `minHorizontalDistance`.
pub(crate) fn barline_shape(width: i32) -> Vec<Shape> {
    vec![Shape {
        kind: ShapeKind::BarLine,
        rect: Rect {
            left: 0,
            top: 0,
            right: width.max(1),
            bottom: 4 * SP,
        },
        mag: 1024,
        voice: 0,
    }]
}

fn time_sig_digit_name(value: u8) -> &'static str {
    match value {
        0 => "timeSig0",
        1 => "timeSig1",
        2 => "timeSig2",
        3 => "timeSig3",
        4 => "timeSig4",
        5 => "timeSig5",
        6 => "timeSig6",
        7 => "timeSig7",
        8 => "timeSig8",
        _ => "timeSig9",
    }
}

fn decimal_digits(mut value: u32) -> Vec<u8> {
    if value == 0 {
        return vec![0];
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push((value % 10) as u8);
        value /= 10;
    }
    digits.reverse();
    digits
}

fn glyph_advance(name: &str) -> i32 {
    glyph(name).map_or(SP, |item| units_to_fixed(item.advance))
}

/// Shape of a trailing clef, key signature or time signature at `origin_x`
/// relative to its segment origin (`Segment::createShape`, `segment.cpp:
/// 2581-2633`, plus the glyph layouts used by `place_event`). A single
/// bounding rectangle is enough for `minHorizontalDistance`: only its left
/// edge and vertical interval enter the pair loop.
pub(crate) fn sign_shape(event: &Atom, origin_x: i32, style: &StyleSettings) -> Vec<Shape> {
    let push = |kind: ShapeKind, rect: Rect, mag: i32| {
        vec![Shape {
            kind,
            rect,
            mag,
            voice: 0,
        }]
    };
    match event.kind {
        AtomKind::Clef { name, clef, small } => {
            let mag = crate::courtesy::clef_mag(small);
            let rect = scaled_rect(glyph_box(name), mag)
                .moved(origin_x, crate::clef::origin_offset(clef, SP));
            push(ShapeKind::Clef, rect, mag)
        }
        AtomKind::KeySig {
            fifths,
            prev_fifths,
            naturals,
            clef,
        } => {
            let header = HeaderStyle::from_style(style);
            let run = header.key_layout(fifths, prev_fifths, naturals, clef);
            let mut bounds: Option<Rect> = None;
            for symbol in &run.symbols {
                let rect =
                    glyph_box(symbol.glyph).moved(origin_x + symbol.x, symbol.line * HALF_SP);
                bounds = Some(match bounds {
                    Some(b) => Rect {
                        left: b.left.min(rect.left),
                        top: b.top.min(rect.top),
                        right: b.right.max(rect.right),
                        bottom: b.bottom.max(rect.bottom),
                    },
                    None => rect,
                });
            }
            bounds.map_or_else(Vec::new, |rect| push(ShapeKind::KeySig, rect, 1024))
        }
        AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } => {
            if !matches!(time_type, scoretk_core::model::TimeSigType::Normal) {
                let width = crate::layout::time_sig_ink_width(crate::courtesy::StartTime {
                    numerator,
                    denominator,
                    time_type,
                    show_courtesy: true,
                });
                return push(
                    ShapeKind::TimeSig,
                    Rect {
                        left: origin_x,
                        top: SP / 2,
                        right: origin_x + width.max(1),
                        bottom: 7 * SP / 2,
                    },
                    1024,
                );
            }
            let left = crate::header_layout::time_sig_left(time_type, numerator, denominator);
            let base_x = origin_x - left;
            let (num_w, num_h) = crate::layout::time_sig_rect(u32::from(numerator));
            let (den_w, den_h) = crate::layout::time_sig_rect(u32::from(denominator));
            let middle = 2 * SP;
            let (num_x, den_x) = if num_w >= den_w {
                (0, (num_w - den_w) / 2)
            } else {
                ((den_w - num_w) / 2, 0)
            };
            let num_y = middle - num_h / 2;
            let den_y = middle + den_h / 2;
            let mut bounds: Option<Rect> = None;
            let add_run = |value: u32, start_x: i32, run_y: i32, bounds: &mut Option<Rect>| {
                let mut pen = base_x + start_x;
                for digit in decimal_digits(value) {
                    let name = time_sig_digit_name(digit);
                    let rect = glyph_box(name).moved(pen, run_y);
                    *bounds = Some(match *bounds {
                        Some(b) => Rect {
                            left: b.left.min(rect.left),
                            top: b.top.min(rect.top),
                            right: b.right.max(rect.right),
                            bottom: b.bottom.max(rect.bottom),
                        },
                        None => rect,
                    });
                    pen += glyph_advance(name);
                }
            };
            add_run(u32::from(numerator), num_x, num_y, &mut bounds);
            add_run(u32::from(denominator), den_x, den_y, &mut bounds);
            bounds.map_or_else(Vec::new, |rect| push(ShapeKind::TimeSig, rect, 1024))
        }
        _ => Vec::new(),
    }
}

/// The cue note's element of its segment's shape, relative to that segment's
/// x. `offset` is the parent event's offset from the segment x.
pub(crate) fn segment_profile(
    cue: &TrillCueAtom,
    offset: i32,
    voice: u8,
    bracket_padding: i32,
    strokes: Strokes,
) -> Vec<Shape> {
    let mut shapes = cue_shape(
        cue.line,
        cue.head,
        cue.accidental,
        cue.accidental_bracket,
        cue.accidental_x,
        cue.parens.as_ref(),
        voice,
        bracket_padding,
        strokes,
    );
    let dx = offset + cue.x;
    for shape in &mut shapes {
        shape.rect = shape.rect.moved(dx, 0);
    }
    shapes
}

/// Recomputes the cue origin against all chords of its segment
/// (`TLayout::layoutOrnamentCueNote`, `tlayout.cpp:4257-4268`).
pub(crate) fn place_against_segment(
    cue: &mut TrillCueAtom,
    voice: u8,
    segment_chords: &[(&ChordAtom, u8)],
    style: &StyleSettings,
    bracket_padding: i32,
) {
    let local = cue_shape(
        cue.line,
        cue.head,
        cue.accidental,
        cue.accidental_bracket,
        cue.accidental_x,
        cue.parens.as_ref(),
        voice,
        bracket_padding,
        Strokes::from_style(style),
    );
    let mut x = 0;
    for (chord, chord_voice) in segment_chords {
        let shape = chord_shape(chord, *chord_voice, style, bracket_padding);
        if let Some(distance) = min_horizontal_distance(&shape, &local, false, style) {
            x = x.max(distance.max(0));
        }
    }
    cue.x = x;
}

/// Draws the cue note relative to its parent chord at `chord_x` on the staff
/// whose top line is `staff_y` (`TLayout::layoutOrnamentCueNote` and
/// `TDraw::draw` of its elements).
pub(crate) fn place(
    out: &mut DisplayList,
    cue: &TrillCueAtom,
    chord_x: i32,
    staff_y: i32,
    staff_mag: i32,
    bracket_padding: i32,
    strokes: Strokes,
) {
    let own = CUE_MAG;
    let x = chord_x + staff_len(cue.x, staff_mag);
    let y_line = staff_y + cue.line * HALF_SP;
    push_path(out, ItemKind::Notehead, cue.head, x, y_line, own);
    if let (Some(name), Some(acc_x)) = (cue.accidental, cue.accidental_x) {
        let layout = accidental_glyph::layout(name, cue.accidental_bracket, bracket_padding);
        for placed in &layout.glyphs {
            let offset = acc_x + scaled(placed.x, own);
            push_glyph(
                out,
                ItemKind::Accidental,
                placed.name,
                x + staff_len(offset, staff_mag),
                y_line,
                own,
            );
        }
    }
    let head_w = glyph_box(cue.head).right - glyph_box(cue.head).left;
    let thickness = scaled(strokes.ledger_width, own);
    for ledger in ledger_lines(cue.line) {
        let left = -scaled(strokes.ledger_extension, own);
        let width = scaled(head_w + 2 * strokes.ledger_extension, own);
        out.push(DisplayItem::rect(
            ItemKind::LedgerLine,
            x + staff_len(left, staff_mag),
            staff_y + ledger * HALF_SP - thickness / 2,
            width,
            thickness,
        ));
    }
    if let Some(parens) = &cue.parens {
        let top_y = staff_y + cue.line * HALF_SP + parens.start_dy;
        for (dir, pos) in [(-1, parens.left_x), (1, parens.right_x)] {
            let local = paren_curve_points(dir, 0, 0, parens.height, parens.mid, parens.shoulder);
            let dx = x + staff_len(pos, staff_mag);
            let path = CurvePath {
                start: (dx, top_y + local.start.1),
                end: (dx, top_y + local.end.1),
                c1: (dx + staff_len(local.c1.0, staff_mag), top_y + local.c1.1),
                c2: (dx + staff_len(local.c2.0, staff_mag), top_y + local.c2.1),
                back1: (
                    dx + staff_len(local.back1.0, staff_mag),
                    top_y + local.back1.1,
                ),
                back2: (
                    dx + staff_len(local.back2.0, staff_mag),
                    top_y + local.back2.1,
                ),
                stroke: crate::parenthesis::contour_width(own),
            };
            out.push(DisplayItem::curve(ItemKind::Parenthesis, path));
        }
    }
}

fn staff_len(value: i32, mag: i32) -> i32 {
    value * mag / 1024
}
