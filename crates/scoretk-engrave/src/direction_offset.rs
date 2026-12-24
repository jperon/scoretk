// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `TextBase::getPropertyStyle` / `offsetSid` and
// `TextLayout::layoutBaseTextBase` of MuseScore Studio 4.7.4
// (`src/engraving/dom/textbase.cpp:2970-2982`,
// `src/engraving/rendering/score/textlayout.cpp:34-46`), with the style values
// of `src/engraving/style/styledef.cpp`, modified (rewritten in Rust) in 2026.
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

//! User offset (`<offset x y/>`) of a segment direction, as MuseScore 4.7.4
//! applies it.
//!
//! `Pid::OFFSET` is a styled property for `TextBase`: the file value replaces
//! the style's `*PosAbove` / `*PosBelow` value (`textbase.cpp:2970`, reader
//! `read400/tread.cpp:329-334`). `TextLayout::layoutBaseTextBase` starts the
//! baseline at the staff top, or at the staff bottom for a below item, and
//! `EngravingItem::pos()` adds that offset. Autoplace then measures the shape
//! at that position (`autoplace.cpp:76-120`), so the offset must be part of
//! the shape before autoplace runs.

use crate::atoms::FreeTextStyle;
use crate::layout::staff_len;
use crate::style::SP;

/// `expressionPosAbove/Below` (`styledef.cpp:1137-1138`).
pub(crate) const EXPRESSION_POS_ABOVE: i32 = -3 * SP / 2;
pub(crate) const EXPRESSION_POS_BELOW: i32 = 5 * SP / 2;
/// `systemTextPosAbove/Below` (`styledef.cpp:1299-1300`).
pub(crate) const SYSTEM_TEXT_POS_ABOVE: i32 = -2 * SP;
pub(crate) const SYSTEM_TEXT_POS_BELOW: i32 = 7 * SP / 2;

/// The vertical style position of a free text direction.
pub(crate) fn free_text_style_y(style: FreeTextStyle, below: bool) -> i32 {
    match (style, below) {
        (FreeTextStyle::Staff, false) => crate::style::STAFF_TEXT_POS_ABOVE,
        (FreeTextStyle::Staff, true) => crate::style::STAFF_TEXT_POS_BELOW,
        (FreeTextStyle::Expression, false) => EXPRESSION_POS_ABOVE,
        (FreeTextStyle::Expression, true) => EXPRESSION_POS_BELOW,
        (FreeTextStyle::System, false) => SYSTEM_TEXT_POS_ABOVE,
        (FreeTextStyle::System, true) => SYSTEM_TEXT_POS_BELOW,
    }
}

/// Effective offset of one direction: `y` replaces the style position, `x`
/// shifts from the style's zero. Raw fixed staff-space units; vertical scaling
/// happens once later in `DisplayList::scale_staff_range`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DirectionOffset {
    pub dx: i32,
    pub dy: i32,
}

impl DirectionOffset {
    pub(crate) fn resolve(offset: Option<(i32, i32)>, style_y: i32) -> Self {
        match offset {
            Some((dx, dy)) => Self { dx, dy },
            None => Self { dx: 0, dy: style_y },
        }
    }

    /// Baseline from the staff top (`y`), adding the staff height below.
    pub(crate) fn baseline(self, y: i32, staff_height: i32, below: bool) -> i32 {
        if below {
            y + staff_height + self.dy
        } else {
            y + self.dy
        }
    }

    /// Horizontal displacement of the item from its style anchor. Unlike the
    /// vertical one, `scale_staff_range` never scales x, so apply it here.
    pub(crate) fn dx(self, staff_mag: i32) -> i32 {
        staff_len(self.dx, staff_mag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_positions_match_the_44_and_47_defaults() {
        assert_eq!(free_text_style_y(FreeTextStyle::Staff, false), -SP);
        assert_eq!(free_text_style_y(FreeTextStyle::Staff, true), 5 * SP / 2);
        assert_eq!(
            free_text_style_y(FreeTextStyle::Expression, false),
            -3 * SP / 2
        );
        assert_eq!(
            free_text_style_y(FreeTextStyle::Expression, true),
            5 * SP / 2
        );
        assert_eq!(free_text_style_y(FreeTextStyle::System, false), -2 * SP);
        assert_eq!(free_text_style_y(FreeTextStyle::System, true), 7 * SP / 2);
    }

    #[test]
    fn explicit_offset_replaces_the_style_y_and_keeps_the_below_staff_base() {
        let above = DirectionOffset::resolve(Some((-2 * SP, -4 * SP)), -SP);
        assert_eq!(above.baseline(10 * SP, 4 * SP, false), 6 * SP);
        assert_eq!(above.dx(1024), -2 * SP);
        let below = DirectionOffset::resolve(Some((0, 6 * SP)), 2 * SP);
        assert_eq!(below.baseline(0, 4 * SP, true), 10 * SP);
        let style = DirectionOffset::resolve(None, 2 * SP);
        assert_eq!(style.baseline(0, 4 * SP, true), 6 * SP);
        // An XML offset without a y attribute reads y = 0, not the style value.
        let zero = DirectionOffset::resolve(Some((SP, 0)), 2 * SP);
        assert_eq!(zero.baseline(0, 4 * SP, true), 4 * SP);
    }
}
