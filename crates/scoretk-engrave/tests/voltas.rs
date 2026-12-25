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

//! Volta brackets: closed and open hooks, a split across systems, consecutive
//! voltas sharing a height, the style defaults and the 4.7.4 witness geometry.

use scoretk_core::model::{
    ChordRest, Clef, ClefType, Fraction, KeySig, Measure, Part, Score, Segment, SegmentItem,
    SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, TimeSig, Track, VoltaInfo,
};
use scoretk_engrave::style::{SP, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH};
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn header(measure: &mut Measure) {
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(track, SegmentItem::KeySig(KeySig::new(Default::default())));
    measure.add_segment(key);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(1, 1)));
    measure.add_segment(time);
}

fn rest_measure(number: usize) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::new(1, 1));
    header(&mut measure);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    measure
}

fn score_with_measures(count: usize) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for number in 0..count {
        score.add_measure(rest_measure(number));
    }
    score
}

fn volta(score: &mut Score, text: &str, start: i64, end: i64, closed: bool) {
    let mut spanner = Spanner::new(
        SpannerType::Volta,
        SpannerAnchor::new(Fraction::new(start, 1), Track::from_raw(0)),
        SpannerAnchor::new(Fraction::new(end, 1), Track::from_raw(0)),
    );
    spanner.text = Some(text.to_owned());
    spanner.volta = Some(VoltaInfo {
        endings: vec![1],
        closed,
    });
    score.add_spanner(spanner);
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::default())
        .expect("engrave")
        .page(0)
}

fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .expect("staff line")
}

/// Horizontal brackets `(x, y, w, h)`: kind Volta, wide and thin.
fn brackets(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } if w > SP / 2 && h < SP / 4 => Some((x, y, w, h)),
            _ => None,
        })
        .collect()
}

/// Vertical hooks `(x, y, w, h)`: kind Volta, narrow and tall.
fn hooks(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } if w <= SP / 4 && h >= SP / 2 => Some((x, y, w, h)),
            _ => None,
        })
        .collect()
}

fn texts(list: &DisplayList) -> Vec<&DisplayItem> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .collect()
}

fn near(actual: i32, expected: i32, width: i32) {
    assert!(
        (actual - expected).abs() <= width,
        "{actual} != {expected} (±{width})"
    );
}

#[test]
fn a_closed_volta_has_both_hooks_a_bold_label_and_the_style_geometry() {
    let mut score = score_with_measures(2);
    volta(&mut score, "1.", 0, 2, true);
    let list = page(&score);
    let spec = PageSpec::default();
    let lines = brackets(&list);
    assert_eq!(lines.len(), 1);
    let line = lines[0];
    let hook_list = hooks(&list);
    assert_eq!(hook_list.len(), 2, "closed: left and right hooks");
    let top = staff_top(&list);
    assert_eq!(line.3, spec.volta_line_width);
    assert_eq!(hook_list[0].2, spec.volta_line_width);
    assert_eq!(hook_list[0].3, spec.volta_hook);
    assert_eq!(hook_list[1].3, spec.volta_hook);
    // Hooks hang down from the horizontal line, at both ends.
    near(hook_list[0].1, line.1 + line.3 / 2, 1);
    near(hook_list[1].1, line.1 + line.3 / 2, 1);
    near(hook_list[0].0 + hook_list[0].2 / 2, line.0, 1);
    near(hook_list[1].0 + hook_list[1].2 / 2, line.0 + line.2, 1);
    let glyphs = texts(&list);
    assert!(!glyphs.is_empty(), "the label is drawn");
    for glyph in &glyphs {
        match glyph.geometry {
            Geometry::Text { bold, .. } => assert!(bold, "voltaFontStyle is bold"),
            _ => unreachable!(),
        }
    }
    let baseline = glyphs[0].origin().1 - top;
    let axis = line.1 + line.3 / 2 - top;
    near(baseline - axis, spec.volta_offset_y, 1);
    let pen_x = glyphs[0].origin().0;
    near(pen_x - line.0, spec.volta_offset_x, 2);
}

#[test]
fn an_open_volta_keeps_its_right_end_without_a_hook() {
    let mut score = score_with_measures(2);
    volta(&mut score, "2.", 0, 1, false);
    let list = page(&score);
    assert_eq!(brackets(&list).len(), 1);
    let hook_list = hooks(&list);
    assert_eq!(hook_list.len(), 1, "open: opening hook only");
    let line = brackets(&list)[0];
    assert!(hook_list[0].0 + hook_list[0].2 / 2 <= line.0 + 1);
}

