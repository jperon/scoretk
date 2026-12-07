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
// this program. See <https://www.gnu.org/licenses/gpl-3.0.html>.

//! A lyrics dash gap shorter than `lyricsDashMinLength` with
//! `lyricsDashForce` off yields `dashCount == 0`: MuseScore draws no dash at
//! all (`lyricslayout.cpp:315-359`, the drawing loop runs zero times). The
//! port must not divide the dash step by that zero count.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

fn two_syllable_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    for (tick, syllabic, text) in [
        (Fraction::ZERO, LyricsSyllabic::Begin, "ter"),
        (Fraction::new(1, 4), LyricsSyllabic::End, "num."),
    ] {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        cr.lyrics = vec![Lyrics::new(0, syllabic, text)];
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn page(score: &Score) -> DisplayList {
    let mut spec = PageSpec::from_score(score);
    // Keep the two syllables close enough that the dash gap stays below
    // `lyricsDashMaxDistance` (16 sp).
    spec.printable_width = 30 * SP;
    Engraver::new(score, spec).expect("engrave").page(0)
}

fn dashes(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Lyrics)
        .filter(|item| matches!(item.geometry, Geometry::Rect { .. }))
        .count()
}

#[test]
fn short_gap_without_forced_dash_draws_nothing() {
    let mut score = two_syllable_score();
    score.engraving.style.set_value("lyricsDashForce", "0");
    score.engraving.style.set_value("lyricsDashMinLength", "16");
    let list = page(&score);
    assert_eq!(dashes(&list), 0);
}

#[test]
fn short_gap_with_forced_dash_draws_one() {
    let mut score = two_syllable_score();
    score.engraving.style.set_value("lyricsDashForce", "1");
    score.engraving.style.set_value("lyricsDashMinLength", "16");
    let list = page(&score);
    assert_eq!(dashes(&list), 1);
}
