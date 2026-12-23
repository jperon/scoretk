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

//! Side of the ties without voices, `SlurTieLayout::calculateDirection(Tie*)`
//! (`slurtielayout.cpp:3005-3125`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, TimeSig, Track,
};
use scoretk_engrave::atoms::compute;

/// One note of the tied chord: `(pitch, tpc, tie)`.
#[derive(Clone, Copy)]
struct Spec(u8, i8, Tie);

#[derive(Clone, Copy, PartialEq)]
enum Tie {
    No,
    Auto,
    Invisible,
    Up(bool),
}

const E4: (u8, i8) = (64, 18);
const F4: (u8, i8) = (65, 13);
const G4: (u8, i8) = (67, 15);
const A4: (u8, i8) = (69, 17);
const C5: (u8, i8) = (72, 14);
const E5: (u8, i8) = (76, 18);
const G5: (u8, i8) = (79, 15);

fn note((pitch, tpc): (u8, i8), tie: Tie) -> Spec {
    Spec(pitch, tpc, tie)
}

/// Two quarter chords of the same notes, tied as `specs` says, and the side of
/// each drawn tie by ascending rank in the chord (`true` = up).
fn ties(specs: &[Spec], stems: [StemDirection; 2]) -> Vec<(u32, bool)> {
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
    for (quarter, stem) in (0..).zip(stems) {
        let mut chord = Chord::default();
        chord.engraving.stem = stem;
        for spec in specs {
            chord.notes.push(score.add_note(Note::new(spec.0, spec.1)));
        }
        ids.push(chord.notes.clone());
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        let tick = Fraction::new(quarter, 4);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    for (index, spec) in specs.iter().enumerate() {
        if spec.2 == Tie::No {
            continue;
        }
        let (from, to) = (ids[0][index], ids[1][index]);
        let start = &mut score.notes[from.index()];
        start.tie_forward = Some(to);
        start.tie_forward_visible = spec.2 != Tie::Invisible;
        if let Tie::Up(up) = spec.2 {
            start.tie_up = Some(up);
        }
        score.notes[to.index()].tie_back = Some(from);
    }
    score.add_measure(measure);
    let mut sides: Vec<(u32, bool)> = compute(&score)[0][0]
        .curves
        .iter()
        .map(|curve| (curve.start.note.expect("a tie").note, curve.up))
        .collect();
    sides.sort_unstable();
    sides
}

const AUTO: [StemDirection; 2] = [StemDirection::Auto; 2];

#[test]
fn a_single_note_with_mixed_stems_ties_upwards() {
    // `:3035-3036`.
    let stems = [StemDirection::Up, StemDirection::Down];
    assert_eq!(ties(&[note(E4, Tie::Auto)], stems), [(0, true)]);
}

#[test]
fn the_ties_of_a_spread_chord_part_ways() {
    let chord = [note(G4, Tie::Auto), note(E5, Tie::Auto)];
    assert_eq!(ties(&chord, AUTO), [(0, false), (1, true)]);
}

#[test]
fn a_second_is_the_pivot() {
    // `:3045-3066`, `:3112-3119`.
    let chord = [note(F4, Tie::Auto), note(G4, Tie::Auto)];
    assert_eq!(ties(&chord, AUTO), [(0, false), (1, true)]);
}

#[test]
fn the_middle_of_three_ties_opposes_the_stem() {
    // `:3106-3108`; the stem is up.
    let chord = [F4, A4, C5].map(|pitch| note(pitch, Tie::Auto));
    assert_eq!(ties(&chord, AUTO), [(0, false), (1, false), (2, true)]);
}

#[test]
fn the_only_tie_of_a_chord_follows_the_note_counts() {
    // `:3099-3105`: nothing above, one note below, so up despite the up stem.
    let chord = [note(F4, Tie::No), note(A4, Tie::Auto)];
    assert_eq!(ties(&chord, AUTO), [(1, true)]);
    // An invisible tie above is still a `tieFor()`: the middle one goes down.
    let chord = [
        note(C5, Tie::No),
        note(E5, Tie::Auto),
        note(G5, Tie::Invisible),
    ];
    assert_eq!(ties(&chord, AUTO), [(1, false)]);
}

#[test]
fn an_explicit_side_wins() {
    let chord = [note(G4, Tie::Up(true)), note(E5, Tie::Up(false))];
    assert_eq!(ties(&chord, AUTO), [(0, true), (1, false)]);
}
