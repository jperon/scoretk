// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `Breath::BREATH_LIST` (`src/engraving/dom/breath.cpp:39-50`) and
// `TLayout::layoutBreath` (`src/engraving/rendering/score/tlayout.cpp:1475-
// 1503`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore
// Limited and others, modified (rewritten in Rust) in 2026.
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

//! The breath and caesura signs that Leland lacks fall back to Bravura:
//! `breathMarkTick`, `breathMarkSalzedo`, `breathMarkUpbow` and
//! `caesuraThick` (`dom/breath.cpp:39-50`, `BRAVURA_GLYPHS`). Above a breath
//! sits at -0.5 sp, below at +0.5 sp plus the glyph height; a caesura is
//! centred on half its glyph height (`tlayout.cpp:1484-1502`).

use scoretk_core::model::{
    Breath, BreathType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction,
    Measure, Note, Part, Placement, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

type BBox = (i32, i32, i32, i32);

fn score_with_breath(kind: BreathType, placement: Placement) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(2, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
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

struct Placed {
    page: scoretk_engrave::DisplayList,
    bbox: BBox,
    staff_top: i32,
    staff_bottom: i32,
}

fn place(kind: BreathType, placement: Placement) -> Placed {
    let score = score_with_breath(kind, placement);
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let items: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Breath)
        .collect();
    assert_eq!(items.len(), 1, "one breath must be drawn: {items:?}");
    let item = items[0];
    let bbox = item.bbox(&page).expect("breath box");
    let lines: Vec<BBox> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => (0, y + h / 2, 0, y + h / 2),
            _ => panic!("staff line is a rectangle"),
        })
        .collect();
    let staff_top = lines.iter().map(|line| line.1).min().expect("staff top");
    let staff_bottom = lines.iter().map(|line| line.3).max().expect("staff bottom");
    Placed {
        page,
        bbox,
        staff_top,
        staff_bottom,
    }
}

fn assert_glyph(placed: &Placed, expected: &str) {
    let names: Vec<_> = placed
        .page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Breath)
        .map(|item| placed.page.glyph_name(item))
        .collect();
    assert_eq!(names, [Some(expected)]);
}

/// Above a breath the origin is -0.5 sp; below it is +0.5 sp plus the glyph
/// height (`tlayout.cpp:1495-1498`). A caesura is centred on half its height
/// (`:1485-1491`) and is never autoplaced (`:1475-1503`,
/// `measurelayout.cpp:1085-1092`), so it straddles the reference line.
fn assert_side(placed: &Placed, above: bool, caesura: bool) {
    let (_, top, _, bottom) = placed.bbox;
    assert!(bottom > top, "glyph must have ink: {:?}", placed.bbox);
    if caesura {
        // `tlayout.cpp:1485-1491`: `posY = symHeight() / 2` from the voice
        // offset, so the box is centred on the staff edge (no autoplace).
        if above {
            assert!(
                top < placed.staff_top && bottom > placed.staff_top,
                "above caesura centred on staff top: {:?}, top={}",
                placed.bbox,
                placed.staff_top
            );
        } else {
            assert!(
                top < placed.staff_bottom && bottom > placed.staff_bottom,
                "below caesura centred on staff bottom: {:?}, bottom={}",
                placed.bbox,
                placed.staff_bottom
            );
        }
    } else if above {
        assert!(
            bottom < placed.staff_top,
            "an above breath clears the staff: {:?}, top={}",
            placed.bbox,
            placed.staff_top
        );
    } else {
        assert!(
            top > placed.staff_bottom,
            "a below breath clears the staff: {:?}, bottom={}",
            placed.bbox,
            placed.staff_bottom
        );
    }
}

#[test]
fn tick_breath_uses_bravura_above_and_below() {
    for (placement, above) in [(Placement::Above, true), (Placement::Below, false)] {
        let placed = place(BreathType::Tick, placement);
        assert_glyph(&placed, "breathMarkTick");
        assert_side(&placed, above, false);
    }
}

#[test]
fn salzedo_breath_uses_bravura_above_and_below() {
    for (placement, above) in [(Placement::Above, true), (Placement::Below, false)] {
        let placed = place(BreathType::Salzedo, placement);
        assert_glyph(&placed, "breathMarkSalzedo");
        assert_side(&placed, above, false);
    }
}

#[test]
fn upbow_breath_uses_bravura_above_and_below() {
    for (placement, above) in [(Placement::Above, true), (Placement::Below, false)] {
        let placed = place(BreathType::Upbow, placement);
        assert_glyph(&placed, "breathMarkUpbow");
        assert_side(&placed, above, false);
    }
}

#[test]
fn thick_caesura_uses_bravura_above_and_below() {
    for (placement, above) in [(Placement::Above, true), (Placement::Below, false)] {
        let placed = place(BreathType::CaesuraThick, placement);
        assert_glyph(&placed, "caesuraThick");
        assert_side(&placed, above, true);
    }
}
