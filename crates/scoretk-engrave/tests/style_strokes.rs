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

//! Stroke widths and beam lengths read from the score style: a 3.x file, a
//! 4.x file, an explicit `<Style>` value and a reduced staff.

use scoretk_core::model::Score;
use scoretk_engrave::strokes::Strokes;
use scoretk_engrave::{DisplayList, EngraveOptions, Engraver, Geometry, ItemKind, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn score(version: &str, style: &str) -> Score {
    let mscx = format!(
        r#"<museScore version="{version}"><Score>{style}
        <Part><Staff id="1"/></Part>
        <Staff id="1"><Measure><voice><Chord>
          <durationType>quarter</durationType>
          <Note><pitch>67</pitch></Note>
        </Chord></voice></Measure></Staff>
        </Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    read_score(&container).expect("score")
}

fn render(score: &Score, options: &EngraveOptions) -> DisplayList {
    Engraver::from_score_with_options(score, options)
        .expect("engrave")
        .page(0)
}

fn staff_line_height(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { h, .. } if item.kind == ItemKind::StaffLine => Some(h),
            _ => None,
        })
        .expect("staff line")
}

fn stem_rect(list: &DisplayList) -> (i32, i32) {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } if item.kind == ItemKind::Stem => Some((x, w)),
            _ => None,
        })
        .expect("stem")
}

fn head_right(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(list))
        .expect("notehead")
        .2
}

#[test]
fn legacy_3x_file_reads_the_inherited_stem_and_staff_line_widths() {
    let score = score("3.01", "");
    assert_eq!(score.engraving.style.stem_width_sp, 0.13);
    assert_eq!(score.engraving.style.staff_line_width_sp, 0.08);
    let list = render(&score, &EngraveOptions::default());
    let strokes = Strokes::from_style(&score.engraving.style);
    assert_eq!(stem_rect(&list).1, strokes.stem_width);
    assert_eq!(staff_line_height(&list), strokes.staff_line_width);
    // `tlayout.cpp:5143-5215`: an up stem ends on the head's right edge.
    let (stem_x, stem_w) = stem_rect(&list);
    assert_eq!(stem_x + stem_w, head_right(&list));
}

#[test]
fn v4_file_keeps_the_4_7_4_stroke_widths() {
    let score = score("4.00", "");
    let list = render(&score, &EngraveOptions::default());
    let strokes = Strokes::default();
    assert_eq!(stem_rect(&list).1, strokes.stem_width);
    assert_eq!(staff_line_height(&list), strokes.staff_line_width);
    assert_eq!(stem_rect(&list).0 + stem_rect(&list).1, head_right(&list));
}

#[test]
fn an_explicit_style_stroke_width_wins() {
    let score = score(
        "3.01",
        "<Style><stemWidth>0.2</stemWidth><staffLineWidth>0.15</staffLineWidth></Style>",
    );
    let list = render(&score, &EngraveOptions::default());
    assert_eq!(stem_rect(&list).1, (0.2 * f64::from(SP)).round() as i32);
    assert_eq!(
        staff_line_height(&list),
        (0.15 * f64::from(SP)).round() as i32
    );
}

#[test]
fn a_reduced_staff_scales_the_stroke_widths() {
    let score = score("4.00", "");
    let options = EngraveOptions {
        part_mag_percent: vec![(0, 60)],
        ..EngraveOptions::default()
    };
    let list = render(&score, &options);
    let mag = EngraveOptions::mag_fixed(60);
    let strokes = Strokes::default();
    let expected_stem = i64::from(strokes.stem_width) * i64::from(mag) / 1024;
    let expected_line = i64::from(strokes.staff_line_width) * i64::from(mag) / 1024;
    assert!((i64::from(stem_rect(&list).1) - expected_stem).abs() <= 1);
    assert!((i64::from(staff_line_height(&list)) - expected_line).abs() <= 1);
    assert!((stem_rect(&list).0 + stem_rect(&list).1 - head_right(&list)).abs() <= 1);
}
