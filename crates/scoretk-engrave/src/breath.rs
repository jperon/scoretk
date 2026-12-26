// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `TLayout::layoutBreath`
// (`src/engraving/rendering/score/tlayout.cpp:1475-1503`) of MuseScore Studio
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

//! Vertical placement of breaths and caesuras.
//!
//! // Port of `TLayout::layoutBreath`
//! (`rendering/score/tlayout.cpp:1475-1503`): `posY` is fixed from the
//! symbol's own height and placement (`LayoutBreath` never autoplaces a
//! breath, `measurelayout.cpp:1085-1092`); `posX = -bbox.right()` puts the
//! symbol's right edge on the right-aligned breath segment
//! (`dom/segment.h:325`). A user `<offset>` is added by
//! `EngravingItem::pos()` (`dom/engravingitem.h:680`: `ldata()->pos() +
//! m_offset`), and the staff magnitude scales the whole item (`Breath::mag`,
//! `dom/breath.cpp:81-85`; `Staff::spatium`, `dom/staff.cpp:977-980`), which
//! `DisplayList::scale_staff_range` applies around the staff's top line.

use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::direction_offset::DirectionOffset;
use crate::display::{DisplayItem, ItemKind};
use crate::layout::staff_x;
use crate::style::{SP, STAFF_HEIGHT};

/// Places one breath or caesura glyph.
///
/// `segment_x` is the breath segment's x in the shared horizontal grid and
/// `offset` is the user offset in fixed staff-space units (not yet scaled by
/// `staff_mag`, like every direction emitted before `scale_staff_range`).
/// The returned glyph still carries the unscaled staff magnitude `1024`: the
/// caller applies the staff magnitude to the whole staff range once.
pub(crate) fn place(
    glyph_name: &str,
    below: bool,
    offset: Option<(i32, i32)>,
    segment_x: i32,
    staff_y: i32,
    staff_mag: i32,
) -> Option<DisplayItem> {
    let index = glyph_index(glyph_name)?;
    let outline = glyph(glyph_name)?;
    // `TLayout::layoutBreath` (`tlayout.cpp:1484-1502`).
    let height = units_to_fixed(outline.bbox[3] - outline.bbox[1]);
    let caesura = glyph_name.starts_with("caesura");
    let offset = DirectionOffset::resolve(offset, 0);
    // `voiceOffset = item->placeBelow() ? item->staff()->staffHeight(...) : 0`
    // (`tlayout.cpp:1484`). A caesura is centred on half its symbol height,
    // `chantCaesura` being the one exception at `1.5 * spatium`
    // (`:1486-1488`, not distinguishable in the pivot model: the reader maps
    // it to `caesuraSingleStroke`). The Emmentaler-only comma branch
    // (`:1492-1494`) never triggers because this engraver uses Leland.
    let origin_y = if caesura {
        offset.baseline(staff_y, STAFF_HEIGHT, below) + height / 2
    } else if below {
        offset.baseline(staff_y, STAFF_HEIGHT, true) + SP / 2 + height
    } else {
        offset.baseline(staff_y, STAFF_HEIGHT, false) - SP / 2
    };
    // `posX = -bbox.right()` (`tlayout.cpp:1502`), scaled with the staff's
    // horizontal offset inside the shared grid (`Staff::staffMag`).
    let x = staff_x(
        segment_x,
        segment_x - units_to_fixed(outline.bbox[2]),
        staff_mag,
    ) + offset.dx(staff_mag);
    Some(DisplayItem::glyph_mag(
        ItemKind::Breath,
        index,
        x,
        origin_y,
        1024,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_offset_is_added_to_the_fixed_layout_position() {
        // `EngravingItem::pos()` returns `ldata()->pos() + m_offset`
        // (`dom/engravingitem.h:680`): the offset adds to `layoutBreath`'s
        // `posY`, for both caesuras and commas, above and below.
        for (name, below) in [
            ("caesuraCurved", false),
            ("caesuraCurved", true),
            ("breathMarkComma", false),
            ("breathMarkComma", true),
        ] {
            let base = place(name, below, None, 5000, 4000, 1024).expect("breath");
            let moved =
                place(name, below, Some((2 * SP, -3 * SP)), 5000, 4000, 1024).expect("breath");
            let (x0, y0) = base.origin();
            let (x1, y1) = moved.origin();
            assert_eq!(x1 - x0, 2 * SP, "{name} below={below}: x offset");
            assert_eq!(y1 - y0, -3 * SP, "{name} below={below}: y offset");
        }
    }
}
