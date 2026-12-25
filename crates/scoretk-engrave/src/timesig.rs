// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/engraving/rendering/score/tlayout.cpp:6044-6185`
// (`TLayout::layoutTimeSig`, branches à symbole unique) de MuseScore Studio,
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

//! Time signatures drawn as a single symbol (C and cut C) instead of digits.

use scoretk_core::model::TimeSigType;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::display::{DisplayList, ItemKind};
use crate::style::SP;

/// SMuFL symbol of a time signature type, `None` when it is drawn with digits.
/// This is the only choice point, shared by drawing and width reservation.
///
/// `CutBach` and `CutTriple` are `timeSigCut2`/`timeSigCut3` in MuseScore, but
/// Leland has neither glyph (MuseScore takes them from its fallback font,
/// which is not vendored here): they keep their digits.
pub(crate) fn symbol(kind: TimeSigType) -> Option<&'static str> {
    match kind {
        TimeSigType::FourFour => Some("timeSigCommon"),
        TimeSigType::AllaBreve => Some("timeSigCutCommon"),
        TimeSigType::Normal | TimeSigType::CutBach | TimeSigType::CutTriple => None,
    }
}

/// Bbox width of the symbol of `kind`, if it has one.
pub(crate) fn symbol_width(kind: TimeSigType) -> Option<i32> {
    let item = glyph(symbol(kind)?)?;
    Some(units_to_fixed(item.bbox[2] - item.bbox[0]))
}

/// Draws the symbol of `kind` at x = `x`, centred on the middle of a staff of
/// `lines` lines whose top line is `top` (`yoff = spatium * (lines - 1) * .5`).
/// Returns `false`, drawing nothing, for a digit time signature.
pub(crate) fn place_symbol(
    out: &mut DisplayList,
    kind: TimeSigType,
    lines: u8,
    x: i32,
    top: i32,
) -> bool {
    let Some(name) = symbol(kind) else {
        return false;
    };
    let middle = i32::from(lines.saturating_sub(1)) * SP / 2;
    out.glyph(ItemKind::TimeSig, name, x, top + middle);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::PageSpec;
    use crate::Engraver;
    use alloc::vec::Vec;
    use scoretk_core::model::{
        Fraction, Measure, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
    };

    /// Names and origins of the time-signature glyphs of a one-staff score
    /// with one measure per entry of `signatures`, and the top staff line.
    fn engraved(lines: u8, signatures: &[TimeSig]) -> (Vec<(&'static str, i32, i32)>, i32) {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let mut staff = Staff::new(part);
        staff.lines = lines;
        score.add_staff_with(part, staff);
        for (index, signature) in signatures.iter().enumerate() {
            let tick = Fraction::new(index as i64, 1);
            let mut measure = Measure::new(index, tick, Fraction::new(1, 1));
            let mut segment = Segment::new(SegmentType::TimeSig, tick, 1);
            segment.set_element(Track::from_raw(0), SegmentItem::TimeSig(signature.clone()));
            measure.add_segment(segment);
            score.add_measure(measure);
        }
        let page = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
        let glyphs = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::TimeSig)
            .map(|item| {
                let (x, y) = item.origin();
                (page.glyph_name(item).unwrap(), x, y)
            })
            .collect();
        let top = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| match item.geometry {
                crate::display::Geometry::Rect { y, .. } => Some(y),
                _ => None,
            })
            .min()
            .unwrap()
            + crate::strokes::Strokes::default().staff_line_width / 2;
        (glyphs, top)
    }

    fn signature(numerator: i32, denominator: i32, kind: TimeSigType) -> TimeSig {
        let mut time = TimeSig::new(numerator, denominator);
        time.kind = kind;
        time
    }

    #[test]
    fn common_and_cut_time_are_one_glyph_on_the_middle_line() {
        for (time, name) in [
            (signature(4, 4, TimeSigType::FourFour), "timeSigCommon"),
            (signature(2, 2, TimeSigType::AllaBreve), "timeSigCutCommon"),
        ] {
            for lines in [5, 3] {
                let (glyphs, top) = engraved(lines, core::slice::from_ref(&time));
                assert_eq!(glyphs.len(), 1, "{glyphs:?}");
                assert_eq!(glyphs[0].0, name);
                assert_eq!(glyphs[0].2, top + i32::from(lines - 1) * SP / 2);
            }
        }
    }

    #[test]
    fn symbol_width_is_the_glyph_bbox() {
        let item = glyph("timeSigCommon").unwrap();
        assert_eq!(
            symbol_width(TimeSigType::FourFour),
            Some(units_to_fixed(item.bbox[2] - item.bbox[0]))
        );
        assert_eq!(symbol_width(TimeSigType::Normal), None);
    }

    #[test]
    fn normal_four_four_keeps_its_digits() {
        let (glyphs, _) = engraved(5, &[TimeSig::new(4, 4)]);
        let names: Vec<_> = glyphs.iter().map(|glyph| glyph.0).collect();
        assert_eq!(names, ["timeSig4", "timeSig4"]);
    }

    #[test]
    fn change_from_digits_to_common_time_is_drawn() {
        let (glyphs, _) = engraved(
            5,
            &[TimeSig::new(4, 4), signature(4, 4, TimeSigType::FourFour)],
        );
        assert!(
            glyphs.iter().any(|glyph| glyph.0 == "timeSigCommon"),
            "{glyphs:?}"
        );
    }
}
