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

//! Custom dynamic text: reference alignment, block centring and symbol runs.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

fn score_with(dynamic: Dynamic) -> Score {
    let mut score = Score::new();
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
    segment.add_annotation(track, Annotation::Dynamic(dynamic));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn engrave(dynamic: Dynamic) -> DisplayList {
    let score = score_with(dynamic);
    Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0)
}

fn custom(markup: &str, subtype: Option<&str>, text: &str) -> Dynamic {
    let mut dynamic = Dynamic::new(text);
    dynamic.custom = true;
    dynamic.markup = Some(markup.to_owned());
    dynamic.subtype = subtype.map(str::to_owned);
    dynamic
}

fn dynamic_bbox(list: &DisplayList) -> (i32, i32, i32, i32) {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Dynamic)
        .filter_map(|item| item.bbox(list))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("dynamic ink")
}

#[test]
fn p_dolce_puts_the_p_where_a_plain_p_sits() {
    let plain = engrave(Dynamic::new("p"));
    let plain_x = plain
        .items
        .iter()
        .find(|item| {
            item.kind == ItemKind::Dynamic && plain.glyph_name(item) == Some("dynamicPiano")
        })
        .expect("plain p")
        .origin()
        .0;
    let custom = engrave(custom("<sym>dynamicPiano</sym> dolce", Some("p"), "dolce"));
    let p = custom
        .items
        .iter()
        .find(|item| {
            item.kind == ItemKind::Dynamic && custom.glyph_name(item) == Some("dynamicPiano")
        })
        .expect("the p of p dolce");
    assert_eq!(p.origin().0, plain_x, "p is aligned with a plain p");
    assert!(
        custom
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Dynamic)
            .any(|item| matches!(item.geometry, Geometry::Text { .. })),
        "dolce is drawn as Edwin text"
    );
}

#[test]
fn dolce_is_centred_on_the_notehead() {
    let page = engrave(custom("dolce", Some("other-dynamics"), "dolce"));
    let (x0, _, x1, _) = dynamic_bbox(&page);
    let head = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&page))
        .expect("notehead");
    let text_centre = (x0 + x1) / 2;
    let head_centre = (head.0 + head.2) / 2;
    assert!(
        (text_centre - head_centre).abs() <= SP / 16,
        "dolce centre {text_centre} must match notehead centre {head_centre}"
    );
    assert!(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::Dynamic)
            .all(|item| matches!(item.geometry, Geometry::Text { .. })),
        "other-dynamics text is not a music glyph"
    );
}

#[test]
fn sempre_pp_draws_two_glyphs_after_the_text() {
    let page = engrave(custom(
        "sempre <sym>dynamicPiano</sym><sym>dynamicPiano</sym>",
        Some("other-dynamics"),
        "sempre",
    ));
    let text_right = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Dynamic)
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .filter_map(|item| item.bbox(&page))
        .map(|bbox| bbox.2)
        .max()
        .expect("sempre text");
    let glyphs: Vec<i32> = page
        .items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::Dynamic && page.glyph_name(item) == Some("dynamicPiano")
        })
        .map(|item| item.origin().0)
        .collect();
    assert_eq!(glyphs.len(), 2, "the two p symbols are both drawn");
    assert_eq!(
        glyphs[1] - glyphs[0],
        1298,
        "second p follows the first advance"
    );
    assert!(
        glyphs[0] > text_right,
        "the glyphs follow the text: glyphs {glyphs:?}, text right {text_right}"
    );
}

#[test]
fn custom_dynamic_is_not_reported_as_omitted() {
    let score = score_with(custom("<sym>dynamicPiano</sym> dolce", Some("p"), "dolce"));
    let report = scoretk_engrave::omitted_elements(&score, &Default::default());
    assert!(
        report.losses.iter().all(|loss| loss.item != "dynamic"),
        "a drawn custom dynamic must not be listed as omitted"
    );
}

#[test]
fn an_unknown_dynamic_glyph_is_still_reported_as_omitted() {
    let mut dynamic = Dynamic::new("n");
    dynamic.subtype = Some("n".to_owned());
    let score = score_with(dynamic);
    let report = scoretk_engrave::omitted_elements(&score, &Default::default());
    assert!(
        report.losses.iter().any(|loss| loss.item == "dynamic"),
        "a dynamic with no drawable glyph stays in the omissions"
    );
}
