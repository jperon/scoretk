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

//! Bar-line types drawn like `TDraw::draw(const BarLine*)` (4.7.4): dashed,
//! dotted, tick and short spans, and the vertical extent from
//! `TLayout::layoutBarLine` (`tlayout.cpp:1060-1062`).

use scoretk_core::model::{
    BarLine, BarLineType, ChordRest, Duration, Fraction, Measure, Part, Score, Segment,
    SegmentItem, SegmentType, Staff, StyleSettings, Track,
};
use scoretk_engrave::style::{SP, THIN_BARLINE_WIDTH};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

type Box4 = (i32, i32, i32, i32);

fn score_with_second_measure() -> Score {
    let mut score = Score::new();
    score.engraving.style = StyleSettings::for_version(4);
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::from_integer(index as i64), Fraction::ONE);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    score
}

fn staff_top(list: &scoretk_engrave::DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines")
        + scoretk_engrave::strokes::Strokes::default().staff_line_width / 2
}

fn bar_boxes(list: &scoretk_engrave::DisplayList) -> Vec<Box4> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(list))
        .collect()
}

fn measure0_end_bars(kind: BarLineType) -> (scoretk_engrave::DisplayList, i32) {
    let mut score = score_with_second_measure();
    score.measures[0].end_bar_line = kind;
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let top = staff_top(&page);
    (page, top)
}

#[test]
fn dashed_and_broken_draw_dash_segments_not_a_double_bar() {
    // `barlinedelete` measure 2: `<subtype>dashed</subtype>` is a single
    // thin stroke in the 4.7.4 reference, with a `DashLine` pen (FlatCap):
    // every dash is a thin filled rectangle. BROKEN is the same alias.
    for kind in [BarLineType::Dashed, BarLineType::Broken] {
        let (page, top) = measure0_end_bars(kind);
        let bars: Vec<Box4> = bar_boxes(&page)
            .into_iter()
            .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH)
            .collect();
        assert!(
            bars.len() > 2,
            "{kind:?}: a dashed bar is several dash segments, got {bars:?}"
        );
        // The first dash starts on the top line; full dashes have 4 pen
        // widths and are separated by 2 pen widths (`{4, 2}` Qt pattern).
        let first = bars
            .iter()
            .filter(|b| b.1 == top)
            .min_by_key(|b| b.0)
            .expect("dash at top");
        assert!(first.3 - first.1 <= 4 * THIN_BARLINE_WIDTH);
        let x = first.0;
        let mut ys: Vec<i32> = bars
            .iter()
            .filter(|b| b.0 == x && b.2 == x + THIN_BARLINE_WIDTH)
            .map(|b| b.1)
            .collect();
        ys.sort_unstable();
        assert!(ys.len() >= 3);
        let gap = ys[1] - (ys[0] + (first.3 - first.1));
        assert!(gap > 0, "dash segments must have a gap: {ys:?}");
        // Not a double bar: no full-height thin stroke next to the dashes.
        let near = x - 2 * THIN_BARLINE_WIDTH..=x + 2 * THIN_BARLINE_WIDTH;
        assert!(
            !bar_boxes(&page).iter().any(|b| {
                b.2 - b.0 == THIN_BARLINE_WIDTH
                    && b.3 - b.1 > 4 * THIN_BARLINE_WIDTH
                    && near.contains(&b.0)
            }),
            "{kind:?}: should not draw a second full-height bar"
        );
    }
}

