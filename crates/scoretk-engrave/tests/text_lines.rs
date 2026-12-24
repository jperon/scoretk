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

//! Text lines: the `3x` of repeat bars, the line and hook of the 4.7.4
//! witnesses, and the style geometry (`textLinePosAbove`, `textLineHookHeight`,
//! `textLineMinDistance`, `textLineDash*`).

use scoretk_core::model::{
    ChordRest, Fraction, HookType, Measure, Part, Placement, RichText, Score, Segment, SegmentItem,
    SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, TextLineInfo, TextLineStyle, Track,
};
use scoretk_engrave::style::{SP, THIN_BARLINE_WIDTH};
use scoretk_engrave::{
    omitted_elements, DisplayItem, DisplayList, EngraveOptions, Engraver, Geometry, ItemKind,
    PageSpec,
};
use scoretk_musescore_import::{read::read_score, MsczContainer};

/// Tolerance of the criterion: 0.2 sp.
const TOL: i32 = SP / 5;

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read")
}

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn bbox(list: &DisplayList, item: &DisplayItem) -> Option<(i32, i32, i32, i32)> {
    item.bbox(list)
}

fn staff_tops(list: &DisplayList) -> Vec<i32> {
    let lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .collect();
    let mut tops: Vec<i32> = lines
        .iter()
        .copied()
        .filter(|&y| !lines.iter().any(|&other| (other - (y - SP)).abs() < 20))
        .collect();
    tops.sort_unstable();
    tops.dedup();
    tops
}

/// Staff top immediately above `y` (smallest top `>= y` for an item above the
/// staff).
fn top_above(tops: &[i32], y: i32) -> i32 {
    tops.iter()
        .copied()
        .filter(|&top| top >= y)
        .min()
        .or_else(|| tops.iter().copied().min())
        .expect("staff top")
}

/// Bar-line rectangles as `(x, y, width, height)`.
fn bars(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .collect()
}

fn line_beams(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::TextLine && matches!(item.geometry, Geometry::Beam { .. })
        })
        .filter_map(|item| bbox(list, item))
        .collect()
}

fn line_rects(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::TextLine && matches!(item.geometry, Geometry::Rect { .. })
        })
        .filter_map(|item| bbox(list, item))
        .collect()
}

/// Union boxes of the text runs (`Geometry::Text`), in x order: glyphs of one
/// run are separated by less than two staff spaces.
fn text_runs(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    let boxes: Vec<(i32, i32, i32, i32)> = list
        .items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::TextLine && matches!(item.geometry, Geometry::Text { .. })
        })
        .filter_map(|item| bbox(list, item))
        .collect();
    // One row per staff line: glyphs whose vertical boxes overlap.
    let mut rows: Vec<Vec<(i32, i32, i32, i32)>> = Vec::new();
    for glyph in boxes {
        if let Some(row) = rows.iter_mut().find(|row| {
            row.first()
                .is_some_and(|&(_, ry0, _, ry1)| glyph.1 <= ry1 && glyph.3 >= ry0)
        }) {
            row.push(glyph);
        } else {
            rows.push(vec![glyph]);
        }
    }
    let mut runs: Vec<(i32, i32, i32, i32)> = Vec::new();
    for mut row in rows {
        row.sort_by_key(|&(x0, _, _, _)| x0);
        let mut current: Option<(i32, i32, i32, i32)> = None;
        for (x0, y0, x1, y1) in row {
            match &mut current {
                Some(run) if x0 - run.2 <= 2 * SP => {
                    run.1 = run.1.min(y0);
                    run.2 = run.2.max(x1);
                    run.3 = run.3.max(y1);
                }
                _ => {
                    if let Some(run) = current.replace((x0, y0, x1, y1)) {
                        runs.push(run);
                    }
                }
            }
        }
        if let Some(run) = current {
            runs.push(run);
        }
    }
    runs
}

fn near(actual: i32, expected: i32, what: &str) {
    assert!(
        (actual - expected).abs() <= TOL,
        "{what}: {actual} != {expected} (±{TOL})"
    );
}

