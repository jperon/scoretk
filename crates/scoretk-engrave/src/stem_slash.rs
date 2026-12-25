// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/chordlayout.cpp:1262-1275, 2712,
// 3366-3397`, `rendering/score/tlayout.cpp:5214-5285`,
// `rendering/score/tdraw.cpp:2866-2872`, `dom/chord.cpp:294` et
// `style/styledef.cpp:216,240-242` de MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! The stem slash of an acciaccatura.
//!
//! `ChordLayout::layoutStem` (`chordlayout.cpp:1262-1275`) adds one
//! `StemSlash` to a chord whose `showStemSlash()` is true and that is not a
//! later chord of a beam; `TLayout::layoutStemSlash` (`tlayout.cpp:5214-5285`)
//! lays it out in three cases (hook, beam, neither) and `TDraw::draw(
//! const StemSlash*)` (`tdraw.cpp:2866-2872`) strokes it with a flat cap.
//! Only plain numbers are kept: no `EngravingItem` graph.

use core::f64::consts::PI;

use scoretk_core::model::StyleSettings;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{BeamAxis, PageSpec};
use crate::style::SP;

/// The style values `TLayout::layoutStemSlash` reads (`styledef.cpp:216,
/// 240-242`), already converted to the engraver's fixed-point lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    pub(crate) position: i32,
    pub(crate) angle_deg: f64,
    pub(crate) thickness: i32,
    pub(crate) straight_flags: bool,
}

impl Style {
    pub(crate) fn from_page(spec: &PageSpec) -> Self {
        Self {
            position: spec.stem_slash_position,
            angle_deg: spec.stem_slash_angle_deg,
            thickness: spec.stem_slash_thickness,
            straight_flags: spec.use_straight_note_flags,
        }
    }

    pub(crate) fn from_settings(style: &StyleSettings) -> Self {
        let fixed = |sp: f64| (sp * f64::from(SP)).round() as i32;
        Self {
            position: fixed(style.stem_slash_position_sp),
            angle_deg: style.stem_slash_angle_deg,
            thickness: fixed(style.stem_slash_thickness_sp),
            straight_flags: style.use_straight_note_flags,
        }
    }
}

/// What `TLayout::layoutStemSlash` reads from the stem, hook and beam.
pub(crate) struct Input {
    pub(crate) up: bool,
    /// `Chord::intrinsicMag()` in 1/1024 (717 for a grace chord).
    pub(crate) own_mag: i32,
    /// Staff magnitude in 1/1024 (`EngravingItem::mag()` of the staff).
    pub(crate) staff_mag: i32,
    /// Left edge of the stem, in final page x units.
    pub(crate) stem_x: i32,
    /// `Sid::stemWidth` of the score style, before any magnitude.
    pub(crate) stem_width: i32,
    /// Top and bottom of the stem rectangle, in emitted page y units
    /// (before `DisplayList::scale_staff_range`).
    pub(crate) stem_top: i32,
    pub(crate) stem_bottom: i32,
    /// Hook glyph name and origin when the chord has a hook
    /// (`Chord::hook()`, `hook->ldata()->bbox().translated(hook->pos())`).
    pub(crate) flag: Option<(&'static str, i32, i32)>,
    /// The chord belongs to a beam (`c->beam()`, `chordlayout.cpp:1269`).
    pub(crate) beamed: bool,
    /// `beam->startAnchor()` and `beam->endAnchor()` in final page
    /// coordinates; `None` keeps a zero beam angle.
    pub(crate) beam_axis: Option<BeamAxis>,
}

/// The centre line and stroke width of one slash, in the same coordinate
/// convention as [`Input`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) start: (i32, i32),
    pub(crate) end: (i32, i32),
    /// Stroke width in emitted units (before `scale_staff_range`).
    pub(crate) width: i32,
}

