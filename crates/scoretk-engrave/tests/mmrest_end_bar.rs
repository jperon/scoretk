// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp`
// (`MeasureLayout::createMMRest`, lignes 194-311, et `createEndBarLines`,
// lignes 1591-1730) de MuseScore Studio 4.7.4, Copyright (C) MuseScore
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

//! End bar line of a multi-measure rest: `MeasureLayout::createMMRest`
//! (`measurelayout.cpp:243-275`) copies the last underlying measure's end
//! bar line and `createEndBarLines` (`:1591-1730`) adds the generated final
//! bar line on the last displayed measure, even when that measure is an
//! MMRest whose atom has the first underlying measure's ordinal.

use scoretk_core::model::{
    BarLine, BarLineType, ChordRest, Fraction, Measure, Part, Score, Segment, SegmentItem,
    SegmentType, Staff, StyleSettings, Track,
};
use scoretk_engrave::style::{BARLINE_SEPARATION, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH};
use scoretk_engrave::{atoms, breaking, layout, BarCode, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read")
}

fn score_with_mmrest(last_bar: Option<BarLineType>) -> Score {
    let mut score = Score::new();
    score.engraving.style = StyleSettings::for_version(4);
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..4usize {
        let mut measure = Measure::new(index, Fraction::from_integer(index as i64), Fraction::ONE);
        if index == 0 {
            measure.multi_measure_rest = Some(4);
        }
        if index == 3 {
            if let Some(kind) = last_bar {
                measure.end_bar_line = kind;
            }
        }
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        if index == 3 {
            if let Some(kind) = last_bar {
                // A trailing bar-line segment, as the witness and
                // `createMMRest` (`measurelayout.cpp:246-275`) carry it.
                let mut bar = Segment::new(SegmentType::BarLine, Fraction::ONE, 1);
                bar.set_element(
                    Track::from_raw(0),
                    SegmentItem::BarLine(BarLine {
                        kind,
                        ..Default::default()
                    }),
                );
                measure.add_segment(bar);
            }
        }
        score.add_measure(measure);
    }
    score
}

fn single_line_atoms(score: &Score) -> Vec<atoms::MeasureAtom> {
    let atoms = atoms::compute(score);
    assert_eq!(atoms[0].len(), 1, "the four measures fold into one atom");
    atoms[0].clone()
}

fn grid_bar(score: &Score) -> i32 {
    let all = atoms::compute(score);
    let spec = PageSpec::from_score(score);
    let systems = breaking::compute(&all[0], &spec);
    let grids = layout::shared_measures(&all, &systems[0]);
    grids[0].bar
}

#[test]
fn a_fold_ending_the_score_receives_the_generated_final_bar_line() {
    let score = score_with_mmrest(None);
    let folded = single_line_atoms(&score);
    assert_eq!(folded[0].mm_rest_count, 4);
    assert_eq!(
        folded[0].end_bar,
        BarCode(3),
        "the MMRest atom covering the last source measure gets the final bar line"
    );
    assert_eq!(
        grid_bar(&score),
        THICK_BARLINE_WIDTH + THIN_BARLINE_WIDTH + BARLINE_SEPARATION,
        "SharedMeasure.bar follows the final bar line width"
    );
}

#[test]
fn a_fold_ending_with_a_double_bar_keeps_that_bar() {
    let score = score_with_mmrest(Some(BarLineType::Double));
    let folded = single_line_atoms(&score);
    assert_eq!(
        folded[0].end_bar,
        BarCode(2),
        "the MMRest takes the double bar of its last underlying measure"
    );
    assert_eq!(
        grid_bar(&score),
        2 * THIN_BARLINE_WIDTH + BARLINE_SEPARATION,
        "SharedMeasure.bar follows the double bar width"
    );
}

#[test]
fn a_fold_repeat_end_on_the_first_measure_reaches_the_mmrest_bar() {
    let mut score = score_with_mmrest(None);
    score.measures[0].end_bar_line = BarLineType::EndRepeat;
    let folded = single_line_atoms(&score);
    assert_eq!(
        folded[0].end_bar,
        BarCode(5),
        "createMMRest ORs repeatEnd from first and last measure"
    );
}

#[test]
fn the_witness_final_mmrest_ends_with_the_final_bar_line() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/mmrest.mscx"));
    let all = atoms::compute(&score);
    let last = all[0].last().expect("last atom");
    assert_eq!(last.mm_rest_count, 4);
    assert_eq!(
        last.end_bar,
        BarCode(3),
        "mmrest ends with a final bar line"
    );
    let spec = PageSpec::from_score(&score);
    let systems = breaking::compute(&all[0], &spec);
    let grids = layout::shared_measures(&all, &systems[systems.len() - 1]);
    assert_eq!(
        grids.last().expect("last grid").bar,
        THICK_BARLINE_WIDTH + THIN_BARLINE_WIDTH + BARLINE_SEPARATION
    );
    let list = Engraver::new(&score, spec).expect("engrave").page(0);
    let thick_bars: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter(
            |item| matches!(item.geometry, Geometry::Rect { w, .. } if w == THICK_BARLINE_WIDTH),
        )
        .collect();
    assert!(
        !thick_bars.is_empty(),
        "the page draws the thick stroke of the final bar line"
    );
    // The final bar's right edge is the system's right edge.
    let bar = thick_bars[0].bbox(&list).expect("bar box");
    assert!(bar.2 - bar.0 == THICK_BARLINE_WIDTH);
}