#[test]
fn a_volta_split_by_a_system_has_a_hook_only_at_its_actual_ends() {
    let mut score = score_with_measures(3);
    score.measures[0].line_break = true;
    volta(&mut score, "1.", 0, 3, true);
    let list = page(&score);
    let lines = brackets(&list);
    assert_eq!(lines.len(), 2, "one bracket per system");
    let hook_list = hooks(&list);
    assert_eq!(hook_list.len(), 2, "opening hook, then closing hook");
    // First system: BEGIN segment, left hook only.
    let first_left = hook_list
        .iter()
        .filter(|hook| (hook.0 + hook.2 / 2 - lines[0].0).abs() <= 2)
        .count();
    assert_eq!(first_left, 1);
    assert_eq!(
        hook_list
            .iter()
            .filter(|hook| (hook.0 + hook.2 / 2 - (lines[0].0 + lines[0].2)).abs() <= 2)
            .count(),
        0,
        "a continuing segment has no right hook"
    );
    // Second system: END segment, no left hook, closing hook.
    assert_eq!(
        hook_list
            .iter()
            .filter(|hook| (hook.0 + hook.2 / 2 - lines[1].0).abs() <= 2)
            .count(),
        0,
        "a continuation does not repeat the begin hook"
    );
    assert_eq!(
        hook_list
            .iter()
            .filter(|hook| (hook.0 + hook.2 / 2 - (lines[1].0 + lines[1].2)).abs() <= 2)
            .count(),
        1
    );
    let baselines: Vec<i32> = texts(&list).iter().map(|item| item.origin().1).collect();
    assert_eq!(
        baselines
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        1,
        "only the system where the volta starts is labelled"
    );
}

#[test]
fn consecutive_voltas_of_one_staff_share_the_outermost_height() {
    let mut pair = score_with_measures(3);
    volta(&mut pair, "1.", 0, 1, true);
    volta(&mut pair, "2. (skip)", 1, 2, false);
    let pair_list = page(&pair);
    let pair_lines = brackets(&pair_list);
    assert_eq!(pair_lines.len(), 2);
    let pair_axis: Vec<i32> = pair_lines.iter().map(|line| line.1 + line.3 / 2).collect();
    assert_eq!(pair_axis[0], pair_axis[1], "aligned to the same height");

    // The second volta alone, with the same descender text, already sits at
    // this outermost y: the first one was lifted to match it.
    let mut solo = score_with_measures(3);
    volta(&mut solo, "2. (skip)", 1, 2, false);
    let solo_list = page(&solo);
    let solo_line = brackets(&solo_list)[0];
    let solo_axis = solo_line.1 + solo_line.3 / 2;
    assert_eq!(pair_axis[1], solo_axis);
}

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read")
}

type Line = (i32, i32, i32, i32); // x, y (centre), w, h
type Hook = (i32, i32, i32, i32); // x (centre), y, w, h

fn lines_of(list: &DisplayList) -> Vec<Line> {
    brackets(list)
        .into_iter()
        .map(|(x, y, w, h)| (x, y + h / 2, w, h))
        .collect()
}

fn hooks_of(list: &DisplayList) -> Vec<Hook> {
    hooks(list)
        .into_iter()
        .map(|(x, y, w, h)| (x + w / 2, y, w, h))
        .collect()
}

