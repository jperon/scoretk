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
    options, style::STAFF_HEIGHT, DisplayItem, Engraver, Geometry, ItemKind, PageSpec, SP,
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

/// Morandi's measure 10: the `f` of the upbeat sits under a syllable that
/// also carries the refrain label `R.` (`… mes pas. R. Ber-…`). The stanza
/// label's leftward reach widens that segment in the lyric-spacing pass; a
/// dynamic anchored to the segment's *original* base then lands left of its
/// notehead.
fn score_with_dynamic_and_stanza() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Soprano", "S."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    for (tick, syllable, stanza, dynamic) in [
        (Fraction::ZERO, "pas", None, false),
        (Fraction::QUARTER, "Ber", Some("R."), true),
    ] {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        let mut lyric = Lyrics::new(0, LyricsSyllabic::Begin, syllable);
        if let Some(label) = stanza {
            lyric = lyric.with_stanza(label);
        }
        cr.lyrics.push(lyric);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        if dynamic {
            segment.add_annotation(track, Annotation::Dynamic(Dynamic::new("f")));
        }
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

#[test]
fn a_dynamic_stays_centred_on_its_note_when_the_syllable_carries_a_stanza_label() {
    let score = score_with_dynamic_and_stanza();
    // Cantus passes the same `lyricSize` 6 to the engraver in the private
    // Morandi render, i.e. a 3 sp lyric em.
    let spec = PageSpec {
        lyric_em_override: Some(options::lyric_em_mei(6.0)),
        ..PageSpec::default()
    };
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let glyph = page
        .items
        .iter()
        .find(|item| {
            item.kind.as_str() == "Dynamic" && page.glyph_name(item) == Some("dynamicForte")
        })
        .expect("the f dynamic");
    // MuseScore does not centre the glyph's bounding box: `doLayoutDynamic`
    // (`dynamicslayout.cpp:87-96`) shifts it so the SMuFL `opticalCenter`
    // anchor, not the bbox centre, lands on the notehead centre. Measure that
    // alignment point, as `TLayout::layoutDynamic` /
    // `TextLayout::layoutBaseTextBase` do (`tlayout.cpp:1810-1812`,
    // `textlayout.cpp:200-204`).
    let (origin_x, _) = glyph.origin();
    let mag = match glyph.geometry {
        Geometry::Glyph { mag, .. } => mag,
        _ => panic!("a dynamic is a glyph"),
    };
    let optical = scoretk_smufl::anchor(
        scoretk_smufl::glyph("dynamicForte").expect("SMuFL f glyph"),
        "opticalCenter",
    )
    .map(|(x, _)| scoretk_smufl::units_to_fixed(x) * mag / 1024)
    .unwrap_or(0);
    let f_centre = origin_x + optical;
    // The dynamic is on the second chord; its head is the rightmost one.
    let head = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&page))
        .max_by_key(|box_| box_.0)
        .expect("the second notehead");
    let head_centre = (head.0 + head.2) / 2;
    assert!(
        (f_centre - head_centre).abs() <= SP / 4,
        "a dynamic's optical centre must stay on its notehead (0.25 sp): \
         dynamic centre={f_centre}, notehead centre={head_centre}"
    );
}

#[test]
fn vocal_musescore_dynamic_uses_dynamics_size_and_goes_above_staff() {
    // MuseScore 4.7.4: `dynamicsSize` (styledef.cpp Sid::dynamicsSize, default 1.0)
    // scales the SMuFL glyph (dom/dynamic.cpp); vocal staves place dynamics above
    // when `dynamicsHairpinsAboveForVocalStaves` is set (dom/dynamic.cpp).
    let mut score = score_with_dynamic("mp");
    score.engraving.style.dynamics_size = Some(1.0);
    score.engraving.style.dynamics_above_vocal_staves = true;
    score.parts[0].instrument.id = "voice.soprano".into();

    let spec = PageSpec::from_score(&score);
    assert_eq!(spec.dynamics_size, Some(1.0));
    assert!(spec.dynamics_above_vocal_staves);
    assert_eq!(spec.vocal_parts_mask, 1, "voice.soprano should set bit 0");
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let dynamics = items_of_kind(&page, "Dynamic");
    assert_eq!(dynamics.len(), 1);
    let (mag, y) = match dynamics[0].geometry {
        Geometry::Glyph { mag, y, .. } | Geometry::Path { mag, y, .. } => (mag, y),
        other => panic!("dynamic should be a glyph, got {other:?}"),
    };
    // Size: natural SMuFL mag (1024), not the 10pt/4 fallback (~516).
    assert_eq!(mag, 1024, "dynamicsSize=1.0 => natural SMuFL mag");
    // Placement rule is applied (vocal + above-vocal-staves => origin above
    // staff, see layout.rs place_directions); autoplace may then shift for
    // collisions, so we only assert the direction is not the old "below" origin.
    let top = staff_top(&page);
    let below_origin = top + STAFF_HEIGHT + scoretk_engrave::style::DYNAMICS_POS_BELOW;
    assert!(
        y < below_origin,
        "vocal dynamic should not use the below-staff origin: y={y} below_origin={below_origin}"
    );
}

#[test]
fn default_dynamic_uses_natural_smufl_size_and_stays_below() {
    // MuseScore 4.7.4: `dynamicsSize` defaults to 1.0 ("percentage of the
    // standard size", styledef.cpp Sid::dynamicsSize). A score that does not
    // override it (no `<dynamicsSize>` in the .mscx style, or a LilyPond
    // import) uses the natural SMuFL glyph mag, not the 10pt text-em formula.
    // The point-size formula gave ~516 (half size) at any spatium because it
    // mistook the dynamic for text.
    let score = score_with_dynamic("p");
    assert_eq!(
        score.engraving.style.dynamics_size,
        Some(1.0),
        "default dynamicsSize must be 1.0 (MuseScore styledef.cpp)"
    );
    let spec = PageSpec::from_score(&score);
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let dynamics = items_of_kind(&page, "Dynamic");
    assert_eq!(dynamics.len(), 1);
    let (mag, y) = match dynamics[0].geometry {
        Geometry::Glyph { mag, y, .. } | Geometry::Path { mag, y, .. } => (mag, y),
        other => panic!("dynamic should be a glyph, got {other:?}"),
    };
    assert_eq!(mag, 1024, "default dynamicsSize=1.0 => natural SMuFL mag");
    let top = staff_top(&page);
    assert!(
        y > top + STAFF_HEIGHT,
        "non-vocal/default dynamic stays below: y={y} top={top}"
    );
}

#[test]
fn default_dynamic_size_is_independent_of_spatium() {
    // dynamicsSize is a SMuFL glyph scale ratio (styledef.cpp), not a point
    // size: a smaller spatium (e.g. 1.3mm, Minuit chrétien) must not shrink
    // the glyph. The old point-size fallback was spatium-independent too but
    // wrong (half size); the correct result is natural mag at any spatium.
    let mut score = score_with_dynamic("p");
    score.engraving.style.spatium_mm = 1.3;
    let spec = PageSpec::from_score(&score);
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let (mag, _) = match items_of_kind(&page, "Dynamic")[0].geometry {
        Geometry::Glyph { mag, y, .. } | Geometry::Path { mag, y, .. } => (mag, y),
        other => panic!("dynamic should be a glyph, got {other:?}"),
    };
    assert_eq!(mag, 1024, "natural SMuFL mag regardless of 1.3mm spatium");
}
