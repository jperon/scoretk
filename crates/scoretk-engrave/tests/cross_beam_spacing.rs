// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Spacing of beams whose chords are drawn on two staves
//! (`computeCrossBeamSpacing`, `applyCrossBeamSpacingCorrection`,
//! `minStemDistOnNonAdjacentCross`, `checkCollisionsWithCrossStaffStems`).

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fraction,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, TimeSig,
    Track,
};
use scoretk_engrave::{AtomKind, Engraver, PageSpec};

const SP: i32 = 1024;
/// `noteHeadWidth` (1.3 sp) minus `stemWidth` (0.1 sp), rounded like the
/// engraver's fixed point (`glyph_width("noteheadBlack") - STEM_WIDTH`).
const DISPLACEMENT: i32 = 1331 - 102;

/// One two-staff measure holding one beam group; `moves[i]` is the model
/// `staff_move` of chord `i`.
fn beam_score(
    moves: &[i8],
    duration: DurationType,
    beam_direction: Option<StemDirection>,
) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 2);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 2);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let mut len = Fraction::ZERO;
    for (index, &staff_move) in moves.iter().enumerate() {
        let value = Duration::new(duration);
        let note = score.add_note(Note::new(72, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        chord.staff_move = staff_move;
        let mut chord_rest = ChordRest::chord(value);
        chord_rest.kind = ChordRestKind::Chord(chord);
        chord_rest.engraving.beam_mode = if index == 0 {
            BeamMode::Begin
        } else if index + 1 == moves.len() {
            BeamMode::End
        } else {
            BeamMode::Mid
        };
        chord_rest.engraving.beam_start = index == 0;
        chord_rest.engraving.beam_direction = beam_direction;
        let mut segment = Segment::new(SegmentType::ChordRest, len, 2);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
        len += value.ticks();
    }
    score.add_measure(measure);
    score
}

fn span(score: &Score, index: usize) -> i32 {
    let engraver = Engraver::new(score, PageSpec::default()).expect("engrave");
    let atom = &engraver.atoms(0)[0];
    let mut segments: Vec<usize> = atom
        .events
        .iter()
        .filter(|event| matches!(event.kind, AtomKind::Chord))
        .map(|event| usize::from(event.segment))
        .collect();
    segments.sort_unstable();
    segments.dedup();
    atom.segment_bases[segments[index + 1]] - atom.segment_bases[segments[index]]
}

#[test]
fn hampe_haute_puis_basse_widens_the_span() {
    // moves [1, 0, 0]: cross-staff beam, first chord below (stem up), next
    // chords above (stem down) -> upDown, width += displacement
    // (`horizontalspacing.cpp:846-848`).
    let plain = span(
        &beam_score(&[0, 0, 0], DurationType::Eighth, Some(StemDirection::Down)),
        0,
    );
    let crossed = span(
        &beam_score(&[1, 0, 0], DurationType::Eighth, Some(StemDirection::Down)),
        0,
    );
    assert!(
        (crossed - plain - DISPLACEMENT).abs() <= 16,
        "plain {plain}, crossed {crossed}, expected +{DISPLACEMENT}"
    );
}

#[test]
fn basse_puis_haute_narrows_the_span() {
    // moves [0, 0, 1]: the chord before the down->up transition is above the
    // beam (stem down), the next below (stem up) -> downUp, width -= (
    // displacement) (`horizontalspacing.cpp:849-851`). The shape minimum
    // keeps the final span from going below the notehead distance.
    let plain = span(
        &beam_score(&[0, 0, 0], DurationType::Eighth, Some(StemDirection::Down)),
        1,
    );
    let crossed = span(
        &beam_score(&[0, 0, 1], DurationType::Eighth, Some(StemDirection::Down)),
        1,
    );
    assert!(
        crossed < plain,
        "plain {plain}, crossed {crossed}: downUp must narrow the span"
    );
    // The notehead and its 0.1 sp same-voice distance remain intact.
    assert!(crossed >= 1331 + SP / 10, "crossed {crossed}");
}

#[test]
fn same_stem_direction_on_two_staves_is_unchanged() {
    // Two quarter chords, one moved to the lower staff and one on the upper
    // staff with an explicit up stem: same direction, no beam. The first
    // loop sets `preventCrossStaffKerning` only, whose floor (1.65 sp) is
    // below the quarter spring; no upDown/downUp branch runs
    // (`horizontalspacing.cpp:986-988`).
    let mut crossed = beam_score(&[1, 0], DurationType::Quarter, None);
    for segment in &mut crossed.measures[0].segments {
        if let Some(SegmentItem::ChordRest(cr)) = segment.element_mut(Track::from_raw(0)) {
            cr.engraving.beam_mode = BeamMode::None;
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                chord.engraving.stem = StemDirection::Up;
            }
        }
    }
    let plain_score = beam_score(&[0, 0], DurationType::Quarter, None);
    let crossed_span = span(&crossed, 0);
    let plain_span = span(&plain_score, 0);
    assert_eq!(
        crossed_span, plain_span,
        "same-direction cross-staff chords must not be adjusted"
    );
}

#[test]
fn an_uncrossed_group_is_unchanged() {
    // No `staffMove`: the rules return immediately; the span is the plain
    // eighth duration spring (`3.5 sp * 683 / 1024` in fixed point).
    let score = beam_score(&[0, 0, 0], DurationType::Eighth, Some(StemDirection::Down));
    let natural = 3584 * 683 / 1024;
    assert!(
        (span(&score, 0) - natural).abs() <= 1,
        "uncrossed span {} vs natural {natural}",
        span(&score, 0)
    );
}

#[test]
fn distance_minimale_des_hampes_reserves_the_correction_floor() {
    // Very short cross-staff notes: `applyCrossBeamSpacingCorrection` keeps
    // `width >= 2 * displacement` for upDown (`horizontalspacing.cpp:854-861`)
    // and `>= noteHeadWidth + STEM->STEM padding` (1.3 + 0.85 sp) when
    // `preventCrossStaffKerning && ensureMinStemDistance` (`:863-867`).
    let score = beam_score(
        &[1, 0, 0],
        DurationType::SixtyFourth,
        Some(StemDirection::Down),
    );
    let width = span(&score, 0);
    assert!(width >= 2 * DISPLACEMENT, "width {width}");
    assert!(width >= 1331 + 870, "width {width}");
}
