// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/barline.h:34-48` (`BARLINE_SPAN_*`),
// `src/engraving/rendering/score/tlayout.cpp:979-1075` (`barLineWidth`,
// `TLayout::layoutBarLine` vertical extent) and
// `src/engraving/rendering/score/tdraw.cpp:706-900` (`TDraw::draw(const
// BarLine*)`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C)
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

//! Bar-line types, vertical spans and drawing.

use scoretk_core::model::{BarLine, BarLineType};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::{glyph_width, BarCode};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::style::{
    BARLINE_SEPARATION, REPEAT_DOT_SEPARATION, SP, STAFF_HEIGHT, THICK_BARLINE_WIDTH,
    THIN_BARLINE_WIDTH,
};

/// Bar-line vertical offsets in half spaces (`dom/barline.h:34-48`).
pub(crate) const BARLINE_SPAN_TICK1_FROM: i8 = -1;
pub(crate) const BARLINE_SPAN_TICK1_TO: i8 = -7;
pub(crate) const BARLINE_SPAN_SHORT1_FROM: i8 = 2;
pub(crate) const BARLINE_SPAN_SHORT1_TO: i8 = -2;

/// Vertical extent of one bar line: `y1 = 0.5 sp * from`,
/// `y2 = 0.5 sp * (8 + to)` (`tlayout.cpp:1060-1062`, `spanFrom`/`spanTo`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BarSpan {
    pub from: i8,
    pub to: i8,
}

impl BarSpan {
    pub const FULL: Self = Self { from: 0, to: 0 };

    pub const fn new(from: i8, to: i8) -> Self {
        Self { from, to }
    }
}

/// Visual family code of a model bar-line type. Codes 1–6 are the original
/// single/double/final/repeat families; 7 is `BROKEN`/`DASHED` and 8 `DOTTED`
/// (`tdraw.cpp:725-741`). `DoubleDotted` and `DoubleShort` have no 4.7.4
/// equivalent and keep the previous double-bar drawing.
pub(crate) fn code(kind: BarLineType) -> BarCode {
    match kind {
        BarLineType::Normal | BarLineType::Tick | BarLineType::Short => BarCode(1),
        BarLineType::Double | BarLineType::DoubleShort | BarLineType::DoubleDotted => BarCode(2),
        BarLineType::End => BarCode(3),
        BarLineType::StartRepeat => BarCode(4),
        BarLineType::EndRepeat => BarCode(5),
        BarLineType::EndStartRepeat => BarCode(6),
        // `types.h:414-415`: DASHED is an alias of BROKEN; TDraw draws it with
        // `PenStyle::DashLine` (`tdraw.cpp:729-734`).
        BarLineType::Broken | BarLineType::Dashed => BarCode(7),
        // `tdraw.cpp:736-741`: `PenStyle::DotLine`.
        BarLineType::Dotted => BarCode(8),
    }
}

/// Span preset of a model type that no longer exists as a 4.7.4 enum value.
/// `tick`/`short` are 4.7.4 `NORMAL` bars with these offsets
/// (`importmusicxmlpass2.cpp:2055-2061`, `exportmusicxml.cpp:2038-2050`).
pub(crate) fn preset_span(kind: BarLineType) -> BarSpan {
    match kind {
        BarLineType::Tick => BarSpan::new(BARLINE_SPAN_TICK1_FROM, BARLINE_SPAN_TICK1_TO),
        BarLineType::Short => BarSpan::new(BARLINE_SPAN_SHORT1_FROM, BARLINE_SPAN_SHORT1_TO),
        _ => BarSpan::FULL,
    }
}

/// Effective span of one model bar line: explicit `spanFromOffset`/`spanToOffset`
/// win, else the `tick`/`short` preset.
pub(crate) fn span(kind: BarLineType, explicit: Option<&BarLine>) -> BarSpan {
    match explicit {
        Some(bar) if bar.span_from != 0 || bar.span_to != 0 => {
            BarSpan::new(bar.span_from, bar.span_to)
        }
        _ => preset_span(kind),
    }
}

