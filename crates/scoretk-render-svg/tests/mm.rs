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

//! Millimetre attributes of the SVG header: they follow the page's own
//! staff space (`PageSpec::display_spatium_mm`), never a fixed 1.75 mm.

use scoretk_core::model::Score;
use scoretk_engrave::display::{DisplayItem, DisplayList, ItemKind};
use scoretk_engrave::layout::PageSpec;
use scoretk_engrave::options::EngraveOptions;
use scoretk_render_svg::{render_page, render_systems, SvgOptions};

/// A4 laid out as `PageSpec::from_score` does: the page style is read in
/// millimetres and stored in fixed staff spaces of the page's own spatium.
fn a4_at(spatium_mm: f64) -> PageSpec {
    let to_fixed = |mm: f64| ((mm / spatium_mm) * 1024.0 + 0.5) as i32;
    PageSpec {
        printable_width: to_fixed(180.0),
        margin_left: to_fixed(15.0),
        page_height: to_fixed(297.0),
        spatium_mm,
        display_spatium_mm: spatium_mm,
        ..PageSpec::default()
    }
}

/// Value in millimetres of `name` (`width`/`height`) on the opening `<svg>`.
fn header_mm(svg: &str, name: &str) -> f64 {
    let start = svg.find("<svg ").expect("opening tag");
    let tag = svg[start..].split('>').next().expect("opening tag");
    let key = format!(" {name}=\"");
    let start = tag.find(&key).expect("attribute") + key.len();
    let value = &tag[start..];
    value[..value.find("mm\"").expect("mm unit")]
        .parse()
        .unwrap()
}

#[test]
fn an_a4_page_stays_210_mm_wide_at_any_staff_size() {
    // Default 1.75 mm spatium and a doubled one: the same A4 page.
    for spatium_mm in [1.75, 3.5] {
        let spec = a4_at(spatium_mm);
        assert!(
            (spec.page_width_mm() - 210.0).abs() < 1.0,
            "spatium {spatium_mm}: {} mm",
            spec.page_width_mm()
        );
        assert!((spec.page_height_mm() - 297.0).abs() < 1.0);
        let svg = render_page(&DisplayList::new(0), &spec);
        assert!(
            (header_mm(&svg, "width") - 210.0).abs() < 1.0,
            "spatium {spatium_mm}: {} mm",
            header_mm(&svg, "width")
        );
        assert!((header_mm(&svg, "height") - 297.0).abs() < 1.0);
    }
}

#[test]
fn a_system_drawing_is_sized_at_the_page_spatium() {
    let mut list = DisplayList::new(0);
    list.set_system(0);
    list.push(DisplayItem::rect(
        ItemKind::StaffLine,
        2000,
        9950,
        8000,
        100,
    ));
    let spatium_mm = 2.5;
    let spec = PageSpec {
        display_spatium_mm: spatium_mm,
        ..PageSpec::default()
    };
    let drawings = render_systems(&list, &spec, &SvgOptions::default());
    assert_eq!(drawings.len(), 1);
    let drawing = &drawings[0];
    // The box and the viewBox are the ink, in fixed staff spaces.
    assert_eq!(drawing.x, 2000);
    assert_eq!(drawing.y, 9950);
    assert_eq!(drawing.width, 8000);
    assert_eq!(drawing.height, 100);
    assert!(drawing.svg.contains("viewBox=\"2000 9950 8000 100\""));
    // Only the millimetre attributes use the page's spatium, at 3 decimals.
    let expected_width = f64::from(drawing.width) / 1024.0 * spatium_mm;
    let expected_height = f64::from(drawing.height) / 1024.0 * spatium_mm;
    assert!((header_mm(&drawing.svg, "width") - expected_width).abs() < 0.0011);
    assert!((header_mm(&drawing.svg, "height") - expected_height).abs() < 0.0011);
}

#[test]
fn the_default_page_keeps_its_exact_header() {
    // PageSpec::default is 121 sp x 170 sp at 1.75 mm: the millimetres and the
    // viewBox of the default output must not move by one byte.
    let svg = render_page(&DisplayList::new(0), &PageSpec::default());
    assert!(
        svg.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"211.750mm\" \
             height=\"297.500mm\" viewBox=\"0 0 123904 174080\">"
        ),
        "{svg}"
    );
}

#[test]
fn a_default_system_drawing_keeps_its_exact_header() {
    let mut list = DisplayList::new(0);
    list.set_system(0);
    list.push(DisplayItem::rect(
        ItemKind::StaffLine,
        2000,
        9950,
        8000,
        100,
    ));
    let drawings = render_systems(&list, &PageSpec::default(), &SvgOptions::default());
    assert_eq!(drawings.len(), 1);
    assert!(
        drawings[0].svg.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"13.672mm\" \
             height=\"0.171mm\" viewBox=\"2000 9950 8000 100\" data-staff-top=\"10000\">"
        ),
        "{}",
        drawings[0].svg
    );
}

#[test]
fn a_zoomed_layout_keeps_its_millimetres() {
    // Layout without pixel dimensions at zoom 2: `spatium_mm` doubles and the
    // page holds half the staff spaces, while the output scale does not move.
    let score = Score::default();
    let options = EngraveOptions {
        scale: 2.0,
        ..EngraveOptions::default()
    };
    let spec = PageSpec::from_score_with_options(&score, &options);
    assert_eq!(spec.spatium_mm, 2.0 * spec.display_spatium_mm);
    // Same attributes as before the millimetres followed the page: 1.75 mm.
    let width = spec.printable_width + 2 * spec.margin_left;
    assert_eq!(spec.page_width_mm(), f64::from(width) * 1.75 / 1024.0);
}