#[test]
fn repeat65_draws_only_the_3x_at_the_repeat_bar() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/repeat65.mscx"));
    let list = engrave(&score);
    let runs = text_runs(&list);
    assert_eq!(runs.len(), 1, "one text run: {runs:?}");
    let (x0, y0, x1, y1) = runs[0];
    // No visible line: lineVisible 0, the text alone is drawn.
    assert!(line_beams(&list).is_empty());
    assert!(line_rects(&list).is_empty());
    let center_x = (x0 + x1) / 2;
    let center_y = (y0 + y1) / 2;
    // Reference SVG: the `3x` of `endTextAlign center,center` is centered
    // 1.880 sp left of the thin stroke of the end-repeat bar.
    let all_bars = bars(&list);
    let thin = *all_bars
        .iter()
        .filter(|&&(x, y, w, _)| {
            (w - THIN_BARLINE_WIDTH).abs() <= 2 && x > center_x && (y - center_y).abs() <= 5 * SP
        })
        .min_by_key(|&&(x, _, _, _)| x)
        .expect("end-repeat thin bar");
    near(
        center_x - (thin.0 + thin.2 / 2),
        -1880 * SP / 1000,
        "3x horizontal offset to the repeat bar",
    );
    // Reference: ink centre 1.486 sp above the staff top line.
    let top = top_above(&staff_tops(&list), center_y);
    near(center_y - top, -1522, "3x vertical offset to the staff top");
    // The drawn line is no longer reported as omitted.
    let losses = omitted_elements(&score, &EngraveOptions::default()).losses;
    assert!(
        losses.iter().all(|loss| loss.item != "text-line"),
        "the 3x line is drawn"
    );
}

#[test]
fn repeat66_draws_the_3x_on_both_systems_at_the_repeat_bar() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/repeat66.mscx"));
    let list = engrave(&score);
    let runs = text_runs(&list);
    assert_eq!(runs.len(), 2, "two `3x` runs: {runs:?}");
    let thin_bars = bars(&list)
        .into_iter()
        .filter(|&(_, _, w, _)| (w - THIN_BARLINE_WIDTH).abs() <= 2)
        .collect::<Vec<_>>();
    let tops = staff_tops(&list);
    for (x0, y0, x1, y1) in runs {
        let center_x = (x0 + x1) / 2;
        let center_y = (y0 + y1) / 2;
        let thin = *thin_bars
            .iter()
            .filter(|&&(x, y, _, _)| x > center_x && (y - center_y).abs() <= 5 * SP)
            .min_by_key(|&&(x, _, _, _)| x)
            .expect("end-repeat thin bar");
        near(
            center_x - (thin.0 + thin.2 / 2),
            -1880 * SP / 1000,
            "3x horizontal offset to the repeat bar",
        );
        let top = top_above(&tops, center_y);
        near(center_y - top, -1522, "3x vertical offset to the staff top");
    }
}

#[test]
fn mmrest_draws_its_line_to_the_system_bar_with_the_segment_offsets() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/mmrest.mscx"));
    let list = engrave(&score);
    let runs = text_runs(&list);
    assert_eq!(runs.len(), 1, "one begin text: {runs:?}");
    let beams = line_beams(&list);
    assert_eq!(beams.len(), 1, "one horizontal line: {beams:?}");
    let hooks = line_rects(&list);
    assert_eq!(hooks.len(), 1, "endHookType 1 draws one hook: {hooks:?}");
    let (bx0, by0, bx1, by1) = beams[0];
    let axis = (by0 + by1) / 2;
    let tops = staff_tops(&list);
    let top = top_above(&tops, axis);
    // Reference: the line clears the MMRest number by 0.7 sp, at -3.227 sp.
    near(axis - top, -3304, "axis above the MMRest number");

    let bar = bars(&list)
        .into_iter()
        .filter(|&(x, y, w, _)| {
            (w - THIN_BARLINE_WIDTH).abs() <= 2 && x > bx1 && (y - axis).abs() <= 5 * SP
        })
        .min_by_key(|&(x, _, _, _)| x)
        .expect("end bar of the system");
    // Reference: bar left edge - 1 sp + off2.x (0.1064 sp).
    let off2 = 109;
    near(
        bx1 - bar.0,
        -SP + off2,
        "line end offset from the system bar",
    );
    // The start is the chord/rest segment of the MMRest, 1.25 sp after the
    // bar, and the line begins after the text and the 0.5 sp gap.
    let start_bar = bars(&list)
        .into_iter()
        .filter(|&(x, y, w, _)| {
            (w - THIN_BARLINE_WIDTH).abs() <= 2 && x < bx0 && (y - axis).abs() <= 5 * SP
        })
        .max_by_key(|&(x, _, _, _)| x)
        .expect("bar before the MMRest");
    near(bx0 - start_bar.0, 5160, "line start offset from its bar");
    let gap = bx0 - runs[0].2;
    assert!(
        (gap - SP / 2).abs() <= 20,
        "gap between text and line: {gap}"
    );
}

