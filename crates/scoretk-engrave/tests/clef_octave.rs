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

//! Reduced tests for octave clefs: the pivot stores the *concert* pitch, so a
//! G8vb note at F#3 has to be engraved at the F#4 position (first space), as
//! MuseScore 4.7.4 does (`utils.cpp::relStep` and `ClefInfo::pitchOffset` in
//! `clef.cpp`). A plain G clef would put it an octave too low on the staff.

use scoretk_core::model::tpc;
use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, Track, Transpose,
};
use scoretk_engrave::{AtomKind, Engraver};

fn score_with_clef(clef: ClefType, notes: &[(u8, i8)]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let mut header = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    header.set_element(track, SegmentItem::Clef(Clef::new(clef)));
    measure.add_segment(header);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(
        track,
        SegmentItem::KeySig(scoretk_core::model::KeySig::new(Key::C)),
    );
    measure.add_segment(key);
    for (index, &(pitch, tpc_value)) in notes.iter().enumerate() {
        let id = score.add_note(Note::new(pitch, tpc_value));
        let mut chord = Chord::default();
        chord.notes.push(id);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 4), 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn engraved_lines(clef: ClefType, notes: &[(u8, i8)]) -> Vec<i32> {
    let score = score_with_clef(clef, notes);
    let engraver = Engraver::from_score(&score).expect("engraving");
    engraver.atoms(0)[0]
        .events
        .iter()
        .filter(|event| event.kind == AtomKind::Chord)
        .flat_map(|event| event.chord.as_ref().unwrap().notes.iter().map(|n| n.line))
        .collect()
}

#[test]
fn a_transposing_instrument_uses_its_transposed_clef() {
    // Contrabass-like part: concert clef F8vb, transposed clef F, sounding an
    // octave below written. The engraver draws the written pitch
    // (`concertPitch` false), so it must pick the transposed clef, as
    // `Clef::clefType()` does in MuseScore: concert A2 becomes written A3,
    // the top line of the bass staff, not seven steps above it.
    let mut score = Score::new();
    let mut part = Part::new("Cb", "Cb.");
    part.instrument.transpose = Some(Transpose::new(-7, -12));
    let part = score.add_part(part);
    let mut staff = Staff::new(part);
    staff.default_clef = Clef::pair(ClefType::F8Vb, ClefType::F);
    score.add_staff_with(part, staff);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let id = score.add_note(Note::new(45, tpc::A));
    let mut chord = Chord::default();
    chord.notes.push(id);
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(cr));
    measure.add_segment(segment);
    score.add_measure(measure);

    let engraver = Engraver::from_score(&score).expect("engraving");
    let lines: Vec<i32> = engraver.atoms(0)[0]
        .events
        .iter()
        .filter(|event| event.kind == AtomKind::Chord)
        .flat_map(|event| event.chord.as_ref().unwrap().notes.iter().map(|n| n.line))
        .collect();
    assert_eq!(lines, vec![0], "written A3 is the top line of an F staff");
}

#[test]
fn g8vb_notes_are_engraved_one_octave_above_their_concert_pitch() {
    // F#3, G3, A3, D4 with a G clef 8vb: F#4 (first space), G4 (second line),
    // A4 (second space), D5 (fourth line) — the positions MuseScore's SVG
    // produces for this exact source.
    assert_eq!(
        engraved_lines(
            ClefType::G8Vb,
            &[(54, tpc::F_SHARP), (55, tpc::G), (57, tpc::A), (62, tpc::D)]
        ),
        vec![7, 6, 5, 2]
    );
}

#[test]
fn f8vb_notes_are_engraved_one_octave_above_their_concert_pitch() {
    // A2 and C3 under an F clef 8vb sit at A3 (top line) and two steps above
    // the top line, not at A2/C3 as under a plain bass clef.
    assert_eq!(
        engraved_lines(ClefType::F8Vb, &[(45, tpc::A), (48, tpc::C)]),
        vec![0, -2]
    );
}

#[test]
fn g8va_notes_are_engraved_one_octave_below_their_concert_pitch() {
    // A5 under a G clef 8va is written A4 (second space).
    assert_eq!(engraved_lines(ClefType::G8Va, &[(81, tpc::A)]), vec![5]);
}
