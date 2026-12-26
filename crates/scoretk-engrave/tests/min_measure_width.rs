// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp:1012-1115`
// (`HorizontalSpacing::computeMinMeasureWidth`, `enforceMinimumMeasureWidths`,
// `stretchMeasureToTargetWidth`) of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust) in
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

//! Minimum measure width (`HorizontalSpacing::computeMinMeasureWidth`,
//! `horizontalspacing.cpp:1012-1070`).

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType,
    Staff, StaffId, StyleSettings, TimeSig, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::Engraver;

const FINAL_BAR_4X: i32 = 563 + 379 + 184; // endBarWidth + endBarDistance + barWidth
const FINAL_BAR_3_X: i32 = 512 + 748 + 164; // legacy-style-defaults-v3.mss

fn staff_score() -> (Score, StaffId) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("P", "P."));
    let staff = score.add_staff_with(part, Staff::new(part));
    (score, staff)
}

fn add_chord(score: &mut Score, segment: &mut Segment, staff: StaffId, duration: Duration) {
    let note = score.add_note(Note::new(67, 15));
    let mut cr = ChordRest::chord(duration);
    if let scoretk_core::model::ChordRestKind::Chord(chord) = &mut cr.kind {
        chord.notes.push(note);
    }
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
}

fn add_rest(segment: &mut Segment, staff: StaffId, duration: Duration) {
    let cr = ChordRest::rest(duration);
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
}

fn rest_measure(
    index: usize,
    start: Fraction,
    nominal: Fraction,
    len: Fraction,
    duration: Duration,
) -> Measure {
    let mut measure = Measure::new(index, start, nominal);
    measure.len = len;
    let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
    add_rest(&mut segment, StaffId::from_raw(0), duration);
    measure.add_segment(segment);
    measure
}

fn measure_with_notes(
    score: &mut Score,
    staff: StaffId,
    index: usize,
    start: Fraction,
    nominal: Fraction,
    len: Fraction,
    durations: &[(Fraction, Duration)],
) -> Measure {
    let mut measure = Measure::new(index, start, nominal);
    measure.len = len;
    for (offset, duration) in durations {
        let mut segment = Segment::new(SegmentType::ChordRest, start + *offset, 1);
        add_chord(score, &mut segment, staff, *duration);
        measure.add_segment(segment);
    }
    measure
}

fn add_time_sig_track(measure: &mut Measure, staff: StaffId, numerator: i32, denominator: i32) {
    let mut segment = Segment::new(SegmentType::TimeSig, measure.start_tick, 1);
    segment.set_element(
        Track::new(staff, 0),
        SegmentItem::TimeSig(TimeSig::new(numerator, denominator)),
    );
    measure.add_segment(segment);
}

fn engraved_measure_width(score: &Score, measure: usize) -> i32 {
    let engraver = Engraver::from_score(score).expect("engrave");
    let atoms = engraver.atoms(0);
    atoms[measure].width
}

#[test]
fn single_note_measure_is_widened_to_min_measure_width() {
    let (mut score, staff) = staff_score();
    let quarter = Duration::quarter();
    let mut first = measure_with_notes(
        &mut score,
        staff,
        0,
        Fraction::ZERO,
        Fraction::new(1, 4),
        Fraction::new(1, 4),
        &[(Fraction::ZERO, quarter)],
    );
    add_time_sig_track(&mut first, staff, 1, 4);
    score.add_measure(first);
    let second = measure_with_notes(
        &mut score,
        staff,
        1,
        Fraction::new(1, 4),
        Fraction::new(1, 4),
        Fraction::new(1, 4),
        &[(Fraction::ZERO, quarter)],
    );
    score.add_measure(second);
    // `computeMinMeasureWidth` (`horizontalspacing.cpp:1012-1046`): a full
    // 1/4 measure has minWidth = minMeasureWidth 8 sp (8 * 1024); its first
    // chord/rest is the first enabled segment (`firstCRSegment ==
    // firstEnabled()`), so no `startPosition` is added. Our atom width
    // excludes the final bar line (`endBarWidth + endBarDistance + barWidth`
    // = 1126), so the widened content is 8192 - 1126 = 7066.
    assert_eq!(engraved_measure_width(&score, 1), 8 * SP - FINAL_BAR_4X);
}

#[test]
fn anacrusis_scales_the_minimum_measure_width() {
    let (mut score, staff) = staff_score();
    score.engraving.style.min_measure_width_sp = 32.0;
    let quarter = Duration::quarter();
    let mut first = measure_with_notes(
        &mut score,
        staff,
        0,
        Fraction::ZERO,
        Fraction::ONE,
        Fraction::ONE,
        &[
            (Fraction::ZERO, quarter),
            (Fraction::new(1, 4), quarter),
            (Fraction::new(1, 2), quarter),
            (Fraction::new(3, 4), quarter),
        ],
    );
    add_time_sig_track(&mut first, staff, 4, 4);
    score.add_measure(first);
    let pickup = measure_with_notes(
        &mut score,
        staff,
        1,
        Fraction::ONE,
        Fraction::ONE,
        Fraction::new(1, 4),
        &[(Fraction::ZERO, quarter)],
    );
    score.add_measure(pickup);
    // `m->ticks() < m->timesig()` (`horizontalspacing.cpp:1023-1025`): the
    // minimum width 32 sp is multiplied by (1/4)/(1) = 1/4, hence 8 sp;
    // content = 8 sp - final bar 1.10 sp = 7066.
    assert_eq!(engraved_measure_width(&score, 1), 8 * SP - FINAL_BAR_4X);
}

#[test]
fn style_3_x_uses_its_five_sp_minimum_width() {
    let (mut score, staff) = staff_score();
    score.engraving.style = StyleSettings::for_msc_version(301);
    let eighth = Duration::eighth();
    let mut first = rest_measure(
        0,
        Fraction::ZERO,
        Fraction::new(1, 8),
        Fraction::new(1, 8),
        eighth,
    );
    add_time_sig_track(&mut first, staff, 1, 8);
    score.add_measure(first);
    let second = rest_measure(
        1,
        Fraction::new(1, 8),
        Fraction::new(1, 8),
        Fraction::new(1, 8),
        eighth,
    );
    score.add_measure(second);
    // Legacy 3.x: minMeasureWidth 5 sp (`legacy-style-defaults-v3.mss:68`),
    // final bar 0.5 + 0.73 + 0.16 sp = 1424; a full 1/8 measure with its
    // first chord/rest first enabled has no startPosition, so content =
    // 5 sp - 1424 = 3696 (its natural eighth spring is 1024 + 2390 = 3414).
    assert_eq!(engraved_measure_width(&score, 1), 5 * SP - FINAL_BAR_3_X);
}
