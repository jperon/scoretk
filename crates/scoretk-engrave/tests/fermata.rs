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

//! A point d'orgue is a segment annotation: it must be engraved above (or
//! below) the staff, centred on the chord/rest of its track.
//! // Port of `TLayout::layoutFermata` (`rendering/score/tlayout.cpp:1890-
//! 1950`): `ChordLayout::centerX` / `Rest::centerX`, then
//! `fermataPosAbove` -0.5 sp (`styledef.cpp:1954-1956`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fermata,
    FermataType, Fraction, Measure, Note, Part, Placement, Score, Segment, SegmentItem,
    SegmentType, Staff, Track,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec};

type Box = (i32, i32, i32, i32);

fn measure_with(index: usize, start: Fraction, len: Fraction) -> Measure {
    let mut measure = Measure::new(index, start, len);
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    measure
}

/// Whole note (measure 0) then a dotted half rest filling a 3/4 measure
/// (measure 1), each carrying a normal point d'orgue.
fn score_with_fermatas(placement: Placement) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);

    let mut measure = measure_with(0, Fraction::ZERO, Fraction::new(4, 4));
    let note = score.add_note(Note::new(67, 4));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::whole());
    cr.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(cr));
    let mut fermata = Fermata::new(FermataType::Normal);
    fermata.placement = placement;
    segment.add_annotation(track, Annotation::Fermata(fermata));
    measure.add_segment(segment);
    score.add_measure(measure);

    let mut measure = measure_with(1, Fraction::new(1, 1), Fraction::new(3, 4));
    let rest = ChordRest::rest(Duration::with_dots(DurationType::Half, 1));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 1), 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    let mut fermata = Fermata::new(FermataType::Normal);
    fermata.placement = placement;
    segment.add_annotation(track, Annotation::Fermata(fermata));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn bounds(page: &scoretk_engrave::DisplayList, kind: ItemKind) -> Vec<Box> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn centre_x(box_: Box) -> i32 {
    (box_.0 + box_.2) / 2
}

#[test]
fn fermatas_are_above_the_staff_centred_on_note_and_measure_rest() {
    let score = score_with_fermatas(Placement::Above);
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let staff_top = bounds(&page, ItemKind::StaffLine)
        .iter()
        .map(|box_| box_.1)
        .min()
        .expect("staff lines");
    let fermatas: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Fermata)
        .map(|item| (page.glyph_name(item), item.bbox(&page).expect("bbox")))
        .collect();
    assert_eq!(fermatas.len(), 2, "note and measure rest: {fermatas:?}");
    for (name, box_) in &fermatas {
        assert_eq!(*name, Some("fermataAbove"));
        assert!(
            box_.3 <= staff_top,
            "a point d'orgue above the staff: {box_:?} staff {staff_top}"
        );
    }
    let notehead = bounds(&page, ItemKind::Notehead)[0];
    let rest = bounds(&page, ItemKind::Rest)[0];
    assert!(
        (centre_x(fermatas[0].1) - centre_x(notehead)).abs() <= 1,
        "centred on the notehead: {} vs {}",
        centre_x(fermatas[0].1),
        centre_x(notehead)
    );
    assert!(
        (centre_x(fermatas[1].1) - centre_x(rest)).abs() <= 1,
        "centred on the full-measure rest: {} vs {}",
        centre_x(fermatas[1].1),
        centre_x(rest)
    );
}

#[test]
fn a_fermata_below_the_staff_uses_the_below_glyph() {
    let score = score_with_fermatas(Placement::Below);
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let staff_bottom = bounds(&page, ItemKind::StaffLine)
        .iter()
        .map(|box_| box_.3)
        .max()
        .expect("staff lines");
    let fermatas: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Fermata)
        .map(|item| (page.glyph_name(item), item.bbox(&page).expect("bbox")))
        .collect();
    assert_eq!(fermatas.len(), 2, "{fermatas:?}");
    for (name, box_) in &fermatas {
        assert_eq!(*name, Some("fermataBelow"));
        assert!(
            box_.1 >= staff_bottom,
            "a point d'orgue below the staff: {box_:?} staff {staff_bottom}"
        );
    }
}
