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

//! Facade exposure of `excludeParts` and `measureRange`: cantus engraves the
//! source bytes directly instead of rewriting a MusicXML without parts or
//! with a sliced measure list.

#![cfg(feature = "engrave")]

use scoretk::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk::{engrave, engrave_page_svg, EngraveOptions, MeasureRange};

fn score() -> Score {
    let mut score = Score::new();
    let mut staves = Vec::new();
    for index in 0..3 {
        let part = score.add_part(Part::new(format!("Part {index}"), format!("P{index}.")));
        staves.push(score.add_staff_with(part, Staff::new(part)));
    }
    for number in 0..3 {
        let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
        for (index, staff) in staves.iter().enumerate() {
            let track = Track::new(*staff, 0);
            if number == 0 {
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
                measure.add_segment(clef);
                let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
                key.set_element(track, SegmentItem::KeySig(KeySig::new(Key::C)));
                measure.add_segment(key);
                let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
                measure.add_segment(time);
            }
            let id = score.add_note(Note::new(60 + index as u8 + number as u8, 14));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let mut cr = ChordRest::chord(Duration::whole());
            cr.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            segment.set_element(track, SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }
    score
}

#[test]
fn facade_excludes_a_part_and_keeps_the_full_score_ids() {
    let options = EngraveOptions {
        exclude_parts: vec![1],
        measure_range: Some(MeasureRange { start: 1, end: 3 }),
        ..EngraveOptions::default()
    };
    let handle = engrave(score(), &options).expect("gravure");
    let svg = String::from_utf8(engrave_page_svg(&handle, 0)).expect("SVG UTF-8");
    assert!(svg.contains("data-staff=\"0\""));
    assert!(svg.contains("data-staff=\"2\""));
    assert!(!svg.contains("data-staff=\"1\""), "part 1 is excluded");
    assert!(svg.contains("data-ordinal=\"1\""));
    assert!(svg.contains("data-ordinal=\"2\""));
    assert!(
        !svg.contains("data-ordinal=\"0\""),
        "range starts at measure 1"
    );
    assert!(svg.contains("id=\"m2-s2-v0-c0-n0\""), "full-score note id");
}
