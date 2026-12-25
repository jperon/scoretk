// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/parenthesislayout.cpp`
// (`ParenthesisLayout::layoutChordParentheses`, `layoutParentheses`,
// `setChordValues`, `createPathAndShape`, `getParentShape`, `getNoteShape`),
// `src/engraving/rendering/score/chordlayout.cpp` (`ChordLayout::fillShape`,
// `updateLedgerLines`), `src/engraving/rendering/score/horizontalspacing.cpp`
// (`HorizontalSpacing::minHorizontalDistance`, `computePadding`,
// `computeKerning`), `src/engraving/rendering/paddingtable.cpp` and
// `src/engraving/dom/chord.cpp` (`NoteParenthesisInfo`) of MuseScore Studio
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

//! Parentheses around noteheads: the shared parenthesis geometry and padding
//! of the small trill cue note and of ordinary chord notes
//! (`ParenthesisLayout`).
//!
//! Lengths are fixed-point 1/1024 staff spaces in the unscaled staff frame.

use alloc::vec::Vec;

use scoretk_core::model::StyleSettings;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::accidental_glyph;
use crate::accidentals::{glyph_box, Rect};
use crate::atoms::{ChordAtom, NoteAtom};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::grace::{intrinsic_mag, ledger_lines, scaled};
use crate::strokes::Strokes;
use crate::style::{ACCIDENTAL_DISTANCE, HALF_SP, SP};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    Note,
    NoteDot,
    Accidental,
    Ledger,
    Stem,
    Hook,
    Parenthesis,
    Rest,
    BarLine,
    Clef,
    KeySig,
    TimeSig,
    ChordLine,
    Breath,
    Arpeggio,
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
pub(crate) fn midpoint_thickness(height: i32, mag: i32, style: &StyleSettings) -> i32 {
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
pub(crate) fn shoulder_width(height: i32, mag: i32, style: &StyleSettings) -> i32 {
    const DPM: f64 = 1200.0 / 25.4;
    let sp_page = style.spatium_mm * DPM;
    let height_page = f64::from(height) * sp_page / f64::from(SP);
    let mag_ratio = f64::from(mag) / 1024.0;
    let formula_page = 0.2 * pow_f64(height_page, 0.95) * pow_f64(mag_ratio, 0.1);
    let formula = round_i32(formula_page * f64::from(SP) / sp_page);
    let min_shoulder = scaled(SP / 4, mag);
    formula.max(min_shoulder)
}

pub(crate) fn scaled_rect(rect: Rect, mag: i32) -> Rect {
    rect.scaled(mag)
}

/// `ChordLayout::updateLedgerLines` (`chordlayout.cpp:1318-1360`) and
/// `ChordLayout::fillShape` (`chordlayout.cpp:3437-3439`), for a note with
/// head `head`, at chord x `x`, on staff line `line`.
pub(crate) fn push_ledgers(
    out: &mut Vec<Shape>,
    head: &str,
    x: i32,
    line: i32,
    mag: i32,
    voice: u8,
    strokes: Strokes,
) {
    let head_w = glyph_box(head).right - glyph_box(head).left;
    let ext = strokes.ledger_extension;
    let thickness = scaled(strokes.ledger_width, mag);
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
    style: &StyleSettings,
    bracket_padding: i32,
) -> Vec<Shape> {
    chord_geometry(chord, voice, style, bracket_padding, false, true)
}

/// `ParenthesisLayout::getParentShape` (`parenthesislayout.cpp:546-562`):
/// the chord shape without stems, hooks, arpeggios, chord brackets or
/// parentheses, with the notes, their dots, accidentals and ledger lines.
fn parent_shape(
    chord: &ChordAtom,
    voice: u8,
    style: &StyleSettings,
    bracket_padding: i32,
) -> Vec<Shape> {
    chord_geometry(chord, voice, style, bracket_padding, true, false)
}

/// `ChordLayout::fillShape` reduced to the parts the parenthesis layout
/// compares: noteheads (and their dots, accidentals and ledger lines when
/// `include_dots` is set) and, for the trill cue spacing, the stem.
fn chord_geometry(
    chord: &ChordAtom,
    voice: u8,
    style: &StyleSettings,
    bracket_padding: i32,
    include_dots: bool,
    include_stem: bool,
) -> Vec<Shape> {
    let mut out = Vec::new();
    let mag = intrinsic_mag(chord);
    let strokes = Strokes::from_style(style);
    let shifts = crate::seconds::head_shifts(&chord.notes, chord.stem_up, mag, strokes);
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
    let dot_origin = if include_dots && chord.dots > 0 && !chord.shared_head {
        chord
            .notes
            .iter()
            .zip(&shifts)
            .filter_map(|(note, &shift)| {
                let head = glyph(note.head)?;
                let body = units_to_fixed(head.bbox[2] + head.bbox[0]);
                Some(origin(note, shift) + scaled(body, mag))
            })
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    for (note, &shift) in chord.notes.iter().zip(&shifts) {
        let x = origin(note, shift);
        let y = note.line * HALF_SP;
        if !note.hidden || include_dots {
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
        if include_dots && chord.dots > 0 && !chord.shared_head && !note.hidden {
            let dot_note = (style.dot_note_distance_sp * f64::from(SP)) as i32;
            let dot_dot = (style.dot_dot_distance_sp * f64::from(SP)) as i32;
            for dot_index in 0..usize::from(chord.dots) {
                let dx = dot_origin + scaled(dot_note + dot_index as i32 * dot_dot, mag);
                let dy = (note.line + note.dot_offset) * HALF_SP;
                out.push(Shape {
                    kind: ShapeKind::NoteDot,
                    rect: scaled_rect(glyph_box("augmentationDot"), mag).moved(dx, dy),
                    mag,
                    voice,
                });
            }
        }
        push_ledgers(&mut out, note.head, x, note.line, mag, voice, strokes);
    }
    if !include_stem || chord.notes.is_empty() || !crate::atoms::has_stem(chord.duration) {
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
        crate::grace::stem_left(0, head_w, up, mag, strokes)
    } else {
        -head_left + scaled(strokes.stem_left(anchor_x, up), mag)
    };
    let anchor_y = if mag < 1024 {
        crate::layout::small_stem_anchor_offset(head_name, up, mag)
    } else {
        scaled(crate::layout::stem_anchor_offset(head_name, up), mag)
    };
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
            right: stem_x + scaled(strokes.stem_width, mag),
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
pub(crate) fn parenthesis_shape(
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

/// Pen width of the contour of a notehead parenthesis: `endPointThickness`
/// 0.05 sp (`ParenthesisLayout::setChordValues`, `parenthesislayout.cpp:475`)
/// times the intrinsic magnitude (`tdraw.cpp:2459`).
pub(crate) fn contour_width(mag: i32) -> i32 {
    scaled(SP / 20, mag)
}

pub(crate) fn paren_curve_points(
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
        stroke: 0,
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
        // `computeInternalParenthesisPadding` (`parenthesislayout.cpp:204-267`).
        ShapeKind::NoteDot => 15 * SP / 100,
        ShapeKind::Parenthesis => SP,
        _ => SP / 10,
    }
}

pub(crate) fn external_paren_padding(
    kind1: ShapeKind,
    kind2: ShapeKind,
    style: &StyleSettings,
) -> i32 {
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
            // `m_parenAfter` has no HOOK/NOTEDOT/CHORDLINE entry: default 0.1 sp.
            ShapeKind::Hook
            | ShapeKind::NoteDot
            | ShapeKind::ChordLine
            | ShapeKind::Breath
            | ShapeKind::Arpeggio => SP / 10,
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
            ShapeKind::Stem | ShapeKind::Hook => 35 * SP / 100,
            ShapeKind::Rest => 45 * SP / 100,
            // `m_parenBefore[NOTEDOT]` = 0.35 sp (`paddingtable.cpp:327`).
            ShapeKind::NoteDot => 35 * SP / 100,
            ShapeKind::ChordLine | ShapeKind::Breath | ShapeKind::Arpeggio => SP / 10,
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
    let ledger_len = Strokes::from_style(style).ledger_extension;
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
    matches!(
        kind,
        ShapeKind::Note
            | ShapeKind::NoteDot
            | ShapeKind::Stem
            | ShapeKind::Rest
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
        ShapeKind::BarLine => Kern::NonKerning,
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

/// One laid-out pair of notehead parentheses, relative to its chord origin
/// (x) and the top staff line (y).
///
/// `ParenthesisLayout::layoutChordParentheses` (`parenthesislayout.cpp:65-87`)
/// creates one pair per `NoteParenthesisInfo`; reading MuseScore's
/// `<Symbol>noteheadParenthesisLeft/Right</Symbol>` puts each note in its own
/// group (`Note::setParenthesesMode`, `edit/editchord.cpp:37-56,
/// 187-224`), so two adjacent parenthesized notes draw two pairs. The
/// 4.6+ `<NoteParenGroup>` grouping is not carried by the pivot model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteParen {
    /// Index of the parenthesized note in `ChordAtom::notes`.
    pub note: usize,
    /// Left/right parenthesis origin relative to the chord's ink-left x.
    pub left_x: i32,
    pub right_x: i32,
    /// `startY` from `setChordValues` (`parenthesislayout.cpp:443-475`).
    pub start_y: i32,
    pub height: i32,
    pub mid: i32,
    pub shoulder: i32,
    pub mag: i32,
    /// Spacing shape boxes, relative to the chord origin and staff top.
    pub left_rects: Vec<Rect>,
    pub right_rects: Vec<Rect>,
}

fn shapes_bbox(shapes: &[Shape]) -> Option<Rect> {
    let mut iter = shapes.iter();
    let first = iter.next()?.rect;
    let mut bbox = first;
    for shape in iter {
        let r = shape.rect;
        bbox.left = bbox.left.min(r.left);
        bbox.top = bbox.top.min(r.top);
        bbox.right = bbox.right.max(r.right);
        bbox.bottom = bbox.bottom.max(r.bottom);
    }
    Some(bbox)
}

fn translate_shapes(shapes: &[Shape], dx: i32, dy: i32) -> Vec<Shape> {
    shapes
        .iter()
        .map(|shape| Shape {
            rect: shape.rect.moved(dx, dy),
            ..shape.clone()
        })
        .collect()
}

/// Lays out the parentheses of every visible parenthesized note of `chord`
/// (`ParenthesisLayout::layoutChordParentheses`, `parenthesislayout.cpp:
/// 65-87`, and `layoutParentheses`, `:89-172`).
pub(crate) fn layout_chord_parentheses(
    chord: &ChordAtom,
    voice: u8,
    style: &StyleSettings,
    bracket_padding: i32,
) -> Vec<NoteParen> {
    if !chord
        .notes
        .iter()
        .any(|note| note.parentheses && !note.hidden)
    {
        return Vec::new();
    }
    let parent = parent_shape(chord, voice, style, bracket_padding);
    let Some(parent_bbox) = shapes_bbox(&parent) else {
        return Vec::new();
    };
    let mag = intrinsic_mag(chord);
    let strokes = Strokes::from_style(style);
    let shifts = crate::seconds::head_shifts(&chord.notes, chord.stem_up, mag, strokes);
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
    let mut out = Vec::new();
    for (index, (note, &shift)) in chord.notes.iter().zip(&shifts).enumerate() {
        if !note.parentheses || note.hidden {
            continue;
        }
        // `setChordValues` (`parenthesislayout.cpp:443-475`): the height and
        // start use `getNoteShape` (`:564-572`), which drops the accidental,
        // dots, bend and parentheses of the note and keeps its head bbox.
        let head_x = origin(note, shift);
        let y = note.line * HALF_SP;
        let head_box = scaled_rect(glyph_box(note.head), mag).moved(head_x, y);
        let start_y = head_box.top - scaled(SP / 4, mag);
        let height = (head_box.bottom - head_box.top) + scaled(SP / 2, mag);
        let mid = midpoint_thickness(height, mag, style);
        let shoulder = shoulder_width(height, mag, style);

        let left_local = parenthesis_shape(-1, 0, start_y, height, mid, shoulder, mag, voice);
        let left_padding = min_horizontal_distance(&left_local, &parent, true, style).unwrap_or(0);
        let mut left_x = -left_padding;
        let mut with_left = parent.clone();
        with_left.extend(translate_shapes(&left_local, left_x, 0));

        let right_local = parenthesis_shape(1, 0, start_y, height, mid, shoulder, mag, voice);
        let right_padding =
            min_horizontal_distance(&with_left, &right_local, true, style).unwrap_or(0);
        let mut right_x = right_padding;

        // Recentring (`parenthesislayout.cpp:142-170`): when the parent is
        // narrower than the `parenthesis → parenthesis` internal padding, move
        // both parentheses so the item sits in the middle.
        let item_left_x = parent_bbox.left;
        let item_width = parent_bbox.right - item_left_x;
        let item_right_x = item_left_x + item_width;
        let mag_ratio = f64::from(mag) / 1024.0;
        let paren_padding = f64::from(SP) * mag_ratio * mag_ratio;
        if f64::from(item_width) < paren_padding {
            let left_bbox = shapes_bbox(&left_local).unwrap_or(Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            });
            let right_bbox = shapes_bbox(&right_local).unwrap_or(Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            });
            let left_paren_x = f64::from(left_x) + f64::from(left_bbox.left) + f64::from(mid);
            let right_paren_x = f64::from(right_x)
                + f64::from(right_bbox.left)
                + f64::from(right_bbox.right - right_bbox.left)
                - f64::from(mid);
            let left_paren_to_item = f64::from(item_left_x) - left_paren_x;
            let item_to_right_paren = right_paren_x - f64::from(item_right_x);
            let paren_to_item_dist = (left_paren_to_item + item_to_right_paren) / 2.0;
            left_x -= round_i32(paren_to_item_dist - left_paren_to_item);
            right_x -= round_i32(item_to_right_paren - paren_to_item_dist);
        }

        let left_shape = parenthesis_shape(-1, left_x, start_y, height, mid, shoulder, mag, voice);
        let right_shape = parenthesis_shape(1, right_x, start_y, height, mid, shoulder, mag, voice);
        out.push(NoteParen {
            note: index,
            left_x,
            right_x,
            start_y,
            height,
            mid,
            shoulder,
            mag,
            left_rects: left_shape.into_iter().map(|s| s.rect).collect(),
            right_rects: right_shape.into_iter().map(|s| s.rect).collect(),
        });
    }
    out
}

/// Left-side boxes of the notehead parentheses of `chord`, relative to the
/// segment origin (`offset` = chord x from the segment x).
pub(crate) fn left_rects(chord: &ChordAtom, offset: i32) -> Vec<Rect> {
    chord
        .note_parens
        .iter()
        .flat_map(|paren| {
            paren
                .left_rects
                .iter()
                .map(move |rect| rect.moved(offset, 0))
        })
        .collect()
}

/// Right-side boxes of the notehead parentheses of `chord`, relative to the
/// segment origin (`offset` = chord x from the segment x).
pub(crate) fn right_rects(chord: &ChordAtom, offset: i32) -> Vec<Rect> {
    chord
        .note_parens
        .iter()
        .flat_map(|paren| {
            paren
                .right_rects
                .iter()
                .map(move |rect| rect.moved(offset, 0))
        })
        .collect()
}

/// Draws the notehead parentheses of `chord` at the chord's ink-left x.
pub(crate) fn place_note_parentheses(
    out: &mut DisplayList,
    chord: &ChordAtom,
    chord_x: i32,
    staff_y: i32,
    staff_mag: i32,
) {
    for paren in &chord.note_parens {
        let top_y = staff_y + paren.start_y;
        for (dir, pos) in [(-1, paren.left_x), (1, paren.right_x)] {
            let local = paren_curve_points(dir, 0, 0, paren.height, paren.mid, paren.shoulder);
            let dx = chord_x + staff_len(pos, staff_mag);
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
                stroke: contour_width(intrinsic_mag(chord)),
            };
            out.push(DisplayItem::curve(ItemKind::Parenthesis, path));
        }
    }
}

fn staff_len(value: i32, mag: i32) -> i32 {
    value * mag / 1024
}
