// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp`
// (`MeasureLayout::createMMRest`, lignes 196-208, 238) et de
// `engraving/dom/volta.cpp` (`Volta::linePos`) de MuseScore Studio 4.7.4,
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

//! A volta ending on a folded multi-measure rest must close there: the atom
//! has the ordinal of the rest's first source measure and spans
//! `mm_rest_count` measures, so `Volta::linePos` must locate the atom that
//! contains the end measure instead of comparing/subtracting ordinals.

use scoretk_core::model::{
    ChordRest, Fraction, Measure, Part, Score, Segment, SegmentItem, SegmentType, Spanner,
    SpannerAnchor, SpannerType, Staff, VoltaInfo,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read")
}

fn rest_measure(number: usize) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::new(1, 1));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        scoretk_core::model::Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    measure
}

type Rect = (i32, i32, i32, i32);

/// Horizontal brackets `(x, y, w, h)` and vertical hooks of one page.
fn volta_parts(list: &DisplayList) -> (Vec<Rect>, Vec<Rect>) {
    let mut lines = Vec::new();
    let mut hooks = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Volta {
            continue;
        }
        let Geometry::Rect { x, y, w, h } = item.geometry else {
            continue;
        };
        if w > SP / 2 && h < SP / 4 {
            lines.push((x, y, w, h));
        } else if w <= SP / 4 && h >= SP / 2 {
            hooks.push((x, y, w, h));
        }
    }
    (lines, hooks)
}

fn bars(list: &DisplayList) -> Vec<Rect> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .collect()
}

fn near(actual: i32, expected: i32, tolerance: i32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} vs {expected} (±{tolerance})"
    );
}

#[test]
fn the_witness_volta_closes_on_its_folded_rest() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/mmrest.mscx"));
    let spec = PageSpec::from_score(&score);
    let list = Engraver::new(&score, spec.clone())
        .expect("engrave")
        .page(0);
    let (lines, hooks) = volta_parts(&list);
    assert_eq!(lines.len(), 1, "one volta segment: {lines:?}");
    assert_eq!(
        hooks.len(),
        2,
        "closed volta: left and right hooks: {hooks:?}"
    );
    let line = lines[0];
    let line_left = line.0;
    let line_end = line.0 + line.2;
    assert!(
        hooks
            .iter()
            .any(|hook| (hook.0 + hook.2 / 2 - line_left).abs() <= 2),
        "opening hook at the line start: {hooks:?}"
    );
    assert!(
        hooks
            .iter()
            .any(|hook| (hook.0 + hook.2 / 2 - line_end).abs() <= 2),
        "closing hook at the line end: {hooks:?}"
    );
    // `Volta::linePos(Grip::END)` at the system end stops half a line width
    // before the bar line's right edge (`dom/volta.cpp:405-411`).
    let bar = bars(&list)
        .into_iter()
        .filter(|&(_, y, _, _)| y > line.1 && y < line.1 + 8 * SP)
        .max_by_key(|&(x, _, _, _)| x)
        .expect("system end bar line");
    let bar_right = bar.0 + bar.2;
    near(
        line_end,
        bar_right - spec.volta_line_width / 2,
        SP / 20,
        "volta end against the system bar",
    );
}

#[test]
fn a_volta_after_a_previous_fold_starts_on_the_atom_that_holds_it() {
    // Measures 0..3 fold into the first atom, measure 4 is ordinary and
    // measures 5..8 fold into the third atom. The volta covers the second
    // fold; subtracting ordinals from `first_atom.ordinal == 0` would give
    // index 5 instead of 2 and miss both boundaries.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for number in 0..9 {
        let mut measure = rest_measure(number);
        if number == 0 || number == 5 {
            measure.multi_measure_rest = Some(4);
        }
        score.add_measure(measure);
    }
    let mut spanner = Spanner::new(
        SpannerType::Volta,
        SpannerAnchor::new(
            Fraction::from_integer(5),
            scoretk_core::model::Track::from_raw(0),
        ),
        SpannerAnchor::new(
            Fraction::from_integer(9),
            scoretk_core::model::Track::from_raw(0),
        ),
    );
    spanner.text = Some("1.".to_owned());
    spanner.volta = Some(VoltaInfo {
        endings: vec![1],
        closed: true,
    });
    score.add_spanner(spanner);
    let spec = PageSpec {
        printable_width: 1000 * SP,
        ..PageSpec::from_score(&score)
    };
    let list = Engraver::new(&score, spec.clone())
        .expect("engrave")
        .page(0);
    let (lines, hooks) = volta_parts(&list);
    assert_eq!(lines.len(), 1, "one volta segment: {lines:?}");
    assert_eq!(
        hooks.len(),
        2,
        "closed volta must have both hooks: {hooks:?}"
    );
    let line = lines[0];
    let line_end = line.0 + line.2;
    assert!(
        hooks
            .iter()
            .any(|hook| (hook.0 + hook.2 / 2 - line_end).abs() <= 2),
        "closing hook at the line end: {hooks:?}"
    );
    let bar = bars(&list)
        .into_iter()
        .filter(|&(_, y, _, _)| y > line.1 && y < line.1 + 8 * SP)
        .max_by_key(|&(x, _, _, _)| x)
        .expect("system end bar line");
    let bar_right = bar.0 + bar.2;
    near(
        line_end,
        bar_right - spec.volta_line_width / 2,
        SP / 20,
        "volta end against the system bar",
    );
}
