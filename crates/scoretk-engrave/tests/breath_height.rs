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

//! Vertical position of breaths and caesuras.
//!
//! MuseScore 4.7.4: `TLayout::layoutBreath`
//! (`engraving/rendering/score/tlayout.cpp:1475-1503`) fixes `posY` and
//! `posX = -bbox.right()` and never calls `Autoplace`; the breath is laid out
//! by `MeasureLayout::layoutMeasure` (`measurelayout.cpp:1085-1092`). Its
//! fixed box is nevertheless added to the staff skyline by
//! `SystemLayout::createSkylines` (`systemlayout.cpp:1641-1694`), so the signs
//! laid out afterwards (dynamics, tempo, volta, texts) clear it.

use scoretk_core::model::{
    Annotation, Breath, BreathType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration,
    Dynamic, Fraction, Measure, Note, Part, Placement, Score, Segment, SegmentItem, SegmentType,
    Staff, TimeSig, Track, UserOffset,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

type BBox = (i32, i32, i32, i32);

fn score_with(
    kind: BreathType,
    placement: Placement,
    pitch: u8,
    annotation: Option<(Annotation, Option<UserOffset>)>,
) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(2, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(pitch, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    if let Some((annotation, offset)) = annotation {
        segment.add_annotation(track, annotation);
        if let Some(offset) = offset {
            segment.annotations.last_mut().expect("annotation").offset = Some(offset);
        }
    }
    measure.add_segment(segment);
    let mut breath = Segment::new(SegmentType::Breath, Fraction::new(1, 4), 1);
    breath.set_element(
        track,
        SegmentItem::Breath(Breath {
            kind,
            placement,
            pause_ms: None,
        }),
    );
    measure.add_segment(breath);
    let mut rest = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    rest.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    measure.add_segment(rest);
    score.add_measure(measure);
    score
}

fn engrave(kind: BreathType, placement: Placement, pitch: u8) -> DisplayList {
    let score = score_with(kind, placement, pitch, None);
    Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0)
}

fn staff_top(page: &DisplayList) -> i32 {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

fn breath_bbox(page: &DisplayList) -> BBox {
    let mut boxes = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Breath)
        .filter_map(|item| item.bbox(page));
    let breath = boxes.next().expect("one breath");
    assert!(boxes.next().is_none(), "one breath only");
    breath
}

fn near(value: i32, expected: i32, what: &str) {
    assert!(
        (value - expected).abs() <= 2,
        "{what}: {value} != {expected}"
    );
}

/// `units_to_fixed` of a Leland glyph height: `(units * 1024 + 125) / 250`.
const fn fixed_units(units: i32) -> i32 {
    (units * 1024 + 125) / 250
}

#[test]
fn a_caesura_is_centred_on_the_staff_top_line() {
    // `TLayout::layoutBreath` (`tlayout.cpp:1485-1491`):
    //   posY = symHeight / 2
    // with no autoplace. `caesuraCurved` has bbox height 491 font units
    // (`glyphs.rs`), i.e. fixed_units(491) = 2011 fixed units. The glyph's
    // origin sits at the bottom of its box, so the box spans
    // `staff_top + 1005 - 2011 = staff_top - 1006` to `staff_top + 1005`.
    let page = engrave(BreathType::CaesuraCurved, Placement::Above, 71);
    let top = staff_top(&page);
    let (_, y0, _, y1) = breath_bbox(&page);
    let height = fixed_units(491);
    near(y0, top - (height - height / 2), "caesura top");
    near(y1, top + height / 2, "caesura bottom");
}

#[test]
fn a_caesura_height_does_not_depend_on_a_high_neighbour_note() {
    // A high note on the preceding chord changes the staff skyline but not
    // `layoutBreath`'s `posY` (`tlayout.cpp:1475-1503`).
    let low = engrave(BreathType::CaesuraCurved, Placement::Above, 60);
    let high = engrave(BreathType::CaesuraCurved, Placement::Above, 96);
    assert_eq!(
        breath_bbox(&low).1,
        breath_bbox(&high).1,
        "caesura top moves with the neighbour note"
    );
    assert_eq!(
        breath_bbox(&low).3,
        breath_bbox(&high).3,
        "caesura bottom moves with the neighbour note"
    );
}

#[test]
fn a_comma_above_sits_half_a_space_above_the_staff_whatever_the_neighbour() {
    // `TLayout::layoutBreath` (`tlayout.cpp:1495-1498`): above a non-caesura
    // breath `posY = -0.5 sp`. `breathMarkComma` has bbox height 321 font
    // units -> fixed_units(321) = 1315; the origin is its bottom edge, so the
    // box is `staff_top - 512 - 1315 .. staff_top - 512`.
    let height = fixed_units(321);
    for pitch in [60, 96] {
        let page = engrave(BreathType::Comma, Placement::Above, pitch);
        let top = staff_top(&page);
        let (_, y0, _, y1) = breath_bbox(&page);
        near(y0, top - SP / 2 - height, "comma top");
        near(y1, top - SP / 2, "comma bottom");
    }
}

#[test]
fn a_comma_below_sits_half_a_space_below_the_staff() {
    // `TLayout::layoutBreath` (`tlayout.cpp:1484,1495-1498`): below a
    // non-caesura breath
    //   posY = staffHeight + 0.5 sp + symHeight
    // with `breathMarkComma` height 1315 fixed units; its origin is the bottom
    // edge, so the box starts at `staff_bottom + 512` after `staffHeight` is
    // scaled by the staff magnitude.
    let page = engrave(BreathType::Comma, Placement::Below, 71);
    let top = staff_top(&page);
    let staff_bottom = top + 4 * SP;
    let height = fixed_units(321);
    let (_, y0, _, y1) = breath_bbox(&page);
    near(y0, staff_bottom + SP / 2, "comma below top");
    near(y1, staff_bottom + SP / 2 + height, "comma below bottom");
}

#[test]
fn a_neighbouring_dynamic_clears_the_caesura_shape_in_the_skyline() {
    // `SystemLayout::createSkylines` (`systemlayout.cpp:1641-1694`) adds the
    // breath's fixed shape to the staff skyline before any direction is laid
    // out. A dynamic on the preceding segment, shifted right by its user
    // offset so that its ink overlaps the caesura horizontally, must therefore
    // sit `minVerticalDistance` (0.5 sp, `styledef.cpp:749`) above the
    // caesura's top edge, even though it is laid out before the breath in the
    // source order.
    let mut dynamic = Dynamic::new("p");
    dynamic.placement = Placement::Above;
    let score = score_with(
        BreathType::CaesuraCurved,
        Placement::Above,
        71,
        Some((
            Annotation::Dynamic(dynamic),
            Some(UserOffset { x: 2.0, y: -1.0 }),
        )),
    );
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let breath = breath_bbox(&page);
    let dynamic = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Dynamic)
        .filter_map(|item| item.bbox(&page))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("dynamic ink");
    assert!(
        dynamic.0 < breath.2 && dynamic.2 > breath.0,
        "the dynamic must overlap the caesura horizontally: dynamic={dynamic:?}, breath={breath:?}"
    );
    near(
        dynamic.3,
        breath.1 - SP / 2,
        "dynamic bottom above the caesura top",
    );
}

#[test]
fn a_reduced_staff_scales_the_caesura_with_the_staff() {
    // `Breath::mag()` is `staff()->staffMag(tick())` (`dom/breath.cpp:81-85`)
    // and `layoutBreath` uses `item->spatium()` and the magnitude-scaled
    // `symHeight`; a 50 % staff halves both the half-height shift and the
    // glyph. Our `scale_staff_range` applies the same magnitude around the
    // staff's top line.
    let mut score = score_with(BreathType::CaesuraCurved, Placement::Above, 71, None);
    score.staves[0].user_mag_percent = 50;
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let top = staff_top(&page);
    let height = fixed_units(491);
    let (_, y0, _, y1) = breath_bbox(&page);
    let scaled = |value: i32| value * 512 / 1024;
    near(
        y0,
        top + scaled(-(height - height / 2)),
        "reduced caesura top",
    );
    near(y1, top + scaled(height / 2), "reduced caesura bottom");
}