fn bar_strokes(list: &DisplayList) -> Vec<(i32, i32)> {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, h, .. } if item.kind == ItemKind::BarLine && h >= SP => {
                Some((x, w))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn legacy_repeat06_reads_the_1_9_hook_style_and_places_ends_on_its_bars() {
    let score = witness(include_bytes!("../../../tests/corpus/v3/repeat06.mscx"));
    assert_eq!(score.engraving.style.volta_hook_sp, 1.9);
    assert_eq!(score.engraving.style.volta_line_width_sp, 0.1);
    assert_eq!(score.engraving.style.volta_offset_x_sp, 0.5);
    assert_eq!(score.engraving.style.volta_offset_y_sp, 1.9);
    let list = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let lines = lines_of(&list);
    let hooks = hooks_of(&list);
    assert_eq!(lines.len(), 2);
    assert_eq!(hooks.len(), 4, "two closed voltas");
    for line in &lines {
        assert_eq!(line.3, 102, "0.1 sp line");
        for hook in &hooks {
            assert_eq!(hook.2, 102);
            assert_eq!(hook.3, 1946, "1.9 sp hook (rounded from 1.9 * 1024)");
        }
    }
    let bars = bar_strokes(&list);
    // A 3.01 file: `barWidth` 0.16 sp (`legacy-style-defaults-v3.mss`).
    let thin_width = (score.engraving.style.bar_width_sp * SP as f64).round() as i32;
    // Start: half a line width left of the bar-line right edge.
    for (index, line) in lines.iter().enumerate() {
        let start_bar = bars
            .iter()
            .copied()
            .filter(|&(x, w)| ((x + w) - line.0).abs() < 200)
            .min_by_key(|&(x, w)| ((x + w) - line.0).abs())
            .expect("bar before the volta");
        near(line.0 - (start_bar.0 + start_bar.1), -51, 1);
        let end = line.0 + line.2;
        if index == 0 {
            // A repeat bar: the bracket ends half a line width before its
            // thin stroke's centre less half the bar stroke.
            let thin = bars
                .iter()
                .copied()
                .filter(|&(x, w)| w == thin_width && x + w / 2 >= end - 1 && x + w / 2 - end < 200)
                .min_by_key(|&(x, _)| x)
                .expect("thin stroke of the end repeat");
            near(end - (thin.0 + thin.1 / 2), 51 - thin_width / 2, 1);
        } else {
            // A normal bar: bar left edge plus half a line width.
            let bar_left = bars
                .iter()
                .copied()
                .filter(|&(x, w)| w == thin_width && (end - x).abs() < 200)
                .min_by_key(|&(x, _)| (end - x).abs())
                .expect("closing bar");
            near(end - bar_left.0, 51, 1);
        }
    }
    let _ = THICK_BARLINE_WIDTH;
}

#[test]
fn repeat68_places_the_open_bracket_at_the_style_and_staff_horizon() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/repeat68.mscx"));
    assert_eq!(score.engraving.style.volta_hook_sp, 2.2);
    let list = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let lines = lines_of(&list);
    assert_eq!(lines.len(), 1);
    let top = staff_top(&list);
    // MuseScore 4.7.4 SVG of repeat68: axis -3.711 sp, hook 2.2 sp,
    // line 0.11 sp; the label is open (no right hook).
    near(lines[0].1 - top, -3800, 102);
    assert_eq!(lines[0].3, 113);
    let hooks = hooks_of(&list);
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0].2, 113);
    near(hooks[0].3, 2253, 1);
    let bars = bar_strokes(&list);
    let last_right = bars.iter().map(|&(x, w)| x + w).max().expect("final bar");
    near(lines[0].0 + lines[0].2, last_right - 56, 1);
}

#[test]
fn repeat68_tempo_clears_the_volta_bracket() {
    // `SystemLayout::layoutSystemElements` (`systemlayout.cpp:1328-1338`)
    // lays the voltas out before the rehearsal marks and tempo texts, so the
    // metronome marking of measure 1 autoplaces above the bracket instead of
    // being overprinted by it.
    let score = witness(include_bytes!("../../../tests/corpus/v4/repeat68.mscx"));
    let list = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let bracket_top = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, y0, _, _)| y0)
        .min()
        .expect("volta ink");
    let tempo_bottom = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Tempo)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, _, y1)| y1)
        .max()
        .expect("tempo ink");
    assert!(
        tempo_bottom < bracket_top,
        "the tempo ink must end above the volta bracket: tempo bottom {tempo_bottom}, bracket top {bracket_top}"
    );
}

#[test]
fn repeat66_ends_its_voltas_on_the_repeat_bar_and_the_system_end() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/repeat66.mscx"));
    let list = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let lines = lines_of(&list);
    assert_eq!(lines.len(), 4, "two systems, two voltas each");
    let hooks = hooks_of(&list);
    assert_eq!(hooks.len(), 8);
    for hook in &hooks {
        assert_eq!(hook.2, 113);
        assert_eq!(hook.3, 2253);
    }
    let bars = bar_strokes(&list);
    // First system: volta 1 starts on a normal bar, ends on a repeat bar;
    // volta 2 starts after the repeat bar and ends at the system end.
    let first = lines[0];
    let start_bar = bars
        .iter()
        .copied()
        .filter(|&(x, w)| ((x + w) - first.0).abs() < 200)
        .min_by_key(|&(x, w)| ((x + w) - first.0).abs())
        .unwrap();
    near(first.0 - (start_bar.0 + start_bar.1), -56, 1);
    let first_end = first.0 + first.2;
    let thin = bars
        .iter()
        .copied()
        .filter(|&(x, w)| {
            w == THIN_BARLINE_WIDTH && x + w / 2 >= first_end - 1 && x + w / 2 - first_end < 200
        })
        .min_by_key(|&(x, _)| x)
        .unwrap();
    near(first_end - (thin.0 + thin.1 / 2), -36, 1);
    let second = lines[1];
    let thick = bars
        .iter()
        .copied()
        .filter(|&(x, w)| ((x + w) - second.0).abs() < 200)
        .min_by_key(|&(x, w)| ((x + w) - second.0).abs())
        .unwrap();
    assert_eq!(thick.1, THICK_BARLINE_WIDTH);
    near(second.0 - (thick.0 + thick.1), -56, 1);
    let system_end = bars
        .iter()
        .map(|&(x, w)| x + w)
        .filter(|&right| (right - (second.0 + second.2)).abs() < 200)
        .min_by_key(|&right| (right - (second.0 + second.2)).abs())
        .unwrap();
    near(second.0 + second.2 - system_end, -56, 1);
}
