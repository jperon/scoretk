// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp`
// (`MeasureLayout::createMultiMeasureRestsIfNeed`, `validMMRestMeasure`,
// lignes 580-641 et 855-901), `engraving/dom/mmrest.cpp`
// (`MMRest::isOldStyle`, `shouldShowNumberByDefault`, `numberPos`, lignes
// 57-98) et `engraving/rendering/score/tlayout.cpp` (`layoutMMRest`,
// lignes 3950-4031) de MuseScore Studio 4.7.4, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026.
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

//! One-measure multi-measure rests (`singleMeasureMMRestUseNormalRest`,
//! `singleMeasureMMRestShowNumber`): the "1" is drawn only for a valid
//! one-measure rest under `createMultiMeasureRests`, and hidden by
//! `mmRestBetweenStaves` / `singleMeasureMMRestShowNumber`.

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Measure, Part, Score, Segment, SegmentItem, SegmentType, Staff,
    Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read")
}

fn rest_measure(number: usize, count: usize, mmrest: Option<u16>, chord: bool) -> Measure {
    let mut measure = Measure::new(number, Fraction::from_integer(number as i64), Fraction::ONE);
    measure.multi_measure_rest = mmrest;
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, count);
    for staff in 0..count {
        let value = if chord {
            SegmentItem::ChordRest(ChordRest::chord(Duration::quarter()))
        } else {
            SegmentItem::ChordRest(ChordRest::full_measure_rest())
        };
        segment.set_element(
            Track::new(scoretk_core::model::StaffId::from_index(staff), 0),
            value,
        );
    }
    measure.add_segment(segment);
    measure
}

fn single_staff_score(measures: Vec<Measure>) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    score.engraving.style.create_multi_measure_rests = true;
    score.engraving.style.min_empty_measures = 1;
    for measure in measures {
        score.add_measure(measure);
    }
    score
}

fn page(score: &Score) -> DisplayList {
    let spec = PageSpec::from_score(score);
    Engraver::new(score, spec).expect("engrave").page(0)
}

fn numbers(list: &DisplayList) -> Vec<scoretk_engrave::DisplayItem> {
    list.items
        .iter()
        .copied()
        .filter(|item| list.glyph_name(item) == Some("timeSig1"))
        .collect()
}

fn boxes(list: &DisplayList, items: &[scoretk_engrave::DisplayItem]) -> Vec<(i32, i32, i32, i32)> {
    items.iter().filter_map(|item| item.bbox(list)).collect()
}

fn staff_tops(list: &DisplayList) -> Vec<i32> {
    let mut lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    let mut tops: Vec<i32> = lines
        .iter()
        .copied()
        .filter(|&y| !lines.iter().any(|&other| (other - (y - SP)).abs() < 20))
        .collect();
    tops.sort_unstable();
    tops.dedup();
    tops
}

#[test]
fn the_witness_measure_one_is_a_single_measure_rest_with_its_number() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/mmrest.mscx"));
    let list = page(&score);
    let digits = numbers(&list);
    assert_eq!(digits.len(), 1, "measure 1 carries exactly one '1'");
    let digit = digits[0].bbox(&list).expect("digit box");
    let top = *staff_tops(&list).first().expect("first staff top");
    // `MMRest::numberPos` (`dom/mmrest.cpp:82-98`): the digit run's ink
    // centre is `yNumberPos` (-0.5 sp) above the middle-line origin plus
    // half the symbol height; for timeSig1 the ink centre is thus 1.48 sp
    // above the staff top (reference: 1766.1 against top 1889.11 at 83.33
    // px/sp).
    let digit_centre = (digit.1 + digit.3) / 2 - top;
    let expected = -SP / 2 - (digit.3 - digit.1) / 2;
    assert!(
        (digit_centre - expected).abs() <= SP / 10,
        "number centre relative to the staff top: {digit_centre} vs {expected}"
    );
    // The old-style rest is a normal whole rest (`restWhole`) with the same
    // horizontal centre as the number, one spatium below the staff top
    // (`tlayout.cpp:3990-4028`, `tdraw.cpp:2268-2276`).
    let rests: Vec<_> = list
        .items
        .iter()
        .copied()
        .filter(|item| list.glyph_name(item) == Some("restWhole"))
        .collect();
    assert!(
        !rests.is_empty(),
        "the single-measure rest must be drawn as restWhole"
    );
    let rest = rests
        .iter()
        .map(|item| item.bbox(&list).unwrap())
        .find(|box_| (box_.0..=box_.2).contains(&digit.0))
        .expect("rest under the number");
    let rest_centre = (rest.0 + rest.2) / 2;
    let digit_centre_x = (digit.0 + digit.2) / 2;
    assert!(
        (rest_centre - digit_centre_x).abs() <= SP / 10,
        "number must be centred on the rest: {digit_centre_x} vs {rest_centre}"
    );
    // Reference rest origin y is staff top + 1 sp; the whole rest bbox top
    // sits near that origin (`restWhole` bbox y1 = 5 units).
    let rest_origin = rest.3 - 131 * SP / 250;
    assert!(
        (rest_origin - (top + SP)).abs() <= SP / 10,
        "rest origin relative to the staff top: {} vs {}",
        rest_origin - top,
        SP
    );
    // `singleMeasureMMRestShowNumber` can hide the number while keeping the
    // rest (`dom/mmrest.cpp:57-68`).
    let mut hidden = score.clone();
    hidden.engraving.style.single_measure_mm_rest_show_number = false;
    let hidden_page = page(&hidden);
    assert!(
        numbers(&hidden_page).is_empty(),
        "singleMeasureMMRestShowNumber = false hides the '1'"
    );
    assert!(
        !boxes(
            &hidden_page,
            &hidden_page
                .items
                .iter()
                .copied()
                .filter(|item| hidden_page.glyph_name(item) == Some("restWhole"))
                .collect::<Vec<_>>()
        )
        .is_empty(),
        "the rest itself remains"
    );
}