#[test]
fn dotted_bar_draws_square_dots_separated_by_two_widths() {
    // `TDraw::draw(BarLine*)` `tdraw.cpp:736-741`: `PenStyle::DotLine`
    // FlatCap; reference SVG dasharray is `13.3333,26.6667` for a 13.33 pen.
    let (page, top) = measure0_end_bars(BarLineType::Dotted);
    let bars: Vec<Box4> = bar_boxes(&page)
        .into_iter()
        .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH)
        .collect();
    assert!(bars.len() > 4, "a dotted bar has several dots: {bars:?}");
    let first = bars
        .iter()
        .filter(|b| b.1 == top)
        .min_by_key(|b| b.0)
        .expect("first dot at top");
    assert_eq!(first.3 - first.1, THIN_BARLINE_WIDTH, "dot is square");
    let x = first.0;
    let mut ys: Vec<i32> = bars
        .iter()
        .filter(|b| b.0 == x && b.2 == x + THIN_BARLINE_WIDTH)
        .map(|b| b.1)
        .collect();
    ys.sort_unstable();
    assert_eq!(ys[1] - ys[0], 3 * THIN_BARLINE_WIDTH);
}

#[test]
fn tick_and_short_use_the_barline_h_span_presets() {
    // `dom/barline.h:41-48`: TICK1 from -1 to -7 => y1=-0.5sp,
    // y2=+0.5sp; SHORT1 from 2 to -2 => y1=1sp, y2=3sp.
    let tick = measure0_end_bars(BarLineType::Tick);
    let bars: Vec<Box4> = bar_boxes(&tick.0)
        .into_iter()
        .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH)
        .collect();
    let tick_bar = bars
        .iter()
        .find(|b| b.3 - b.1 < 2 * SP && b.1 < tick.1)
        .expect("tick bar");
    assert_eq!(tick_bar.1, tick.1 - SP / 2);
    assert_eq!(tick_bar.3, tick.1 + SP / 2);

    let short = measure0_end_bars(BarLineType::Short);
    let bars: Vec<Box4> = bar_boxes(&short.0)
        .into_iter()
        .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH)
        .collect();
    let short_bar = bars
        .iter()
        .find(|b| b.3 - b.1 == 2 * SP)
        .expect("short bar");
    assert_eq!(short_bar.1, short.1 + SP);
    assert_eq!(short_bar.3, short.1 + 3 * SP);
}

#[test]
fn explicit_span_offsets_shorten_a_normal_bar_in_a_segment() {
    // `barlinedelete` measure 7: a normal end bar with spanFromOffset=2 and
    // spanToOffset=-2, y1=1sp, y2=3sp.
    let mut score = score_with_second_measure();
    let measure_end = score.measures[0].end_tick();
    let mut bar_segment = Segment::new(SegmentType::EndBarLine, measure_end, 1);
    bar_segment.set_element(
        Track::from_raw(0),
        SegmentItem::BarLine(BarLine {
            kind: BarLineType::Normal,
            span_from: 2,
            span_to: -2,
            ..BarLine::default()
        }),
    );
    score.measures[0].add_segment(bar_segment);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let top = staff_top(&page);
    let bars: Vec<Box4> = bar_boxes(&page)
        .into_iter()
        .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH)
        .collect();
    let short = bars
        .iter()
        .filter(|b| b.3 - b.1 == 2 * SP)
        .collect::<Vec<_>>();
    assert_eq!(short.len(), 1, "one shortened bar: {bars:?}");
    assert_eq!(short[0].1, top + SP);
    assert_eq!(short[0].3, top + 3 * SP);
}

#[test]
fn double_dotted_and_double_short_keep_the_double_bar() {
    // No 4.7.4 equivalent (`TConv` has no such subtype): kept as a double bar.
    for kind in [BarLineType::DoubleDotted, BarLineType::DoubleShort] {
        let (page, top) = measure0_end_bars(kind);
        let full: Vec<Box4> = bar_boxes(&page)
            .into_iter()
            .filter(|b| b.2 - b.0 == THIN_BARLINE_WIDTH && b.1 == top)
            .collect();
        // Measure 0's double bar gives two thin strokes (plus the final bar
        // of measure 1, one thin + one thick).
        assert!(
            full.len() >= 3,
            "{kind:?}: expected two thin strokes at measure end, got {full:?}"
        );
    }
}
