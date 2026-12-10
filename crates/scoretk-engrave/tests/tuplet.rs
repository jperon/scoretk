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

//! End-to-end n-olet drawing: a triplet of beamed eighths gets one number and
//! no bracket (`Tuplet::calcHasBracket`, `dom/tuplet.cpp:229-231`), while a
//! triplet ending on a rest gets a bracket (`:214-217`).

use scoretk_core::model::{
    tpc, BeamMode, Chord, ChordRest, Clef, ClefType, Duration, DurationType, Fraction, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track, Tuplet,
    TupletNumberType,
};
use scoretk_engrave::{DisplayList, Geometry, ItemKind, PageSpec};

/// A 4/4 piano staff: a beamed triplet of eighths on beat 1, then a dotted
/// half rest. `rest_in_tuplet` replaces the last triplet chord by a rest.
fn score(rest_in_tuplet: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);

    let tuplet_id = score.add_tuplet(Tuplet::new(
        Fraction::new(3, 2),
        Fraction::new(1, 8),
        Fraction::ZERO,
        Fraction::new(1, 4),
    ));
    score.tuplet_mut(tuplet_id).number_type = TupletNumberType::Number;

    for index in 0..3_i64 {
        let tick = Fraction::new(index, 12);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        let mut chord_rest = if rest_in_tuplet && index == 2 {
            ChordRest::rest(Duration::eighth())
        } else {
            let note_id = score.add_note(Note::new(67 + index as u8, tpc::G));
            let mut chord = Chord::default();
            chord.notes.push(note_id);
            let mut chord_rest = ChordRest::chord(Duration::eighth());
            chord_rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            chord_rest
        };
        chord_rest.tuplet = Some(tuplet_id);
        chord_rest.engraving.beam_mode = match index {
            0 => BeamMode::Begin,
            1 => BeamMode::Mid,
            _ => BeamMode::End,
        };
        chord_rest.engraving.beam_start = index == 0;
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    let mut rest = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    rest.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::with_dots(DurationType::Half, 1))),
    );
    measure.add_segment(rest);
    score.add_measure(measure);
    score
}

fn render(rest_in_tuplet: bool) -> DisplayList {
    scoretk_engrave::Engraver::new(&score(rest_in_tuplet), PageSpec::default())
        .expect("engraving")
        .page(0)
}

fn tuplet_items(list: &DisplayList) -> Vec<&scoretk_engrave::DisplayItem> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Tuplet)
        .collect()
}

#[test]
fn beamed_triplet_gets_a_number_above_the_staff_without_a_bracket() {
    let page = render(false);
    let tuplets = tuplet_items(&page);
    let texts: Vec<_> = tuplets
        .iter()
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .collect();
    assert_eq!(texts.len(), 1, "one number for the triplet: {tuplets:?}");
    // No bracket: only the number is drawn (`tupletlayout.cpp:229-231`).
    assert_eq!(texts.len(), tuplets.len(), "no bracket items");
    let staff_top = page
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } if item.kind == ItemKind::StaffLine => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines");
    let (_, top, _, bottom) = texts[0].bbox(&page).expect("number ink");
    assert!(
        bottom <= staff_top,
        "number ({top}..{bottom}) must sit above the staff top {staff_top}"
    );
}

#[test]
fn triplet_ending_on_a_rest_gets_a_bracket() {
    let page = render(true);
    let tuplets = tuplet_items(&page);
    let texts = tuplets
        .iter()
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .count();
    let ink = tuplets
        .iter()
        .filter(|item| !matches!(item.geometry, Geometry::Text { .. }))
        .count();
    assert_eq!(texts, 1, "the number is still drawn");
    assert!(ink > 0, "a rest endpoint forces the bracket: {tuplets:?}");
}
