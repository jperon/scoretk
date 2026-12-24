// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp` (`computeUp`,
// lines 1564-1599) and `beamlayout.cpp` (lines 247-248) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! A beamed chord takes its beam's direction before voice collisions.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, Track,
};
use scoretk_engrave::{Engraver, PageLayout, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn page(score: &Score) -> PageLayout {
    let spec = PageSpec::from_score(score);
    let list = Engraver::new(score, spec.clone()).expect("engrave").page(0);
    PageLayout::from_list(&list, &spec)
}

/// One bass staff: a whole chord in voice 1, two eighths above it in voice 2.
/// Returns the x of the first notehead of each voice.
fn first_heads(beam: Option<StemDirection>) -> (i32, i32) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let start = Fraction::new(0, 4);
    let mut measure = Measure::new(0, start, Fraction::new(4, 4));
    let mut clefs = Segment::new(SegmentType::HeaderClef, start, 1);
    clefs.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::F)),
    );
    measure.add_segment(clefs);

    let mut first = Segment::new(SegmentType::ChordRest, start, 1);
    let mut chord = Chord::default();
    for (pitch, tpc) in [(37, 21), (44, 22), (49, 21)] {
        chord.notes.push(score.add_note(Note::new(pitch, tpc)));
    }
    let mut whole = ChordRest::chord(Duration::whole());
    whole.kind = ChordRestKind::Chord(chord);
    first.set_element(Track::from_raw(0), SegmentItem::ChordRest(whole));

    let mut second = Segment::new(SegmentType::ChordRest, Fraction::new(1, 8), 1);
    for (index, (segment, (pitch, tpc))) in [&mut first, &mut second]
        .into_iter()
        .zip([(52, 18), (56, 22)])
        .enumerate()
    {
        let mut chord = Chord::default();
        chord.notes.push(score.add_note(Note::new(pitch, tpc)));
        let mut eighth = ChordRest::chord(Duration::eighth());
        eighth.kind = ChordRestKind::Chord(chord);
        if index == 0 {
            eighth.engraving.beam_direction = beam;
        }
        segment.set_element(Track::from_raw(1), SegmentItem::ChordRest(eighth));
    }
    measure.add_segment(first);
    measure.add_segment(second);
    score.add_measure(measure);

    let layout = page(&score);
    let x = |id: &str| {
        layout
            .notes
            .iter()
            .find(|note| note.id == id)
            .unwrap_or_else(|| panic!("note {id}"))
            .bbox
            .x
    };
    (x("m0-s0-v0-c0-n0"), x("m0-s0-v1-c0-n0"))
}

#[test]
fn an_upward_beam_removes_the_collision_offset() {
    // By voice parity the eighths of voice 2 point down and collide.
    let (whole, eighth) = first_heads(None);
    assert!(whole > eighth, "{whole} {eighth}");
    // Their beam points up: both voices share the direction, no offset.
    let (whole, eighth) = first_heads(Some(StemDirection::Up));
    assert_eq!(whole, eighth);
}

#[test]
fn moonlight_first_page_breaks_like_musescore() {
    let bytes = include_bytes!("../../../tests/corpus/v3/moonlight.mscx");
    let score = read_score(&MsczContainer::from_bytes(bytes).expect("container")).expect("score");
    let layout = page(&score);
    let systems: Vec<Vec<usize>> = layout
        .systems
        .iter()
        .map(|system| {
            let (top, bottom) = (system.bbox.y, system.bbox.y + system.bbox.h);
            layout
                .measures
                .iter()
                .filter(|measure| {
                    let centre = measure.bbox.y + measure.bbox.h / 2;
                    (top..=bottom).contains(&centre)
                })
                .map(|measure| measure.ordinal + 1)
                .collect()
        })
        .collect();
    let expected: [&[usize]; 6] = [&[1, 2], &[3], &[4, 5, 6], &[7], &[8, 9, 10], &[11]];
    assert_eq!(systems, expected);
}
