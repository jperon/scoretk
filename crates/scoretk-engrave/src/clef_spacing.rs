// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `HorizontalSpacing::minHorizontalDistance`, `computeKerning`,
// `isNeverKernable`, `computeNoteKerningType`, `doComputeKerningType`,
// `computePadding`, `computeVerticalClearance`, `spaceAgainstPreviousSegments`
// and `moveRightAlignedSegments`
// (`src/engraving/rendering/score/horizontalspacing.cpp:327-410, 634-678,
// 1216-1283, 1438-1460, 1614-1646, 1670-1732`) and of the padding table
// (`src/engraving/rendering/paddingtable.cpp:48-246`) of MuseScore Studio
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

//! Room taken by a right-aligned segment (a clef in the middle or at the end
//! of a measure, or a breath). The generic implementation is in
//! [`crate::right_aligned`]; this module keeps the historical clef names.

#[cfg(test)]
use crate::side_shapes::Part;

#[cfg(test)]
use crate::right_aligned::FromPrevious;
pub(crate) use crate::right_aligned::{
    barline_padding, end_placement as end_clef_placement, sign_right_parts, LeftPart,
    RightAlignedBox as ClefBox,
};

/// Compatibility wrapper for the clef unit tests and callers that have no
/// voice on their previous parts.
#[cfg(test)]
pub(crate) fn from_previous<'a>(
    previous: impl Iterator<Item = (u16, i32, &'a [Part])>,
    clef: &ClefBox,
    _small: bool,
    style: &scoretk_core::model::StyleSettings,
) -> Option<FromPrevious> {
    crate::right_aligned::from_previous(
        previous.map(|(segment, x, parts)| (0u32, segment, x, parts)),
        clef,
        style,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::StyleSettings;

    #[test]
    fn a_clef_box_uses_the_glyph_height() {
        let f = ClefBox::new("fClef", scoretk_core::model::ClefType::F, true, true);
        let g = ClefBox::new("gClef", scoretk_core::model::ClefType::G, true, true);
        assert!(f.rects.iter().any(|r| r.bottom > r.top));
        assert!(g.rects.iter().any(|r| r.bottom > r.top));
        assert!(g.right > 0);
        assert!(g.rects.iter().all(|r| r.right <= 0));
    }

    #[test]
    fn no_previous_shape_means_no_right_aligned_clef() {
        assert!(from_previous(
            core::iter::empty(),
            &ClefBox::new("fClef", scoretk_core::model::ClefType::F, true, true),
            true,
            &StyleSettings::for_version(4)
        )
        .is_none());
    }
}