#[test]
fn part_textlines_draws_its_texts_lines_and_hooks() {
    let score = witness(include_bytes!(
        "../../../tests/corpus/v4/part-textlines.mscx"
    ));
    let list = engrave(&score);
    let runs = text_runs(&list);
    assert_eq!(runs.len(), 3, "three text lines: {runs:?}");
    let beams = line_beams(&list);
    assert_eq!(beams.len(), 3, "one line each: {beams:?}");
    let hooks = line_rects(&list);
    assert_eq!(hooks.len(), 3, "endHookType 1 each: {hooks:?}");
    let tops = staff_tops(&list);
    let thin_bars: Vec<_> = bars(&list)
        .into_iter()
        .filter(|&(_, _, w, _)| (w - THIN_BARLINE_WIDTH).abs() <= 2)
        .collect();
    for (bx0, by0, bx1, by1) in &beams {
        let axis = (by0 + by1) / 2;
        let top = top_above(&tops, axis);
        // Reference: `textLineHookHeight` 1.5 sp + `textLineMinDistance` 0.7
        // sp + half the staff line = -2.255 sp from the top line.
        near(axis - top, -2309, "text line axis above the staff");
        let bar = *thin_bars
            .iter()
            .filter(|&&(x, y, _, _)| x > *bx1 && (y - axis).abs() <= 5 * SP)
            .min_by_key(|&&(x, _, _, _)| x)
            .expect("bar ending the line");
        // `SLine::linePos(Grip::END)` ends one spatium before the bar.
        near(*bx1 - bar.0, -SP, "line end before the bar");
        let hook = hooks
            .iter()
            .find(|&&(hx0, _, hx1, _)| ((hx0 + hx1) / 2 - bx1).abs() <= 4)
            .expect("end hook");
        near(hook.3 - axis, 1536, "hook height 1.5 sp");
        let run = runs
            .iter()
            .filter(|&&(_, _, rx1, _)| rx1 <= *bx0)
            .max_by_key(|&&(rx1, _, _, _)| rx1)
            .expect("begin text");
        let gap = *bx0 - run.2;
        assert!((gap - SP / 2).abs() <= 20, "text gap: {gap}");
    }
    // The String text line is on the same staff as Staff/1 and uses the same
    // height; the second staff repeats it (`Staff/2`).
    let axes: Vec<i32> = beams.iter().map(|&(_, y0, _, y1)| (y0 + y1) / 2).collect();
    for axis in &axes {
        let top = top_above(&tops, *axis);
        near(
            *axis - top,
            -2309,
            "all three lines clear the staff by the hook",
        );
    }
}

#[test]
fn a_dashed_below_line_is_dashed_and_below_the_staff() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..2i64 {
        let tick = Fraction::new(index, 1);
        let mut measure = Measure::new(index as usize, tick, Fraction::new(1, 1));
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    let info = TextLineInfo {
        placement: Placement::Below,
        line_style: TextLineStyle::Dashed,
        begin_text: Some(RichText::new("cresc.")),
        end_hook: HookType::Hook90,
        ..TextLineInfo::default()
    };
    let mut spanner = Spanner::new(
        SpannerType::TextLine,
        SpannerAnchor::new(Fraction::ZERO, Track::from_raw(0)),
        SpannerAnchor::new(Fraction::new(1, 1), Track::from_raw(0)),
    );
    spanner.text_line = Some(info);
    score.add_spanner(spanner);
    let list = engrave(&score);
    let beams = line_beams(&list);
    assert!(
        beams.len() > 1,
        "a dashed line has several strokes: {beams:?}"
    );
    let top = staff_tops(&list)[0];
    let axis = (beams[0].1 + beams[0].3) / 2;
    assert!(
        axis > top + 3 * SP,
        "placed below the staff: axis {axis}, top {top}"
    );
    let hooks = line_rects(&list);
    assert_eq!(hooks.len(), 1, "one end hook");
    assert!(
        hooks[0].3 <= axis,
        "below, the hook points up towards the staff"
    );
}

/// The line's italic font, or an italic markup, selects the drawn face
/// (`textLineFontStyle` normal, `styledef.cpp:1452`).
#[test]
fn an_italic_text_line_draws_the_italic_face() {
    let mut score = witness(include_bytes!(
        "../../../tests/corpus/v4/part-textlines.mscx"
    ));
    let faces = |score: &Score| -> Vec<bool> {
        engrave(score)
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::TextLine)
            .filter_map(|item| match item.geometry {
                Geometry::Text { italic, .. } => Some(italic),
                _ => None,
            })
            .collect()
    };
    let upright = faces(&score);
    assert!(!upright.is_empty() && upright.iter().all(|italic| !italic));
    for spanner in &mut score.spanners {
        if let Some(info) = spanner.text_line.as_mut() {
            info.begin_font.italic = true;
        }
    }
    let italic = faces(&score);
    assert_eq!(italic.len(), upright.len());
    assert!(italic.iter().all(|&italic| italic));
}
