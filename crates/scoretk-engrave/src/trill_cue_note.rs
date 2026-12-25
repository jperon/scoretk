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
use crate::grace::{intrinsic_mag, ledger_lines, push_glyph, push_path, scaled};
use crate::header_layout::HeaderStyle;
use crate::style::{ACCIDENTAL_DISTANCE, HALF_SP, LEDGER_EXTENSION, LEDGER_WIDTH, SP, STEM_WIDTH};

/// `smallNoteMag` (`styledef.cpp:472`), in 1/1024: the cue chord is small
/// (`Ornament::updateCueNote`, `dom/ornament.cpp:416`). Rounded like
/// `graceNoteMag` (`grace.rs::GRACE_MAG`).
const CUE_MAG: i32 = 717;

/// The kind of an element of a chord shape, as the padding table sees it
/// (`paddingtable.cpp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    Note,
    Accidental,
    Ledger,
    Stem,
    Parenthesis,
    Rest,
    BarLine,
    Clef,
    KeySig,
    TimeSig,
}

/// One rectangle of a chord shape, relative to its chord origin (x) and the
/// top staff line (y).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub kind: ShapeKind,
    pub rect: Rect,
    pub mag: i32,
    pub voice: u8,
}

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

fn abs_f64(x: f64) -> f64 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

