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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Ties and slurs read the stem a beam gives its chords: `chord->up()` is
//! final once `BeamLayout::createBeams` has run (`measurelayout.cpp:1041`).

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fraction,
    Measure, Note, NoteId, Part, Score, Segment, SegmentItem, SegmentType, Spanner, SpannerAnchor,
    SpannerType, Staff, TimeSig, Track,
};
use scoretk_engrave::atoms::compute;
use scoretk_engrave::curves::CurveKind;

/// Down stem on its own.
const E5: (u8, i8) = (76, 18);
/// Far enough below the middle line to turn a beam shared with [`E5`] up.
const D4: (u8, i8) = (62, 16);

/// Eighth chords of one note each, in one beam when `beamed`.
fn score(pitches: &[(u8, i8)], beamed: bool) -> (Score, Track, Vec<NoteId>) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("S", "S"));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::new(staff, 0);
    let mut segment = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(segment);
    let mut segment = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(segment);
    let mut ids = Vec::new();
    for (eighth, &(pitch, tpc)) in pitches.iter().enumerate() {
        let id = score.add_note(Note::new(pitch, tpc));
        ids.push(id);
        let mut chord = Chord::default();
        chord.notes.push(id);
        let mut cr = ChordRest::chord(Duration::new(DurationType::Eighth));
        cr.kind = ChordRestKind::Chord(chord);
        cr.engraving.beam_mode = if !beamed {
            BeamMode::None
        } else if eighth == 0 {
            BeamMode::Begin
        } else if eighth + 1 == pitches.len() {
            BeamMode::End
        } else {
            BeamMode::Mid
        };
        let tick = Fraction::new(eighth as i64, 8);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    (score, track, ids)
}

/// The sides of the curves of one kind (`true` = up).
fn sides(score: &Score, kind: CurveKind) -> Vec<bool> {
    compute(score)[0][0]
        .curves
        .iter()
        .filter(|curve| curve.kind == kind)
        .map(|curve| curve.up)
        .collect()
}

#[test]
fn a_slur_takes_the_side_opposite_the_beamed_stems() {
    for (beamed, up) in [(false, true), (true, false)] {
        let (mut score, track, _) = score(&[E5, D4], beamed);
        let anchor = |eighth| SpannerAnchor::new(Fraction::new(eighth, 8), track);
        score.add_spanner(Spanner::new(SpannerType::Slur, anchor(0), anchor(1)));
        assert_eq!(sides(&score, CurveKind::Slur), [up], "beamed: {beamed}");
    }
}

#[test]
fn a_tie_takes_the_side_opposite_the_beamed_stems() {
    for (beamed, up) in [(false, true), (true, false)] {
        let (mut score, _, ids) = score(&[E5, E5, D4, D4], beamed);
        score.notes[ids[0].index()].tie_forward = Some(ids[1]);
        score.notes[ids[0].index()].tie_forward_visible = true;
        score.notes[ids[1].index()].tie_back = Some(ids[0]);
        assert_eq!(sides(&score, CurveKind::Tie), [up], "beamed: {beamed}");
    }
}
