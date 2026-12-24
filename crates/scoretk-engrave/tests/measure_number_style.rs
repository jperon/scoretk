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

//! Measure-number selection rules (`measure.cpp:556-625`) driven by the style
//! keys `showMeasureNumber`, `showMeasureNumberOne`, `measureNumberInterval`,
//! `measureNumberSystem`, and per-measure `<measureNumberMode>`.

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Measure, MeasureNumberMode, Part, Score, Segment, SegmentItem,
    SegmentType, Staff, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec, SP};

fn score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut tick = Fraction::ZERO;
    let whole = Fraction::new(1, 1);
    for index in 0..12 {
        let mut measure = Measure::new(index, tick, whole);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(segment);
        if matches!(index, 2 | 5 | 8) {
            measure.line_break = true;
        }
        score.add_measure(measure);
        tick += whole;
    }
    score
}

/// Text runs of the page, split when the x gap exceeds two staff spaces.
fn labels(score: &Score) -> Vec<String> {
    let spec = PageSpec {
        printable_width: 400 * SP,
        ..PageSpec::from_score(score)
    };
    let page = Engraver::new(score, spec).expect("engrave").page(0);
    let mut chars: Vec<(i32, i32, char)> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Text)
        .filter_map(|item| match item.geometry {
            Geometry::Text {
                codepoint, x, y, ..
            } => Some((y, x, char::from_u32(u32::from(codepoint))?)),
            _ => None,
        })
        .collect();
    chars.sort_by_key(|&(y, x, _)| (y, x));
    let mut runs: Vec<String> = Vec::new();
    let mut start_y = i32::MIN;
    let mut last_x = i32::MIN;
    for (y, x, c) in chars {
        if runs.is_empty() || y != start_y || x - last_x > 2 * SP {
            runs.push(String::new());
            start_y = y;
        }
        if let Some(run) = runs.last_mut() {
            run.push(c);
        }
        last_x = x;
    }
    runs
}

fn set(score: &mut Score, name: &str, value: &str) {
    score.engraving.style.set_value(name, value);
}

#[test]
fn default_draws_each_system_start_except_measure_one() {
    let labels = labels(&score());
    assert_eq!(labels, vec!["4", "7", "10"]);
}

#[test]
fn interval_one_without_system_numbers_every_measure() {
    let mut score = score();
    set(&mut score, "measureNumberInterval", "1");
    set(&mut score, "measureNumberSystem", "0");
    assert_eq!(
        labels(&score),
        vec!["2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"]
    );
}

#[test]
fn interval_five_without_system_numbers_every_fifth_measure() {
    let mut score = score();
    set(&mut score, "measureNumberInterval", "5");
    set(&mut score, "measureNumberSystem", "0");
    assert_eq!(labels(&score), vec!["5", "10"]);

    set(&mut score, "showMeasureNumberOne", "1");
    assert_eq!(labels(&score), vec!["1", "6", "11"]);
}

#[test]
fn show_measure_number_zero_hides_automatic_numbers_only() {
    let mut score = score();
    set(&mut score, "showMeasureNumber", "0");
    assert!(labels(&score).is_empty());

    score.measures[4].measure_number_mode = MeasureNumberMode::Show;
    assert_eq!(labels(&score), vec!["5"]);
}

#[test]
fn show_measure_number_one_prints_the_first_measure() {
    let mut score = score();
    set(&mut score, "showMeasureNumberOne", "1");
    assert_eq!(labels(&score), vec!["1", "4", "7", "10"]);
}

#[test]
fn measure_mode_show_and_hide_override_the_style() {
    let mut score = score();
    score.measures[3].measure_number_mode = MeasureNumberMode::Hide;
    score.measures[1].measure_number_mode = MeasureNumberMode::Show;
    assert_eq!(labels(&score), vec!["2", "7", "10"]);
}
