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

//! Vertical autoplace of measure numbers (`systemlayout.cpp:1280-1287`,
//! `autoplace.cpp:128-200`): a text line pushes a number away, a number with
//! no obstacle stays on its style baseline, and a staff text placed after the
//! number avoids it because the number joins the staff skyline.

use scoretk_core::model::{
    Annotation, ChordRest, Fraction, LineSegmentOffsets, Measure, Part, RichText, Score, Segment,
    SegmentItem, SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, StaffText, TextLineInfo,
    Track, UserOffset,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn one_measure() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    score.engraving.style.set_value("showMeasureNumberOne", "1");
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

fn union(list: &DisplayList, kind: ItemKind) -> (i32, i32, i32, i32) {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(list))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("items of kind")
}

fn number_baseline(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Text)
        .find_map(|item| match item.geometry {
            Geometry::Text { y, .. } => Some(y),
            _ => None,
        })
        .expect("measure number")
}

#[test]
fn a_text_line_pushes_the_number_above_it() {
    let mut score = one_measure();
    let plain = engrave(&score);
    let plain_baseline = number_baseline(&plain) - staff_top(&plain);
    assert_eq!(plain_baseline, -2 * SP);

    let info = TextLineInfo {
        line_visible: false,
        begin_text: Some(RichText::new("3x")),
        // Move the begin text from the first segment (right of the measure
        // header) back over the measure number at the bar line.
        segment_offsets: Some(LineSegmentOffsets {
            offset: (-5.5, 0.0),
            off2: (0.0, 0.0),
        }),
        ..TextLineInfo::default()
    };
    let mut spanner = Spanner::new(
        SpannerType::TextLine,
        SpannerAnchor::new(Fraction::ZERO, Track::from_raw(0)),
        SpannerAnchor::new(Fraction::new(1, 1), Track::from_raw(0)),
    );
    spanner.text_line = Some(info);
    score.add_spanner(spanner);

    let blocked = engrave(&score);
    let blocked_baseline = number_baseline(&blocked) - staff_top(&blocked);
    assert!(
        blocked_baseline < plain_baseline - SP / 4,
        "the text line must lift the number: {blocked_baseline} vs {plain_baseline}"
    );
    let number = union(&blocked, ItemKind::Text);
    let line = union(&blocked, ItemKind::TextLine);
    // `autoplaceMeasureElement` keeps `measureNumberMinDistance` (0.5 sp)
    // between the number's bottom and the obstacle's top.
    let gap = line.1 - number.3;
    assert!(
        (gap - SP / 2).abs() <= 4,
        "number bottom must clear the text line by 0.5 sp: gap {gap}"
    );
}

#[test]
fn a_number_without_obstacle_stays_on_its_baseline() {
    let score = one_measure();
    let list = engrave(&score);
    let top = staff_top(&list);
    assert_eq!(number_baseline(&list) - top, -2 * SP);
    let baseline = number_baseline(&list);
    let number = union(&list, ItemKind::Text);
    assert!(number.1 < baseline && baseline <= number.3);
}

#[test]
fn a_staff_text_placed_after_avoids_the_number() {
    let mut score = one_measure();
    let number_plain = union(&engrave(&score), ItemKind::Text);
    let segment = score.measures[0]
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
        .expect("rest segment");
    segment.add_annotation(
        Track::from_raw(0),
        Annotation::StaffText(StaffText::new("Staff")),
    );
    // Shift the staff text left from the first segment onto the measure
    // number at the bar line.
    segment.annotations.last_mut().expect("annotation").offset =
        Some(UserOffset { x: -6.0, y: 0.0 });
    let list = engrave(&score);
    let number = union(&list, ItemKind::Text);
    let text = union(&list, ItemKind::StaffText);
    assert_eq!(
        number, number_plain,
        "the staff text must not move the number"
    );
    // The staff text is placed after the number and autoplaces above it.
    assert!(
        text.3 <= number.1 - SP / 2 + 4,
        "staff text must clear the number: text bottom {} vs number top {}",
        text.3,
        number.1
    );
}
