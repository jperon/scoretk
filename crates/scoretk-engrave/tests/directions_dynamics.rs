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

//! A `<dynamics>` direction must be engraved: MuseScore puts a SMuFL
//! `dynamic*` glyph below the staff, centred on the notehead
//! (`dynamicsPlacement` BELOW, `dynamicsPosBelow` (0, 2), `centerOnNotehead`
//! true in `engraving/style/styledef.cpp:763-769`, `DynamicsLayout::
//! doLayoutDynamic` in `dynamicslayout.cpp:64-96`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Lyrics, LyricsSyllabic, Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig,
    Track,
};
use scoretk_engrave::{
    style::STAFF_HEIGHT, DisplayItem, Engraver, Geometry, ItemKind, PageSpec, SP,
};

fn score_with_dynamic(text: &str) -> scoretk_core::model::Score {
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
    segment.add_annotation(track, Annotation::Dynamic(Dynamic::new(text)));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn items_of_kind<'a>(list: &'a scoretk_engrave::DisplayList, class: &str) -> Vec<&'a DisplayItem> {
    list.items
        .iter()
        .filter(|item| item.kind.as_str() == class)
        .collect()
}

fn staff_top(list: &scoretk_engrave::DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

/// The same score with a syllable on the dynamic's note: a direction below
/// the staff must clear the lyric ink, as MuseScore's skyline does.
fn score_with_dynamic_and_lyrics() -> scoretk_core::model::Score {
    let mut score = score_with_dynamic("f");
    if let Some(segment) = score.measures[0]
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
    {
        if let Some(SegmentItem::ChordRest(chord_rest)) = segment.element_mut(Track::from_raw(0)) {
            chord_rest.lyrics.push(Lyrics::new(
                0,
                LyricsSyllabic::Single,
                "a rather long syllable",
            ));
        }
    }
    score
}

#[test]
fn a_dynamic_is_a_glyph_below_the_staff_centred_on_the_note() {
    let score = score_with_dynamic("f");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let dynamics = items_of_kind(&page, "Dynamic");
    assert!(
        !dynamics.is_empty(),
        "a <dynamics> direction must be engraved, no Dynamic item in the SVG classes"
    );
    let glyph = dynamics
        .iter()
        .find(|item| page.glyph_name(item) == Some("dynamicForte"))
        .expect("the f dynamic is the SMuFL dynamicForte glyph");
    let (x0, y0, x1, _) = glyph.bbox(&page).expect("dynamic box");
    let top = staff_top(&page);
    assert!(
        y0 > top + STAFF_HEIGHT - SP / 2,
        "a dynamic must sit below the staff: top={y0}, staff bottom={}",
        top + STAFF_HEIGHT
    );
    let head = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&page))
        .expect("the notehead");
    let head_centre = (head.0 + head.2) / 2;
    assert!(
        ((x0 + x1) / 2 - head_centre).abs() <= SP,
        "the dynamic must be centred on the notehead: centre={}, head={head_centre}",
        (x0 + x1) / 2
    );
}

#[test]
fn a_dynamic_sits_between_the_staff_and_the_first_lyric_line() {
    let score = score_with_dynamic_and_lyrics();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let dynamic = items_of_kind(&page, "Dynamic")
        .into_iter()
        .filter_map(|item| item.bbox(&page))
        .next()
        .expect("a dynamic");
    let staff_bottom = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .max()
        .expect("staff lines");
    let lyric_top = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Lyrics)
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.1)
        .min()
        .expect("a syllable");
    assert!(
        dynamic.1 > staff_bottom,
        "the dynamic must be below the staff: top={}, staff bottom={staff_bottom}",
        dynamic.1
    );
    assert!(
        dynamic.3 < lyric_top,
        "the dynamic must clear the first lyric line above it: dynamic bottom={}, lyrics top={lyric_top}",
        dynamic.3
    );
}
