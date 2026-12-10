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

//! A sung staff reduced to two staves (SATB) often carries its lyrics on the
//! upper staff only. With `syllabic_beams`, the eighths of that staff are
//! broken at every syllable, but the lower staff — which has no lyric of its
//! own in the measure — must borrow the syllable ticks of the nearest sung
//! staff above it inside the same normal bracket (`StaffBracket` kind 0,
//! `crates/scoretk-core/src/model/part.rs:367`), or its eighths stay beamed
//! across syllables. A piano brace (kind 1) is never affected, and outside
//! any normal bracket nothing changes.

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StaffBracket, TimeSig,
    Track,
};
use scoretk_engrave::{DisplayList, Engraver, ItemKind, PageSpec};

const EIGHTHS: usize = 8;

/// Four staves under one measure of eighth notes, explicitly beamed as one
/// group: a two-staff choir (lyrics on the upper staff only) over a piano.
/// `normal_bracket` puts a kind-0 bracket of span 2 on the first choir staff.
fn score(normal_bracket: bool) -> Score {
    let mut score = Score::new();
    let choir = score.add_part(Part::new("Soprano and Alto", "S/A"));
    let upper = score.add_staff_with(choir, Staff::new(choir));
    let lower = score.add_staff(choir);
    let piano = score.add_part(Part::new("Piano", "Pno."));
    let piano_upper = score.add_staff_with(piano, Staff::new(piano));
    let piano_lower = score.add_staff(piano);
    if normal_bracket {
        score.staves[upper.index()].brackets.push(StaffBracket {
            kind: 0,
            span: 2,
            visible: true,
        });
    }
    score.staves[piano_upper.index()]
        .brackets
        .push(StaffBracket {
            kind: 1,
            span: 2,
            visible: true,
        });

    let staffs = [upper, lower, piano_upper, piano_lower];
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    for &staff in &staffs {
        let track = Track::new(staff, 0);
        let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 4);
        clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
        measure.add_segment(clef);
        let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 4);
        time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(time);
    }
    for (staff_index, &staff) in staffs.iter().enumerate() {
        for index in 0..EIGHTHS {
            let note = score.add_note(Note::new(60 + index as u8, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::eighth());
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            cr.engraving.beam_mode = if index == 0 {
                BeamMode::Begin
            } else {
                BeamMode::Mid
            };
            cr.engraving.beam_start = index == 0;
            if staff_index == 0 {
                cr.lyrics.push(Lyrics::new(0, LyricsSyllabic::Single, "la"));
            }
            let mut segment =
                Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 8), 4);
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
        }
    }
    score.add_measure(measure);
    score
}

fn count_on(page: &DisplayList, staff: usize, kind: ItemKind) -> usize {
    page.items
        .iter()
        .filter(|item| item.kind == kind && item.source.staff() == Some(staff))
        .count()
}

#[test]
fn an_unsung_staff_under_a_normal_bracket_borrows_the_syllable_ticks_above() {
    let page = Engraver::new(&score(true), PageSpec::default())
        .expect("engraving")
        .page(0);
    assert_eq!(
        count_on(&page, 0, ItemKind::Beam),
        0,
        "the sung staff keeps its own syllabic breaks"
    );
    assert_eq!(
        count_on(&page, 1, ItemKind::Beam),
        0,
        "the unsung staff under the same normal bracket borrows the ticks above"
    );
    assert_eq!(
        count_on(&page, 1, ItemKind::Flag),
        EIGHTHS,
        "the borrowed breaks leave a flag on every eighth"
    );
    assert!(
        count_on(&page, 2, ItemKind::Beam) >= 1 && count_on(&page, 3, ItemKind::Beam) >= 1,
        "the piano brace below stays beamed"
    );
}

#[test]
fn without_a_normal_bracket_the_unsung_staff_stays_beamed() {
    let page = Engraver::new(&score(false), PageSpec::default())
        .expect("engraving")
        .page(0);
    assert_eq!(
        count_on(&page, 0, ItemKind::Beam),
        0,
        "the sung staff still breaks at its own syllables"
    );
    assert!(
        count_on(&page, 1, ItemKind::Beam) >= 1,
        "outside any normal bracket, no ticks are borrowed"
    );
}
