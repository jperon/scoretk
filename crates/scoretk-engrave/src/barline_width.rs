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
use crate::style::{
    BARLINE_SEPARATION, REPEAT_DOT_SEPARATION, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH,
};

/// `barLineWidth` for the [`BarCode`] families.
pub(crate) fn width(code: BarCode) -> i32 {
    let thin = THIN_BARLINE_WIDTH;
    let thick = THICK_BARLINE_WIDTH;
    let sep = BARLINE_SEPARATION;
    // A repeat sign's side: separation to the dots, then the dots.
    let dots = || REPEAT_DOT_SEPARATION + glyph_width("repeatDot");
    match code.0 {
        1 => thin,
        2 => 2 * thin + sep,
        3 => thick + thin + sep,
        4 | 5 => thick + thin + sep + dots(),
        6 => thick + 2 * (thin + sep + dots()),
        // `barLineWidth` `tlayout.cpp:1011-1015`: BROKEN, NORMAL and DOTTED
        // all use `barWidth`.
        7 | 8 => thin,
        _ => 0,
    }
}

/// Width the end bar line takes in its measure. A start repeat of the next
/// measure of the same system replaces a plain end bar line and belongs to that
/// next measure (`MeasureLayout::createEndBarLines`).
pub(crate) fn end_width(end_bar: BarCode, next_start: BarCode) -> i32 {
    if end_bar.0 == 1 && next_start.0 == 4 {
        0
    } else {
        width(end_bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_follow_bar_line_width() {
        // barWidth 0.18 sp, final bar 0.55 + 0.37 + 0.18 = 1.10 sp.
        assert_eq!(width(BarCode(1)), 184);
        assert_eq!(width(BarCode(3)), 563 + 379 + 184);
        assert_eq!(end_width(BarCode(1), BarCode(4)), 0);
        assert_eq!(end_width(BarCode(5), BarCode(4)), width(BarCode(5)));
        // `barLineWidth` `tlayout.cpp:1011-1015`: BROKEN/DASHED and DOTTED
        // have the plain `barWidth`.
        assert_eq!(width(BarCode(7)), 184);
        assert_eq!(width(BarCode(8)), 184);
    }
}
