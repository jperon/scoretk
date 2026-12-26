// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp:748-781`
// (`HorizontalSpacing::computeSegmentDurationStretch`) and
// `src/engraving/dom/segment.cpp:2905-2922` (`Segment::shortestChordRest`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Polyrhythm branch of `HorizontalSpacing::computeSegmentDurationStretch`
//! (`horizontalspacing.cpp:748-781`): a chord/rest segment whose shortest
//! value is shorter than its own ticks and shorter than the previous segment's
//! shortest uses the previous shortest duration.

use scoretk_core::model::{
    ChordRest, ChordRestKind, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem,
    SegmentType, Staff, StaffId, Track, Tuplet, TupletId,
};
use scoretk_engrave::atoms;

fn staff_score() -> (Score, StaffId) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("P", "P."));
    let staff = score.add_staff_with(part, Staff::new(part));
    (score, staff)
}

fn add_chord(
    segment: &mut Segment,
    score: &mut Score,
    staff: StaffId,
    voice: u8,
    duration: Duration,
    tuplet: Option<TupletId>,
) {
    let note = score.add_note(Note::new(60, 14));
    let mut cr = ChordRest::chord(duration);
    cr.tuplet = tuplet;
    if let ChordRestKind::Chord(chord) = &mut cr.kind {
        chord.notes.push(note);
    }
    segment.set_element(Track::new(staff, voice), SegmentItem::ChordRest(cr));
}

fn segment_at(tick: Fraction) -> Segment {
    Segment::new(SegmentType::ChordRest, tick, 1)
}

fn measures_from(score: &mut Score) -> Vec<atoms::MeasureAtom> {
    let atoms = atoms::compute(score);
    atoms.into_iter().next().expect("one staff")
}

#[test]
fn triplet_against_quarters_borrows_the_previous_shortest() {
    let (mut score, staff) = staff_score();
    let triplet = score.add_tuplet(Tuplet::new(
        Fraction::new(3, 2),
        Fraction::new(1, 4),
        Fraction::new(1, 2),
        Fraction::new(1, 2),
    ));
    let quarter = Duration::quarter();
    let half = Duration::half();
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    // voice 0: four quarters.
    let mut seg = segment_at(Fraction::ZERO);
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    add_chord(&mut seg, &mut score, staff, 1, half, None);
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(1, 4));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    measure.add_segment(seg);
    // voice 1: a triplet of three quarters over the second half (each sounds
    // 480 * 2 / 3 = 320 ticks = 1/6 whole).
    let mut seg = segment_at(Fraction::new(1, 2));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    add_chord(&mut seg, &mut score, staff, 1, quarter, Some(triplet));
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(2, 3));
    add_chord(&mut seg, &mut score, staff, 1, quarter, Some(triplet));
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(3, 4));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(5, 6));
    add_chord(&mut seg, &mut score, staff, 1, quarter, Some(triplet));
    measure.add_segment(seg);
    score.add_measure(measure);

    let atoms = measures_from(&mut score);
    let stretch = &atoms[0].segment_stretch;
    // Hand calculation from `horizontalspacing.cpp:748-781` with the default
    // `measureSpacing` slope 1.5 (`durationStretchForTicks`):
    //   quarter 480         -> 1024
    //   triplet quarter 320 -> 1024 * 1.5^log2(320/480) = 807.8 -> 808
    // Segments at 1/4, 1/2 and 5/6 are adjacent (`shortest == segTicks`).
    // Segment at 2/3: 160 ticks, shortest 320, previous adjacent -> 808/2.
    // Segment at 3/4: 160 ticks, shortest 480; previous segment at 2/3 has
    // ticks 160 and shortest 320 (not adjacent, 320 < 480), so the polyrhythm
    // branch applies: 808 * 160 / 320 = 404 (the ordinary branch would give
    // 1024 * 160 / 480 = 341).
    assert_eq!(stretch, &[1024, 1024, 808, 404, 404, 808]);
}

#[test]
fn quarters_against_halves_keep_the_ordinary_stretch() {
    let (mut score, staff) = staff_score();
    let quarter = Duration::quarter();
    let half = Duration::half();
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut seg = segment_at(Fraction::ZERO);
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    add_chord(&mut seg, &mut score, staff, 1, half, None);
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(1, 4));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(1, 2));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    add_chord(&mut seg, &mut score, staff, 1, half, None);
    measure.add_segment(seg);
    let mut seg = segment_at(Fraction::new(3, 4));
    add_chord(&mut seg, &mut score, staff, 0, quarter, None);
    measure.add_segment(seg);
    score.add_measure(measure);

    let atoms = measures_from(&mut score);
    assert_eq!(atoms[0].segment_stretch, vec![1024, 1024, 1024, 1024]);
}
