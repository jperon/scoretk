// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp:979-1020`
// (`barLineWidth`) and `horizontalspacing.cpp` (`setPositionsAndWidths`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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
// You should have received a copy of the GNU General Public License along
// with this program. If not, see <https://www.gnu.org/licenses/>.

//! Width of a bar line. A bar line is a segment of its measure: its left edge
//! sits at the segment x and its width is part of the measure's width, so the
//! next measure starts at its right edge.

use crate::atoms::{glyph_width, BarCode};
use crate::bar_style::BarStyle;

/// `barLineWidth` for the [`BarCode`] families.
pub(crate) fn width(code: BarCode, style: &BarStyle) -> i32 {
    let BarStyle {
        thin,
        thick,
        double,
        double_distance,
        end_distance,
        dot_distance,
    } = *style;
    // A repeat sign's side: separation to the dots, then the dots.
    let dots = || dot_distance + glyph_width("repeatDot");
    match code.0 {
        1 => thin,
        2 => 2 * double + double_distance,
        3 => thick + thin + end_distance,
        4 | 5 => thick + thin + end_distance + dots(),
        6 => thick + 2 * (thin + end_distance + dots()),
        // `barLineWidth` `tlayout.cpp:1011-1015`: BROKEN, NORMAL and DOTTED
        // all use `barWidth`.
        7 | 8 => thin,
        _ => 0,
    }
}

/// Width the end bar line takes in its measure. A start repeat of the next
/// measure of the same system replaces a plain end bar line and belongs to that
/// next measure (`MeasureLayout::createEndBarLines`).
pub(crate) fn end_width(end_bar: BarCode, next_start: BarCode, style: &BarStyle) -> i32 {
    if end_bar.0 == 1 && next_start.0 == 4 {
        0
    } else {
        width(end_bar, style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_follow_bar_line_width() {
        // barWidth 0.18 sp, final bar 0.55 + 0.37 + 0.18 = 1.10 sp.
        let style = BarStyle::default();
        assert_eq!(width(BarCode(1), &style), 184);
        assert_eq!(width(BarCode(3), &style), 563 + 379 + 184);
        assert_eq!(end_width(BarCode(1), BarCode(4), &style), 0);
        assert_eq!(
            end_width(BarCode(5), BarCode(4), &style),
            width(BarCode(5), &style)
        );
        // `barLineWidth` `tlayout.cpp:1011-1015`: BROKEN/DASHED and DOTTED
        // have the plain `barWidth`.
        assert_eq!(width(BarCode(7), &style), 184);
        assert_eq!(width(BarCode(8), &style), 184);
    }

    #[test]
    fn a_3_01_file_has_wider_repeat_bars() {
        // `legacy-style-defaults-v3.mss:69-74`: barWidth 0.16, endBarWidth
        // 0.5, endBarDistance 0.73, repeatBarlineDotSeparation 0.63.
        let style = BarStyle::from_style(&scoretk_core::model::StyleSettings::for_msc_version(301));
        let dots = glyph_width("repeatDot");
        assert_eq!(width(BarCode(4), &style), 512 + 164 + 748 + 645 + dots);
    }
}