fn floor_f64(x: f64) -> f64 {
    let t = x as i64 as f64;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

fn ln_f64(x: f64) -> f64 {
    let mut value = x;
    let mut exponent = 0i32;
    while value >= 2.0 {
        value *= 0.5;
        exponent += 1;
    }
    while value < 1.0 {
        value *= 2.0;
        exponent -= 1;
    }
    let z = (value - 1.0) / (value + 1.0);
    let z2 = z * z;
    let mut term = z;
    let mut sum = z;
    for divisor in [3.0f64, 5.0, 7.0, 9.0, 11.0] {
        term *= z2;
        sum += term / divisor;
    }
    2.0 * sum + f64::from(exponent) * core::f64::consts::LN_2
}

fn exp_f64(x: f64) -> f64 {
    let n = floor_f64(x / core::f64::consts::LN_2) as i32;
    let r = x - f64::from(n) * core::f64::consts::LN_2;
    let mut result = 1.0;
    let mut term = 1.0;
    for divisor in 1..=14 {
        term *= r / f64::from(divisor);
        result += term;
    }
    let mut scale = 1.0f64;
    let mut count = n;
    while count > 0 {
        scale *= 2.0;
        count -= 1;
    }
    while count < 0 {
        scale *= 0.5;
        count += 1;
    }
    result * scale
}

fn pow_f64(base: f64, exponent: f64) -> f64 {
    if base <= 0.0 {
        return 0.0;
    }
    exp_f64(exponent * ln_f64(base))
}

fn round_i32(value: f64) -> i32 {
    (value + if value < 0.0 { -0.5 } else { 0.5 }) as i32
}

/// `ParenthesisLayout::setChordValues` (`parenthesislayout.cpp:443-475`):
/// `midPointThickness` in fixed 1/1024 sp, evaluated in MuseScore's 1200 dpi
/// page units so the exponents keep their scale.
fn midpoint_thickness(height: i32, mag: i32, style: &StyleSettings) -> i32 {
    const DPM: f64 = 1200.0 / 25.4;
    let sp_page = style.spatium_mm * DPM;
    let sp0_page = 1.75 * DPM; // `styledef.cpp:752`
    let height_page = f64::from(height) * sp_page / f64::from(SP);
    let mag_ratio = f64::from(mag) / 1024.0;
    let partial = pow_f64(height_page, 0.33) * pow_f64(sp_page / sp0_page, 0.67) * mag_ratio;
    let max_mid = 0.2 * sp_page; // `maxMidPointThicknessSpRatio * spatium`
    let capped = if partial < max_mid { partial } else { max_mid };
    round_i32((if capped > 0.0 { capped } else { 0.0 }) * f64::from(SP) / sp_page)
}

/// `ParenthesisLayout::createPathAndShape` (`parenthesislayout.cpp:286-290`):
/// shoulder width in fixed 1/1024 sp.
fn shoulder_width(height: i32, mag: i32, style: &StyleSettings) -> i32 {
    const DPM: f64 = 1200.0 / 25.4;
    let sp_page = style.spatium_mm * DPM;
    let height_page = f64::from(height) * sp_page / f64::from(SP);
    let mag_ratio = f64::from(mag) / 1024.0;
    let formula_page = 0.2 * pow_f64(height_page, 0.95) * pow_f64(mag_ratio, 0.1);
    let formula = round_i32(formula_page * f64::from(SP) / sp_page);
    let min_shoulder = scaled(SP / 4, mag);
    formula.max(min_shoulder)
}

fn scaled_rect(rect: Rect, mag: i32) -> Rect {
    rect.scaled(mag)
}

/// `ChordLayout::updateLedgerLines` (`chordlayout.cpp:1318-1360`) and
/// `ChordLayout::fillShape` (`chordlayout.cpp:3437-3439`), for a note with
/// head `head`, at chord x `x`, on staff line `line`.
fn push_ledgers(out: &mut Vec<Shape>, head: &str, x: i32, line: i32, mag: i32, voice: u8) {
    let head_w = glyph_box(head).right - glyph_box(head).left;
    let ext = LEDGER_EXTENSION;
    let thickness = scaled(LEDGER_WIDTH, mag);
    for ledger in ledger_lines(line) {
        let left = x - scaled(ext, mag);
        let width = scaled(head_w + 2 * ext, mag);
        let y = ledger * HALF_SP;
        out.push(Shape {
            kind: ShapeKind::Ledger,
            rect: Rect {
                left,
                top: y - thickness / 2,
                right: left + width,
                bottom: y + thickness / 2,
            },
            mag,
            voice,
        });
    }
}

/// `ChordLayout::fillShape(const Chord*)` (`chordlayout.cpp:3352-3469`) for
/// the parent chord and for spacing against the next segment. Noteheads are
/// their full bbox (`TLayout::layoutNote`, `Note::shape()` in `fillNoteShape`),
/// accidentals their cutout shape (`TLayout::layoutAccidental`).
pub(crate) fn chord_shape(
    chord: &ChordAtom,
    voice: u8,
    _style: &StyleSettings,
    bracket_padding: i32,
) -> Vec<Shape> {
    let mut out = Vec::new();
    let mag = intrinsic_mag(chord);
    let shifts = crate::seconds::head_shifts(&chord.notes, chord.stem_up, mag);
    let left_bearing =
        |name: &str| glyph(name).map_or(0, |g| scaled(units_to_fixed(g.bbox[0]), mag));
    let in_place = if chord.stem_up {
        chord.notes.last()
    } else {
        chord.notes.first()
    };
    let reference_left = in_place.map_or(0, |note| left_bearing(note.head));
    let origin = |note: &NoteAtom, shift: i32| {
        if shift == 0 {
            -left_bearing(note.head)
        } else {
            -reference_left + shift
        }
    };
    for (note, &shift) in chord.notes.iter().zip(&shifts) {
        let x = origin(note, shift);
        let y = note.line * HALF_SP;
        if !note.hidden {
            let head_box = glyph_box(note.head);
            out.push(Shape {
                kind: ShapeKind::Note,
                rect: scaled_rect(head_box, mag).moved(x, y),
                mag,
                voice,
            });
        }
        if let Some(name) = note.accidental {
            let layout = accidental_glyph::layout(name, note.accidental_bracket, bracket_padding);
            let fallback = x
                - scaled(layout.bbox.right - layout.bbox.left, mag)
                - scaled(ACCIDENTAL_DISTANCE, mag);
            let acc_x = note.accidental_x.unwrap_or(fallback);
            for rect in &layout.shape {
                out.push(Shape {
                    kind: ShapeKind::Accidental,
                    rect: scaled_rect(*rect, mag).moved(acc_x, y),
                    mag,
                    voice,
                });
            }
        }
        push_ledgers(&mut out, note.head, x, note.line, mag, voice);
    }
    if chord.notes.is_empty() || !crate::atoms::has_stem(chord.duration) {
        return out;
    }
    let up = chord.stem_up;
    let top = chord.notes.iter().map(|n| n.line).min().unwrap_or(4);
    let bottom = chord.notes.iter().map(|n| n.line).max().unwrap_or(4);
    let anchor = if up {
        chord.notes.first()
    } else {
        chord.notes.last()
    };
    let Some(anchor) = anchor else {
        return out;
    };
    let head_name = anchor.head;
    let head_left = glyph(head_name).map_or(0, |g| scaled(units_to_fixed(g.bbox[0]), mag));
    let anchor_x = crate::layout::stem_anchor_x(head_name, up);
    let stem_x = if chord.grace {
        // `place_chord`: grace stems sit on `stem_left` (`grace.rs`).
        let head_w = glyph_box(head_name).right - glyph_box(head_name).left;
        crate::grace::stem_left(0, head_w, up, mag)
    } else {
        -head_left + scaled(anchor_x - STEM_WIDTH / 2, mag)
    };
    let anchor_y = scaled(crate::layout::stem_anchor_offset(head_name, up), mag);
    let y_anchor = (if up { bottom } else { top }) * HALF_SP;
    let (first_y, second_y) = if up {
        (y_anchor - chord.stem_len, y_anchor + anchor_y)
    } else {
        (y_anchor + anchor_y, y_anchor + chord.stem_len)
    };
    let (top_y, bottom_y) = if first_y < second_y {
        (first_y, second_y)
    } else {
        (second_y, first_y)
    };
    out.push(Shape {
        kind: ShapeKind::Stem,
        rect: Rect {
            left: stem_x,
            top: top_y,
            right: stem_x + scaled(STEM_WIDTH, mag),
            bottom: bottom_y,
        },
        mag,
        voice,
    });
    out
}

/// One parenthesis shape from `ParenthesisLayout::createPathAndShape`
/// (`parenthesislayout.cpp:313-334`), for direction `-1` (left) or `+1`
/// (right), at a given origin x, top y, height, mid thickness and shoulder.
#[allow(clippy::too_many_arguments)] // parenthesis origin, geometry and magnitude
fn parenthesis_shape(
    dir: i32,
    pos_x: i32,
    top_y: i32,
    height: i32,
    mid: i32,
    shoulder: i32,
    mag: i32,
    voice: u8,
) -> Vec<Shape> {
    let height_in_sp = height as f64 / f64::from(SP);
    let mut nb = round_i32(2.0 * height_in_sp);
    nb = nb.clamp(3, 10);
    let mid_thickness = mid.min(SP / 5);
    let mut out = Vec::new();
    let mut start_point = (0i32, 0i32);
    let approx_center = 2 * mid_thickness;
    for i in 1..=nb {
        let angle = core::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(nb);
        let s = crate::rehearsal_mark::sin_cos(angle).0;
        let percent = s * s;
        let r = 1.0 - percent;
        let x = 3.0 * percent * r * f64::from(dir * shoulder);
        let y = 3.0 * percent * r * r * 0.2 * f64::from(height)
            + 3.0 * percent * percent * r * 0.8 * f64::from(height)
            + percent * percent * percent * f64::from(height);
        let point = (round_i32(x), round_i32(y));
        let abs_a = (pos_x + start_point.0, top_y + start_point.1);
        let abs_b = (pos_x + point.0, top_y + point.1);
        let mut left = abs_a.0.min(abs_b.0);
        let mut right = abs_a.0.max(abs_b.0);
        let top = abs_a.1.min(abs_b.1);
        let bottom = abs_a.1.max(abs_b.1);
        let distance = abs_f64(0.5 - percent);
        let approx = round_i32((1.0 - 2.0 * distance) * f64::from(approx_center));
        if right - left < approx {
            let adjust = (approx - (right - left)) / 2;
            left -= adjust;
            right += adjust;
        }
        out.push(Shape {
            kind: ShapeKind::Parenthesis,
            rect: Rect {
                left,
                top,
                right,
                bottom,
            },
            mag,
            voice,
        });
        start_point = point;
    }
    out
}

fn paren_curve_points(
    dir: i32,
    pos_x: i32,
    top_y: i32,
    height: i32,
    mid: i32,
    shoulder: i32,
) -> CurvePath {
    let shoulder_for = dir * shoulder + mid * dir;
    let shoulder_back = dir * shoulder - mid * dir;
    let shoulder_y = height * 2 / 10; // 0.2 * height
    CurvePath {
        start: (pos_x, top_y),
        end: (pos_x, top_y + height),
        c1: (pos_x + shoulder_for, top_y + shoulder_y),
        c2: (pos_x + shoulder_for, top_y + height - shoulder_y),
        back1: (pos_x + shoulder_back, top_y + shoulder_y),
        back2: (pos_x + shoulder_back, top_y + height - shoulder_y),
    }
}

fn internal_paren_padding(kind1: ShapeKind, kind2: ShapeKind) -> i32 {
    let other = if kind1 == ShapeKind::Parenthesis {
        kind2
    } else {
        kind1
    };
    match other {
        ShapeKind::Note | ShapeKind::Accidental | ShapeKind::Stem | ShapeKind::Ledger => {
            3 * SP / 10
        }
        ShapeKind::Parenthesis => SP,
        _ => SP / 10,
    }
}

fn external_paren_padding(kind1: ShapeKind, kind2: ShapeKind, style: &StyleSettings) -> i32 {
    let acc_note = (style.accidental_note_distance_sp * f64::from(SP)) as i32;
    let min_note = (style.min_note_distance_sp * f64::from(SP)) as i32;
    let bar_acc = (style.bar_accidental_distance_sp * f64::from(SP)) as i32;
    let note_bar = (style.note_bar_distance_sp * f64::from(SP)) as i32;
    let paren_first = kind1 == ShapeKind::Parenthesis;
    let other = if paren_first { kind2 } else { kind1 };
    if paren_first {
        // `NoteParenPaddingTable::m_parenAfter` (`paddingtable.cpp:327-343`).
        match other {
            ShapeKind::Accidental => acc_note.max(35 * SP / 100),
            ShapeKind::BarLine => note_bar,
            ShapeKind::Clef => 8 * SP / 10,
            ShapeKind::KeySig | ShapeKind::TimeSig => 75 * SP / 100,
            ShapeKind::Ledger => 35 * SP / 100,
            ShapeKind::Note => acc_note.max(35 * SP / 100),
            ShapeKind::Stem | ShapeKind::Rest => min_note,
            ShapeKind::Parenthesis => min_note / 2,
        }
    } else {
        // `m_parenBefore` (`paddingtable.cpp:319-326`).
        match other {
            ShapeKind::Accidental => SP / 10,
            ShapeKind::BarLine => bar_acc,
            ShapeKind::Clef => 6 * SP / 10,
            ShapeKind::KeySig => 16 * SP / 10,
            ShapeKind::Ledger => acc_note,
            ShapeKind::Note => 35 * SP / 100,
            ShapeKind::Stem => 35 * SP / 100,
            ShapeKind::Rest => 45 * SP / 100,
            ShapeKind::Parenthesis => min_note / 2,
            ShapeKind::TimeSig => 8 * SP / 10,
        }
    }
}

fn padding(
    kind1: ShapeKind,
    kind2: ShapeKind,
    mag1: i32,
    mag2: i32,
    same_chord: bool,
    style: &StyleSettings,
) -> i32 {
    use ShapeKind::*;
    let acc_note = (style.accidental_note_distance_sp * f64::from(SP)) as i32;
    let min_note = (style.min_note_distance_sp * f64::from(SP)) as i32;
    let note_bar = (style.note_bar_distance_sp * f64::from(SP)) as i32;
    let ledger_len = LEDGER_EXTENSION;
    let base = if matches!(kind1, Parenthesis) || matches!(kind2, Parenthesis) {
        if same_chord {
            internal_paren_padding(kind1, kind2)
        } else {
            external_paren_padding(kind1, kind2, style)
        }
    } else {
        let note_acc = acc_note.max(35 * SP / 100);
        let note_bar_ledger = (note_bar - ledger_len).max(SP / 4);
        let note_clef = 8 * SP / 10;
        let ledger_clef = (note_clef - ledger_len / 2).max(SP / 4);
        let note_keysig = 75 * SP / 100;
        let ledger_keysig = (note_keysig - ledger_len / 2).max(SP / 4);
        match (kind1, kind2) {
            (Note, Note) => SP / 10,
            (Note, Stem) | (Stem, Note) => min_note,
            (Note, Accidental) | (Accidental, Note) => note_acc,
            (Note, Ledger) | (Ledger, Note) => 35 * SP / 100,
            (Note, Rest) | (Rest, Note) => SP / 2,
            (Note, BarLine) => note_bar,
            (Stem, BarLine) => note_bar,
            (Ledger, BarLine) => note_bar_ledger,
            (Note, Clef) => note_clef,
            (Stem, Clef) => note_clef,
            (Ledger, Clef) => ledger_clef,
            (Rest, Clef) => note_clef,
            (Note, KeySig) => note_keysig,
            (Stem, KeySig) => note_keysig,
            (Ledger, KeySig) => ledger_keysig,
            (Rest, KeySig) => 15 * SP / 10,
            (Note, TimeSig) => note_keysig,
            (Stem, TimeSig) => note_keysig,
            (Ledger, TimeSig) => ledger_keysig,
            (Rest, TimeSig) => 15 * SP / 10,
            (Ledger, Ledger) => SP / 4,
            (Ledger, Accidental) => acc_note.max(note_acc - ledger_len / 2),
            (Accidental, Ledger) => 18 * SP / 100,
            (Accidental, Accidental) => SP / 10,
            (Accidental, Stem) => note_acc,
            (Stem, Accidental) => 35 * SP / 100,
            (Stem, Stem) => 85 * SP / 100,
            (Stem, Ledger) | (Ledger, Stem) => 35 * SP / 100,
            (Rest, Accidental) => 45 * SP / 100,
            (Rest, Stem) => min_note,
            (Stem, Rest) => SP / 2,
            _ => SP / 10,
        }
    };
    let averaged = (i64::from(mag1) + i64::from(mag2)) / 2;
    let scaled_pad = (i64::from(base) * averaged / 1024) as i32;
    scaled_pad.max(SP / 10)
}

fn limited(kind: ShapeKind) -> bool {
    matches!(kind, ShapeKind::Note | ShapeKind::Stem | ShapeKind::Rest)
}

fn never_kernable(kind: ShapeKind) -> bool {
    matches!(
        kind,
        ShapeKind::BarLine | ShapeKind::KeySig | ShapeKind::TimeSig
    )
}

fn always_kernable(kind: ShapeKind) -> bool {
    kind == ShapeKind::Parenthesis
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kern {
    Kerning,
    NonKerning,
    UntilRightEdge,
}

fn kerning(kind1: ShapeKind, kind2: ShapeKind, same_voice: bool) -> Kern {
    if same_voice && limited(kind1) && limited(kind2) {
        return Kern::NonKerning;
    }
    if (never_kernable(kind1) || never_kernable(kind2))
        && !(always_kernable(kind1) || always_kernable(kind2))
    {
        return Kern::NonKerning;
    }
    match kind1 {
        ShapeKind::Note if kind2 == ShapeKind::Clef => Kern::UntilRightEdge,
        ShapeKind::Parenthesis if kind2 == ShapeKind::BarLine => Kern::NonKerning,
        _ => Kern::Kerning,
    }
}

fn vertical_clearance(kind1: ShapeKind, kind2: ShapeKind) -> i32 {
    if kind2 == ShapeKind::Accidental
        || kind1 == ShapeKind::Parenthesis
        || kind2 == ShapeKind::Parenthesis
    {
        SP / 10
    } else {
        SP / 5
    }
}

fn intersects(a1: i32, a2: i32, b1: i32, b2: i32, clearance: i32) -> bool {
    if a1 == a2 || b1 == b2 {
        return false;
    }
    a2 + clearance > b1 && a1 < b2 + clearance
}

/// `HorizontalSpacing::minHorizontalDistance` (`horizontalspacing.cpp:1216-
/// 1276`) with `computePadding`/`computeKerning`: the extra x wanted after
/// the first shape before the second shape's origin.
pub(crate) fn min_horizontal_distance(
    left: &[Shape],
    right: &[Shape],
    same_chord: bool,
    style: &StyleSettings,
) -> Option<i32> {
    let mut result: Option<i32> = None;
    let absolute_min = SP / 10;
    for r2 in right {
        if r2.rect.left == r2.rect.right && r2.rect.top == r2.rect.bottom {
            continue;
        }
        for r1 in left {
            if r1.rect.left == r1.rect.right && r1.rect.top == r1.rect.bottom {
                continue;
            }
            let clearance = vertical_clearance(r1.kind, r2.kind);
            let intersection = intersects(
                r1.rect.top,
                r1.rect.bottom,
                r2.rect.top,
                r2.rect.bottom,
                clearance,
            );
            let mut pad = padding(r1.kind, r2.kind, r1.mag, r2.mag, same_chord, style);
            pad = pad.max(absolute_min);
            let kern = kerning(r1.kind, r2.kind, r1.voice == r2.voice);
            let distance = match kern {
                Kern::NonKerning => Some(r1.rect.right - r2.rect.left + pad),
                Kern::UntilRightEdge if !intersection => Some(r1.rect.right - r2.rect.left),
                _ if intersection => Some(r1.rect.right - r2.rect.left + pad),
                _ => None,
            };
            if let Some(distance) = distance {
                result = Some(result.map_or(distance, |value: i32| value.max(distance)));
            }
        }
    }
    result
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
    push_ledgers(&mut out, head, 0, line, mag, voice);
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
            dot_offset: 0,
        };
        let chord = ChordAtom {
            duration: 2,
            dots: 0,
            grace: true,
            stem_up: true,
            stem_len: 0,
            notes: vec![note],
            shared_head: false,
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
    let thickness = scaled(LEDGER_WIDTH, own);
    for ledger in ledger_lines(cue.line) {
        let left = -scaled(LEDGER_EXTENSION, own);
        let width = scaled(head_w + 2 * LEDGER_EXTENSION, own);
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
            };
            out.push(DisplayItem::curve(ItemKind::Parenthesis, path));
        }
    }
}

fn staff_len(value: i32, mag: i32) -> i32 {
    value * mag / 1024
}