/// `TLayout::layoutStemSlash` (`tlayout.cpp:5214-5285`).
///
/// `own_mag` and `staff_mag` are the two factors of `c->mag()` (`Chord::mag`,
/// `chord.cpp:2073-2077`: staff magnification times intrinsic magnitude).
/// Horizontal offsets are final page x (the display list does not scale x by
/// the staff); y is emitted before `scale_staff_range`, so vertical offsets
/// carry only the intrinsic factor and the beam branch's x delta is converted
/// back through the staff factor.
pub(crate) fn line(input: &Input, style: &Style) -> Line {
    let own = f64::from(input.own_mag) / 1024.0;
    let staff = f64::from(input.staff_mag) / 1024.0;
    let mag = own * staff;
    let up_sign = if input.up { -1.0 } else { 1.0 };

    let head_width = glyph("noteheadBlack")
        .map(|g| f64::from(units_to_fixed(g.bbox[2] - g.bbox[0])))
        .unwrap_or(f64::from(SP));
    // `conf.noteHeadWidth() * mag / 2` (`tlayout.cpp:5239`).
    let left_hang = head_width * mag / 2.0;
    // `stem->ldata()->bbox().translated(stem->pos()).right()`: the stem is
    // drawn from `stem_x` with `lineWidthMag()` = stemWidth * intrinsicMag
    // scaled by the staff (`stem.cpp:69-72`).
    let stem_width = f64::from(input.stem_width) * mag;
    let stem_right = f64::from(input.stem_x) + stem_width;
    let start_x = stem_right - left_hang;

    let stem_tip_y = f64::from(if input.up {
        input.stem_top
    } else {
        input.stem_bottom
    });
    // `startY = stemTipY - up * graceNoteMag * stemSlashPosition *
    // (straight || !hook ? 0.66 : 1)` (`tlayout.cpp:5230, 5245-5246`).
    let hang = f64::from(style.position) * own;
    let height_reduction = if style.straight_flags || input.flag.is_none() {
        0.66
    } else {
        1.0
    };
    let start_y = stem_tip_y - up_sign * hang * height_reduction;
    let angle = style.angle_deg * PI / 180.0;
    let tan_angle = tan(angle);

    let (end_x, end_y) = if let Some((flag_name, flag_x, _flag_y)) = input.flag {
        // `endX = hook->ldata()->bbox().translated(hook->pos()).right()`
        // (`tlayout.cpp:5258`); the font-dependent `angleIncrease` hack
        // (`:5254-5257`) only triggers for Bravura/Finale Maestro/Gonville,
        // never for the embedded Leland glyphs.
        let right = glyph(flag_name)
            .map(|g| f64::from(units_to_fixed(g.bbox[2])))
            .unwrap_or(0.0);
        let end_x = f64::from(flag_x) + right * mag;
        let end_y = start_y + up_sign * ((end_x - start_x) / staff) * tan_angle;
        (end_x, end_y)
    } else if input.beamed {
        // `beam->startAnchor()` / `endAnchor()` (`tlayout.cpp:5260-5271`).
        let beam_angle = input.beam_axis.map_or(0.0, |(p1, p2)| {
            if p2.0 > p1.0 {
                atan((f64::from(p2.1 - p1.1)) / f64::from(p2.0 - p1.0))
            } else {
                0.0
            }
        });
        let angle = angle + up_sign * beam_angle / 2.0;
        // `length = 2 * item->spatium()`: the staff spatium, not the
        // intrinsic grace magnitude (`tlayout.cpp:5265`).
        let mut length = 2.0 * f64::from(SP);
        let obtuse = (input.up && beam_angle < 0.0) || (!input.up && beam_angle > 0.0);
        if obtuse {
            length *= 1.1;
        }
        let (s, c) = sin_cos(angle);
        let end_x = start_x + length * c * staff;
        let end_y = start_y + up_sign * length * s;
        (end_x, end_y)
    } else {
        // `rightHang = conf.noteHeadWidth() * mag / 2 - stem->width()`
        // (`tlayout.cpp:5273-5275`).
        let right_hang = left_hang - stem_width;
        let end_x = stem_right + right_hang;
        let end_y = start_y + up_sign * ((end_x - start_x) / staff) * tan_angle;
        (end_x, end_y)
    };

    Line {
        start: (round_i32(start_x), round_i32(start_y)),
        end: (round_i32(end_x), round_i32(end_y)),
        width: round_i32(f64::from(style.thickness) * own),
    }
}

/// Adds the slash to the display list as a straight stroke. `Geometry::Stroke`
/// is the oblique line geometry that draws a flat, perpendicular cap: its
/// raster polygon uses the normal at each endpoint, and its SVG path carries
/// the flat (`butt`) cap of `TDraw::draw(const StemSlash*)`
/// (`tdraw.cpp:2869-2871`, `PenCapStyle::FlatCap`), unlike `Geometry::Beam`
/// whose ends are vertical lines of constant thickness.
pub(crate) fn place(out: &mut DisplayList, line: Line) {
    let (sx, sy) = line.start;
    let (ex, ey) = line.end;
    let third = |num: i32| num / 3;
    let c1 = (sx + third(ex - sx), sy + third(ey - sy));
    let c2 = (sx + third(2 * (ex - sx)), sy + third(2 * (ey - sy)));
    out.push(DisplayItem::stroke(
        ItemKind::StemSlash,
        line.start,
        c1,
        c2,
        line.end,
        line.width,
    ));
}

fn round_i32(value: f64) -> i32 {
    value.round() as i32
}

/// `sin`/`cos` from the crate's reduced-range helper (no `libm`).
fn sin_cos(x: f64) -> (f64, f64) {
    crate::rehearsal_mark::sin_cos(x)
}

fn tan(x: f64) -> f64 {
    let (s, c) = sin_cos(x);
    if c.abs() < 1e-12 {
        s.signum() * 1e12
    } else {
        s / c
    }
}

/// `atan(x)` in `no_std` (the crate has no `libm`): range reduction to
/// `[-tan(pi/8), tan(pi/8)]` and the atan series through `x^17`, absolute
/// error below 1e-8 over the reduced range.
fn atan(x: f64) -> f64 {
    if x < 0.0 {
        return -atan(-x);
    }
    if x.is_nan() {
        return x;
    }
    if x > 1.0 {
        return PI / 2.0 - atan(1.0 / x);
    }
    const TAN_PI_8: f64 = 0.414_213_562_373_095_1;
    if x > TAN_PI_8 {
        return PI / 4.0 + atan((x - 1.0) / (x + 1.0));
    }
    let x2 = x * x;
    let mut power = x;
    let mut sum = 0.0;
    for k in 0..=8u32 {
        let term = power / f64::from(2 * k + 1);
        if k % 2 == 0 {
            sum += term;
        } else {
            sum -= term;
        }
        power *= x2;
    }
    sum
}
