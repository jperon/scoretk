// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp`
// (`centerElementsBetweenStaves`) of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust) in
// 2026.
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

//! Dynamics and hairpins centred between the staves of a piano.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Hairpin, HairpinType, Measure, Note, Part, Placement, Score, Segment, SegmentItem, SegmentType,
    Spanner, SpannerAnchor, SpannerType, Staff, Track, UserOffset,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const SP: i32 = 1024;

/// One 4/4 measure of quarters on two staves of one part, in the middle of
/// each staff; the dynamic is on staff `staff`.
fn score(template: &str, staff: usize, offset: Option<UserOffset>, hairpin: bool) -> Score {
    let mut score = Score::new();
    let mut part = Part::new("Instrument", "I.");
    part.instrument.musescore_id = Some(template.into());
    let part = score.add_part(part);
    score.add_staff_with(part, Staff::new(part));
    score.add_staff_with(part, Staff::new(part));
    let start = Fraction::new(0, 4);
    let mut measure = Measure::new(0, start, Fraction::new(4, 4));
    let tracks = [Track::from_raw(0), Track::from_raw(4)];
    let staves = [(ClefType::G, 67, 15), (ClefType::F, 50, 16)];
    let mut clefs = Segment::new(SegmentType::HeaderClef, start, 2);
    for (track, (clef, _, _)) in tracks.into_iter().zip(staves) {
        clefs.set_element(track, SegmentItem::Clef(Clef::new(clef)));
    }
    measure.add_segment(clefs);
    for beat in 0..4 {
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(beat, 4), 2);
        for (track, (_, pitch, tpc)) in tracks.into_iter().zip(staves) {
            let mut chord = Chord::default();
            chord.notes.push(score.add_note(Note::new(pitch, tpc)));
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.kind = ChordRestKind::Chord(chord);
            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
        }
        if beat == 0 {
            segment.add_annotation(tracks[staff], Annotation::Dynamic(Dynamic::new("p")));
            segment.annotations.last_mut().expect("dynamic").offset = offset;
        }
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    if hairpin {
        let mut spanner = Spanner::new(
            SpannerType::Hairpin(HairpinType::Crescendo),
            SpannerAnchor::new(Fraction::new(0, 4), tracks[staff]),
            SpannerAnchor::new(Fraction::new(3, 4), tracks[staff]),
        );
        let mut detail = Hairpin::new();
        detail.placement = Placement::Below;
        spanner.hairpin = Some(detail);
        score.add_spanner(spanner);
    }
    score
}

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

/// Top and bottom of the ink of the dynamic.
fn dynamic(list: &DisplayList) -> (i32, i32) {
    let bbox = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Dynamic)
        .and_then(|item| item.bbox(list))
        .expect("dynamic");
    (bbox.1, bbox.3)
}

/// The y of the ten staff lines, top to bottom.
fn lines(list: &DisplayList) -> Vec<i32> {
    let mut lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(list))
        .map(|b| (b.1 + b.3) / 2)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines.len(), 10, "{lines:?}");
    lines
}

/// Axis of the hairpin: the middle of its two strokes' starts.
fn axis(list: &DisplayList) -> i32 {
    let starts: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Hairpin)
        .filter_map(|item| match item.geometry {
            Geometry::Beam { y1, width, .. } => Some(y1 + width / 2),
            _ => None,
        })
        .collect();
    (starts[0] + starts[1]) / 2
}

/// Room above and below the dynamic between the two staves.
fn room(list: &DisplayList) -> (i32, i32) {
    let lines = lines(list);
    let (top, bottom) = dynamic(list);
    (top - lines[4], lines[5] - bottom)
}

#[test]
fn a_dynamic_is_centred_between_the_staves_of_a_piano() {
    let (above, below) = room(&engrave(&score("piano", 0, None, false)));
    assert!((above - below).abs() <= SP / 4, "{above} {below}");
}

#[test]
fn a_dynamic_and_its_hairpin_are_centred_at_one_height() {
    let page = engrave(&score("piano", 0, None, true));
    let control = engrave(&score("flute", 0, None, true));
    let optical = |list: &DisplayList| {
        let y = list.items.iter().find_map(|item| match item.geometry {
            Geometry::Glyph { y, .. } if item.kind == ItemKind::Dynamic => Some(y),
            _ => None,
        });
        y.expect("dynamic") - (0.46 * f64::from(SP)) as i32
    };
    assert!((optical(&page) - axis(&page)).abs() <= 2);
    let moved = axis(&page) - lines(&page)[4];
    let still = axis(&control) - lines(&control)[4];
    assert!((moved - still).abs() > SP / 4, "{moved} {still}");
}

/// A 3.x file without `id` on `<Instrument>`: MuseScore deduces the template
/// from the sound (`Instrument::updateInstrumentId`).
#[test]
fn a_piano_without_template_identifier_is_centred_by_its_sound() {
    let mut score = score("", 0, None, false);
    score.parts[0].instrument.id = "keyboard.piano".into();
    let (above, below) = room(&engrave(&score));
    assert!((above - below).abs() <= SP / 4, "{above} {below}");
}

#[test]
fn a_single_staff_instrument_keeps_the_style_position() {
    let (above, below) = room(&engrave(&score("flute", 0, None, false)));
    assert!((above - below).abs() > SP / 2, "{above} {below}");
}

#[test]
fn a_dynamic_below_the_last_staff_does_not_move() {
    let under = |template| {
        let page = engrave(&score(template, 1, None, false));
        dynamic(&page).0 - lines(&page)[9]
    };
    assert_eq!(under("piano"), under("flute"));
}

#[test]
fn a_dynamic_moved_by_hand_does_not_move() {
    let under = |template| {
        let offset = Some(UserOffset { x: 0.0, y: 2.5 });
        let page = engrave(&score(template, 0, offset, false));
        dynamic(&page).0 - lines(&page)[4]
    };
    assert_eq!(under("piano"), under("flute"));
}
