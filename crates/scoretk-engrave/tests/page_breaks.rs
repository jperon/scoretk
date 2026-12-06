// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests de gravure d'un saut de page explicite.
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

//! Un `Measure::page_break` force une nouvelle page (`pagelayout.cpp:246,266`)
//! même quand les deux systèmes tiennent sur la même page.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StaffId, Track,
};
use scoretk_engrave::Engraver;

fn score() -> (Score, StaffId) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    for index in 0..4 {
        let mut measure = Measure::new(index, Fraction::ZERO, Fraction::ONE);
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::new(staff, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        if index == 1 {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    (score, staff)
}

#[test]
fn a_page_break_starts_a_new_page() {
    let (plain, _) = score();
    let plain = Engraver::from_score(&plain).expect("engraving");
    assert_eq!(plain.page_count(), 1, "the two systems fit on one page");
    assert_eq!(plain.systems().len(), 2);

    let (mut score, _) = score();
    score.measures[1].set_page_break();
    let engraver = Engraver::from_score(&score).expect("engraving");
    assert_eq!(engraver.systems().len(), 2);
    assert_eq!(engraver.systems()[0].page, 0);
    assert_eq!(
        engraver.systems()[1].page,
        1,
        "the explicit page break moves the second system to page 2"
    );
    assert_eq!(engraver.page_count(), 2);
}

#[test]
fn a_line_break_does_not_start_a_new_page() {
    let (score, _) = score();
    let engraver = Engraver::from_score(&score).expect("engraving");
    assert_eq!(engraver.systems().len(), 2);
    assert!(
        engraver.systems().iter().all(|system| system.page == 0),
        "the encoded line break only ends a system"
    );
}