/// Draws one bar line at `right` (its right edge), on the staff whose top line
/// is `y`. `height` is the span of a multi-staff bar-line group; those bars
/// keep their full group extent, single-staff bars use `span`.
///
/// // Port of `TDraw::draw(const BarLine*)` (`tdraw.cpp:706-900`): NORMAL is a
/// thin line, BROKEN/DASHED a `DashLine` pen (`{4, 2}` line widths, FlatCap:
/// `tdraw.cpp:729-734`), DOTTED a `DotLine` pen (`{1, 2}` line widths,
/// `tdraw.cpp:736-741`), DOUBLE/END/repeats as before.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_barline(
    out: &mut DisplayList,
    code: BarCode,
    right: i32,
    y: i32,
    height: i32,
    draw_strokes: bool,
    span: BarSpan,
    multi_staff: bool,
) {
    let thin = THIN_BARLINE_WIDTH;
    // `tlayout.cpp:1060-1062`: y1 = 0.5 sp * spanFrom, y2 = 0.5 sp * (8 + spanTo).
    // A multi-staff bar keeps the group extent (current behaviour).
    let (top, bottom) = if multi_staff {
        (y, y + height)
    } else {
        let sp = if height > 0 { height / 4 } else { SP };
        (
            y + i32::from(span.from) * sp / 2,
            y + (8 + i32::from(span.to)) * sp / 2,
        )
    };
    let bar_height = (bottom - top).max(0);
    let stroke = |out: &mut DisplayList, left: i32, width: i32| {
        if draw_strokes {
            out.push(DisplayItem::rect(
                ItemKind::BarLine,
                left,
                top,
                width,
                bar_height,
            ));
        }
    };
    let left = right - crate::barline_width::width(code);
    match code.0 {
        1 => stroke(out, left, thin),
        2 => {
            stroke(out, left, thin);
            stroke(out, right - thin, thin);
        }
        // // Port of `tdraw.cpp:752-805`: thin stroke, `endBarDistance`,
        // thick stroke.
        3 => {
            stroke(out, left, thin);
            stroke(out, right - THICK_BARLINE_WIDTH, THICK_BARLINE_WIDTH);
        }
        // // Port of `tdraw.cpp:706-900` cases START_REPEAT, END_REPEAT and
        // END_START_REPEAT. `barlineSeparation` and
        // `repeatBarlineDotSeparation` are edge-to-edge gaps, not offsets
        // between stroke centres: applying them centre-to-centre glued the
        // thick stroke to the thin one and the dots to the thin stroke.
        4..=6 => {
            // `place_repeat_barline` is anchored on a stroke centre: the
            // thick one for `|:`, the first thin one for `:|` and `:|:`.
            let anchor = if code.0 == 4 {
                left + THICK_BARLINE_WIDTH / 2
            } else {
                let dot_width = glyph_width("repeatDot");
                left + dot_width + REPEAT_DOT_SEPARATION + thin / 2
            };
            place_repeat_barline(out, code.0, anchor, y, height, draw_strokes);
        }
        // // Port of `tdraw.cpp:729-734`: DashLine, FlatCap. Qt's default
        // DashLine pattern is {4, 2} pen widths; the SVG reference of
        // `barlinedelete` shows `stroke-dasharray="53.3334,26.6667"` for a
        // 13.33-wide pen (0.16 sp at its scale).
        7 if draw_strokes => {
            dashes(out, left, thin, top, bottom, 4 * thin, 2 * thin);
        }
        // // Port of `tdraw.cpp:736-741`: DotLine, FlatCap; Qt's default
        // DotLine pattern is {1, 2} pen widths.
        8 if draw_strokes => {
            dashes(out, left, thin, top, bottom, thin, 2 * thin);
        }
        _ => {}
    }
}