#[test]
fn no_number_without_create_multi_measure_rests() {
    let mut score = single_staff_score(vec![rest_measure(0, 1, Some(1), false)]);
    score.engraving.style.create_multi_measure_rests = false;
    let list = page(&score);
    assert!(
        numbers(&list).is_empty(),
        "without createMultiMeasureRests an explicit one-measure marker shows no '1'"
    );
}

#[test]
fn no_number_on_a_measure_that_is_not_only_a_rest() {
    // An explicit marker on a measure containing a chord is invalid
    // (`validMMRestMeasure`, `measurelayout.cpp:580-641`).
    let explicit = single_staff_score(vec![rest_measure(0, 1, Some(1), true)]);
    let list = page(&explicit);
    assert!(
        numbers(&list).is_empty(),
        "a measure with a chord never shows the number '1'"
    );

    // Deduced from emptiness: the chord measure is skipped, the isolated
    // rest after it gets its own single-measure rest.
    let mixed = single_staff_score(vec![
        rest_measure(0, 1, None, true),
        rest_measure(1, 1, None, false),
    ]);
    let mixed_page = page(&mixed);
    let digits = boxes(&mixed_page, &numbers(&mixed_page));
    assert_eq!(digits.len(), 1, "only the empty measure shows '1'");
}

#[test]
fn the_number_is_hidden_on_the_first_staff_and_centred_between_staves() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Orgue", "O."));
    score.add_staff_with(part, Staff::new(part));
    score.add_staff(part);
    score.engraving.style.create_multi_measure_rests = true;
    score.engraving.style.min_empty_measures = 1;
    score.add_measure(rest_measure(0, 2, Some(1), false));
    let list = page(&score);
    let digits = numbers(&list);
    assert_eq!(digits.len(), 1, "only the lower staff shows the '1'");
    let digit = digits[0].bbox(&list).expect("digit box");
    let mut lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines.len(), 10, "two five-line staves");
    let gap_middle = (lines[4] + lines[5]) / 2;
    let number_middle = (digit.1 + digit.3) / 2;
    assert!(
        (number_middle - gap_middle).abs() <= SP / 50,
        "the count is centred between the staves: {number_middle} vs {gap_middle}"
    );
}

#[test]
fn modern_single_measure_rest_uses_the_thick_bar_and_keeps_its_number() {
    let mut score = single_staff_score(vec![rest_measure(0, 1, Some(1), false)]);
    score.engraving.style.single_measure_mm_rest_use_normal_rest = false;
    let list = page(&score);
    assert_eq!(
        numbers(&list).len(),
        1,
        "a modern one-measure MMRest still shows '1'"
    );
    let bars: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Rest)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } if w > SP => Some((x, w)),
            _ => None,
        })
        .collect();
    assert!(!bars.is_empty(), "the thick MMRest bar must be drawn");
    assert!(
        list.items
            .iter()
            .all(|item| list.glyph_name(item) != Some("restWhole")),
        "singleMeasureMMRestUseNormalRest = false must not draw restWhole"
    );
}
