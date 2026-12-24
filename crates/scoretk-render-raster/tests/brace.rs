// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! A piano/organ brace must be drawn at the height of its whole group in the
//! raster backend, the one `scoretk-engrave-serve` uses on the Kobo. The
//! scale factors of `Geometry::Scaled` apply to fixed-point staff spaces,
//! while the glyph edges are in font units: forgetting the conversion drew
//! the brace four times too small, in the lower part of the group (the organ
//! bass staff). The SVG backend already converted, so only the device showed
//! the defect.

use scoretk_engrave::breaking::SystemPlan;
use scoretk_engrave::decor::place_brackets;
use scoretk_engrave::display::DisplayList;
use scoretk_engrave::staffs::StaffInfo;
use scoretk_engrave::style::{SP, STAFF_HEIGHT};
use scoretk_render_raster::display::draw_display_list;
use scoretk_render_raster::{Gray8, Point};

fn staff(part: usize, bracket: Option<(i8, usize)>) -> StaffInfo {
    StaffInfo {
        index: part,
        lines: 5,
        part,
        long_name: "Piano".into(),
        short_name: "Pno.".into(),
        instrument_names: Vec::new(),
        brackets: bracket
            .map(|(kind, span)| {
                vec![scoretk_core::model::StaffBracket {
                    kind,
                    span,
                    visible: true,
                }]
            })
            .unwrap_or_default(),
        bar_line_span: false,
        merge_matching_rests: false,
        mag: 1024,
    }
}

#[test]
fn a_brace_fills_the_height_of_its_group_at_every_display_scale() {
    let staffs = vec![staff(0, Some((1, 2))), staff(0, None)];
    let y = 2 * SP;
    let system = SystemPlan {
        first: 0,
        count: 1,
        first_system: true,
        scale: 1024,
        min_scale: 1024,
        justify_to: None,
        y,
        page: 0,
        height: 10 * SP + STAFF_HEIGHT,
        min_bottom: 0,
        min_top: 0,
        page_break: false,
        staff_offsets: vec![0, 10 * SP],
        visible_staves: vec![0, 1],
    };
    let mut list = DisplayList::new(0);
    place_brackets(&mut list, &staffs, &system.visible_staves, &system, 10 * SP);
    assert_eq!(list.items.len(), 1, "one brace glyph");
    // `set scale` 0.35 to 2 on the reference screen spans roughly these
    // staff sizes; the brace must keep the same proportion at each of them.
    for staff_px in [5, 14, 28] {
        let mut pixels = vec![255u8; 400 * 500];
        let mut buf = Gray8::new(&mut pixels, 400, 500).unwrap();
        draw_display_list(&list, &mut buf, Point::new(0, 0), staff_px);
        let rows: Vec<usize> = (0..500)
            .filter(|row| (0..400).any(|column| pixels[row * 400 + column] < 128))
            .collect();
        let (first, last) = (
            *rows.first().expect("the brace draws ink"),
            *rows.last().unwrap(),
        );
        let to_px = |fixed: i32| fixed * staff_px / 1024;
        let top = to_px(y) as usize;
        let bottom = to_px(y + 10 * SP + STAFF_HEIGHT) as usize;
        assert!(
            first <= top + staff_px as usize,
            "at {staff_px} px/sp the brace starts at row {first}, above the group top {top} is expected"
        );
        assert!(
            last + staff_px as usize >= bottom,
            "at {staff_px} px/sp the brace ends at row {last}, the group's bottom line {bottom} must be covered"
        );
        assert!(
            last - first + 1 >= (bottom - top) * 9 / 10,
            "at {staff_px} px/sp the brace is {} rows tall for a {}-row group",
            last - first + 1,
            bottom - top
        );
    }
}