/// Solid dash segments of a vertical bar line, from top to bottom, each a
/// rectangle (no new primitive; same rectangle strokes as lyric/text-line
/// dashes). A partial last dash is emitted when the pattern ends mid-dash,
/// as SVG/Qt dashes do.
fn dashes(out: &mut DisplayList, x: i32, width: i32, top: i32, bottom: i32, dash: i32, gap: i32) {
    if bottom <= top || width <= 0 {
        return;
    }
    let period = (dash + gap).max(1);
    let mut y = top;
    while y < bottom {
        let end = (y + dash).min(bottom);
        if end > y {
            out.push(DisplayItem::rect(ItemKind::BarLine, x, y, width, end - y));
        }
        y += period;
    }
}

/// Draws one repeat bar line (`|:`, `:|`, `:|:`) with MuseScore's geometry.
///
/// // Port of `tdraw.cpp:draw(BarLine*)` (+ `drawDots`): the thick stroke is
/// `endBarWidth` (0.55 sp), the thin one `barWidth` (0.18 sp), and both gaps
/// (`barlineSeparation`, `repeatBarlineDotSeparation`) are 0.37 sp measured
/// between ink edges. `x` is the anchor: the thick stroke's centre for `|:`,
/// the left thin stroke's centre for `:|` and `:|:`. `y` is this staff's own
/// top line: the strokes span the group, but each staff draws its dots in its
/// own 2nd and 3rd interline spaces, including in a PianoStaff or a small
/// staff (`drawDots` is called once per staff of the span).
fn place_repeat_barline(
    out: &mut DisplayList,
    code: u8,
    x: i32,
    y: i32,
    height: i32,
    draw_strokes: bool,
) {
    let thin = THIN_BARLINE_WIDTH;
    let thick = THICK_BARLINE_WIDTH;
    let sep = BARLINE_SEPARATION;
    let dot_sep = REPEAT_DOT_SEPARATION;
    let dot_glyph = glyph_index("repeatDot").unwrap_or(0);
    // SMuFL `repeatDot` has bbox [0,-53,104,53]: 104 font units = 0.416 sp.
    let dot_width = glyph("repeatDot").map_or(2 * thin, |g| units_to_fixed(g.bbox[2] - g.bbox[0]));

    let stroke = |out: &mut DisplayList, centre: i32, width: i32| {
        if draw_strokes {
            out.push(DisplayItem::rect(
                ItemKind::BarLine,
                centre - width / 2,
                y,
                width,
                height,
            ));
        }
    };
    // `drawDots`: for a five-line staff the two glyphs are centred at 1.5 sp
    // and 2.5 sp, i.e. the 2nd and 3rd spaces, ±0.5 sp from the middle line.
    // The staff magnitude is applied later to this staff's item range, so the
    // unscaled centres stay in the spaces of a reduced-size staff too.
    let dots = |out: &mut DisplayList, left_edge: i32| {
        let centre = y + STAFF_HEIGHT / 2;
        for dot_y in [centre - SP / 2, centre + SP / 2] {
            out.push(DisplayItem::glyph(
                ItemKind::BarLine,
                dot_glyph,
                left_edge,
                dot_y,
            ));
        }
    };

    match code {
        // thick — thin — dots
        4 => {
            let thick_centre = x;
            let thin_centre = thick_centre + thick / 2 + sep + thin / 2;
            stroke(out, thick_centre, thick);
            stroke(out, thin_centre, thin);
            dots(out, thin_centre + thin / 2 + dot_sep);
        }
        // dots — thin — thick [— thin — dots]
        5 | 6 => {
            let thin_centre = x;
            let thick_centre = thin_centre + thin / 2 + sep + thick / 2;
            dots(out, thin_centre - thin / 2 - dot_sep - dot_width);
            stroke(out, thin_centre, thin);
            stroke(out, thick_centre, thick);
            if code == 6 {
                let right_thin = thick_centre + thick / 2 + sep + thin / 2;
                stroke(out, right_thin, thin);
                dots(out, right_thin + thin / 2 + dot_sep);
            }
        }
        _ => {}
    }
}
