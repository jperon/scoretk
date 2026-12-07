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

//! An automatic beam must not cross a barline unless an explicit MID mode
//! demands it (MuseScore `BeamLayout::createBeams`, `beamlayout.cpp:660-748`):
//! a 16th-16th-8th group at the end of one measure and another at the start of
//! the next are two groups, not one.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fraction, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

fn add_chord(
    score: &mut Score,
    measure: &mut Measure,
    track: u32,
    num: i64,
    den: i64,
    duration: DurationType,
) {
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(num, den), 2);
    let mut chord = Chord::default();
    chord.notes.push(score.add_note(Note::new(67, 4)));
    let mut chord_rest = ChordRest::chord(Duration::with_dots(duration, 0));
    chord_rest.kind = ChordRestKind::Chord(chord);
    segment.set_element(Track::from_raw(track), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
}

fn add_rest(measure: &mut Measure, track: u32, num: i64, den: i64, duration: DurationType) {
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(num, den), 2);
    let chord_rest = ChordRest::rest(Duration::with_dots(duration, 0));
    segment.set_element(Track::from_raw(track), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
}

/// Two measures, 4/4. Voice 0 is full rests; voice 1 has only a 16th-16th-8th
/// group in the middle (ticks 240/360/480) with no rest atoms before or after,
/// so the last chord of m1 is directly adjacent to the first chord of m2.
fn beam_across_barline_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    for (i, start) in [Fraction::ZERO, Fraction::new(4, 1)]
        .into_iter()
        .enumerate()
    {
        let mut measure = Measure::new(i, start, Fraction::new(4, 1));
        if i == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::from_raw(0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
            let mut ts = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
            ts.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
            measure.add_segment(ts);
        }
        add_rest(&mut measure, 0, 0, 1, DurationType::Whole);
        add_chord(&mut score, &mut measure, 1, 1, 8, DurationType::Sixteenth);
        add_chord(&mut score, &mut measure, 1, 3, 16, DurationType::Sixteenth);
        add_chord(&mut score, &mut measure, 1, 1, 4, DurationType::Eighth);
        score.add_measure(measure);
    }
    score
}

#[test]
fn auto_beam_does_not_cross_barline() {
    let score = beam_across_barline_score();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engraving")
        .page(0);
    let beams: Vec<(i32, i32)> = page
        .items
        .iter()
        .filter_map(|item| match (&item.kind, item.geometry) {
            (ItemKind::Beam, Geometry::Beam { x1, x2, .. }) => Some((x1.min(x2), x1.max(x2))),
            _ => None,
        })
        .collect();
    // Two separate groups (the 16th pair in each measure); the trailing 8th is
    // a lone event in its own group and is dropped. Neither group crosses the
    // barline.
    assert_eq!(beams.len(), 4, "two 16th pairs: {beams:?}");
    let mut bars: Vec<i32> = page
        .items
        .iter()
        .filter_map(|item| match (&item.kind, item.geometry) {
            (ItemKind::BarLine, Geometry::Rect { x, .. }) => Some(x),
            _ => None,
        })
        .collect();
    bars.sort();
    bars.dedup();
    for (x1, x2) in &beams {
        for &bx in &bars {
            assert!(
                !(*x1 < bx - 100 && *x2 > bx + 100),
                "beam {x1}..{x2} crosses barline at {bx}"
            );
        }
    }
}

/// A 16th-16th-8th whose 8th falls on a quarter-note boundary must stay in
/// one beam group when the following beat has no shorter subdivision: the
/// current beat's shortest note, not the previous beat's, drives the
/// subdivision override (MuseScore `Groups::actualBeamMode`, groups.cpp).
#[test]
fn sixteenth_sixteenth_eighth_beams_as_one_group() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut ts = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    ts.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(ts);
    add_rest(&mut measure, 0, 0, 1, DurationType::Eighth);
    add_chord(&mut score, &mut measure, 0, 1, 8, DurationType::Sixteenth);
    add_chord(&mut score, &mut measure, 0, 3, 16, DurationType::Sixteenth);
    add_chord(&mut score, &mut measure, 0, 1, 4, DurationType::Eighth);
    add_rest(&mut measure, 0, 3, 8, DurationType::Eighth);
    add_rest(&mut measure, 0, 1, 2, DurationType::Half);
    score.add_measure(measure);

    let page = Engraver::new(&score, PageSpec::default())
        .expect("engraving")
        .page(0);
    let beams: Vec<(i32, i32)> = page
        .items
        .iter()
        .filter_map(|item| match (&item.kind, item.geometry) {
            (ItemKind::Beam, Geometry::Beam { x1, x2, .. }) => Some((x1.min(x2), x1.max(x2))),
            _ => None,
        })
        .collect();
    // One primary beam spanning all three notes + one secondary beam on the
    // two 16ths only = 2 polygons, and no flag on the 8th.
    assert_eq!(beams.len(), 2, "16-16-8 is one group: {beams:?}");
    let flags = page
        .items
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Flag))
        .count();
    assert_eq!(flags, 0, "the 8th is beamed, not flagged: {beams:?}");
}
