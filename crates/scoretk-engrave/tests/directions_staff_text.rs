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

//! Free `<words>` directions are `StaffText` annotations in the model
//! (`musicxml-import/direction.rs:508-517`) and must be engraved with the
//! staff-text style: above the staff, `staffTextPosAbove` -1 sp, 10 pt,
//! left aligned on the segment (`engraving/style/styledef.cpp:1311,1318-1319`).
//! A `Fine` carried by `<words>` (rather than a Marker) uses the same class.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Measure, Note, Part, Placement, RehearsalMark, Segment, SegmentItem, SegmentType, Staff,
    StaffText, Tempo, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec, SP};

fn score_with_words(text: &str) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    segment.add_annotation(track, Annotation::StaffText(StaffText::new(text)));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn staff_text_items(list: &scoretk_engrave::DisplayList) -> Vec<&scoretk_engrave::DisplayItem> {
    list.items
        .iter()
        .filter(|item| item.kind.as_str() == "StaffText")
        .collect()
}

#[test]
fn words_are_text_above_the_staff_anchored_on_the_note() {
    let score = score_with_words("Gm");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let texts = staff_text_items(&page);
    assert!(
        !texts.is_empty(),
        "a <words> direction must be engraved, no StaffText item in the SVG classes"
    );
    assert!(
        texts
            .iter()
            .all(|item| matches!(item.geometry, Geometry::Text { bold: false, .. })),
        "staffTextFontStyle is normal in 4.7.4"
    );
    let bottom = texts
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.3)
        .max()
        .expect("staff text box");
    let staff_top = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines");
    assert!(
        bottom < staff_top,
        "staff text must sit above the staff: bottom={bottom}, staff={staff_top}"
    );
    let note_left = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&page))
        .expect("notehead")
        .0;
    let left = texts
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.0)
        .min()
        .expect("text left edge");
    assert!(
        (left - note_left).abs() <= 512,
        "staff text must start on its segment: left={left}, note={note_left}"
    );
}

#[test]
fn fine_written_as_words_is_staff_text_not_a_marker() {
    let score = score_with_words("Fine");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    assert!(
        !staff_text_items(&page).is_empty(),
        "a <words>Fine</words> must be drawn as StaffText when it is not a Marker"
    );
    assert!(
        !page.items.iter().any(|item| item.kind == ItemKind::Marker),
        "a words-only Fine must not be duplicated as a repeat Marker"
    );
}

/// One segment carrying four above-staff directions: the scoretk model
/// keeps annotations in insertion order, like MuseScore's segment elements.
fn score_with_above_directions() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    segment.add_annotation(track, Annotation::Tempo(Tempo::new("Adagio sostenuto")));
    segment.add_annotation(
        track,
        Annotation::StaffText(StaffText::new(
            "Si deve suonare tutto questo pezzo delicatissimamente e senza sordini",
        )),
    );
    segment.add_annotation(track, Annotation::RehearsalMark(RehearsalMark::new("A")));
    let mut dynamic = Dynamic::new("ff");
    dynamic.placement = Placement::Above;
    segment.add_annotation(track, Annotation::Dynamic(dynamic));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn above_staff_directions_at_one_segment_are_stacked_clear_of_each_other() {
    // `Autoplace::autoplaceSegmentElement` measures the distance from the
    // skyline to the *whole* shape of the incoming item and pushes it up
    // (`autoplace.cpp:75,84,101-119`, `skyline.cpp:208-215`). Tempo,
    // StaffText, rehearsal mark and an above-staff dynamic share this
    // segment's x, so their boxes must not overlap.
    let page = Engraver::new(&score_with_above_directions(), PageSpec::default())
        .expect("engrave")
        .page(0);
    let kinds = [
        ItemKind::StaffText,
        ItemKind::Tempo,
        ItemKind::RehearsalMark,
        ItemKind::Dynamic,
    ];
    let boxes: Vec<_> = kinds
        .iter()
        .map(|kind| {
            let boxes: Vec<_> = page
                .items
                .iter()
                .filter(|item| item.kind == *kind)
                .filter_map(|item| item.bbox(&page))
                .collect();
            assert!(!boxes.is_empty(), "{kind:?} was not drawn");
            (
                kind,
                (
                    boxes.iter().map(|box_| box_.0).min().unwrap(),
                    boxes.iter().map(|box_| box_.1).min().unwrap(),
                    boxes.iter().map(|box_| box_.2).max().unwrap(),
                    boxes.iter().map(|box_| box_.3).max().unwrap(),
                ),
            )
        })
        .collect();
    for (index, (kind, first)) in boxes.iter().enumerate() {
        for (other, second) in &boxes[index + 1..] {
            let overlap = first.0 < second.2
                && second.0 < first.2
                && first.1 < second.3
                && second.1 < first.3;
            assert!(
                !overlap,
                "{kind:?} overlaps {other:?}: {first:?} {second:?}"
            );
        }
    }
}

#[test]
fn a_staff_text_longer_than_the_page_wraps_inside_the_printable_width() {
    // A segment-attached StaffText is not laid out to its parent's width in
    // MuseScore 4.7.4 (`textlayout.cpp:56,84,174-199`), so a long run used to
    // run past the page edge and get cut. The engraver shifts it to the left
    // margin and wraps it instead.
    let long = "Si deve suonare tutto questo pezzo delicatissimamente e senza sordini";
    let spec = PageSpec::default();
    let right = spec.margin_left + spec.printable_width;
    let page = Engraver::new(&score_with_words(long), spec.clone())
        .expect("engrave")
        .page(0);
    let boxes: Vec<_> = staff_text_items(&page)
        .into_iter()
        .filter_map(|item| item.bbox(&page))
        .collect();
    assert!(boxes.len() > 1, "the long run must wrap: {boxes:?}");
    for (left, _, _, right_edge) in &boxes {
        assert!(
            *left >= spec.margin_left - SP / 2,
            "a line starts before the left margin: {boxes:?}"
        );
        assert!(
            *right_edge <= right + SP / 2,
            "a line reaches past the right margin: {boxes:?}"
        );
    }
    let staff_top = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines");
    assert!(
        boxes.iter().all(|(_, _, _, bottom)| *bottom <= staff_top),
        "the wrapped lines must stay above the staff: {boxes:?}, staff={staff_top}"
    );
}

#[test]
fn staff_text_follows_the_lyric_text_size_override() {
    let score = score_with_words("Gm");
    let normal = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let spec = PageSpec {
        lyric_em_override: Some(scoretk_engrave::options::lyric_em_mei(6.0)),
        ..PageSpec::default()
    };
    let bigger = Engraver::new(&score, spec).expect("engrave").page(0);
    let size = |list: &scoretk_engrave::DisplayList| {
        staff_text_items(list)
            .into_iter()
            .filter_map(|item| match item.geometry {
                Geometry::Text { size, .. } => Some(size),
                _ => None,
            })
            .next()
            .expect("a text glyph")
    };
    assert!(
        size(&bigger) > size(&normal),
        "staff text must follow the lyric em: {} -> {}",
        size(&normal),
        size(&bigger)
    );
}
