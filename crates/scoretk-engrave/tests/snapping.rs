// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/alignmentlayout.cpp` and `tlayout.cpp`
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Snapping chains: dynamics, expressions and hairpins linked to each other
//! take the height of the one furthest from the staff
//! (`alignItemsWithTheirSnappingChain`, `alignmentlayout.cpp`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Hairpin, HairpinType, Measure, Note, Part, Placement, Score, Segment, SegmentItem, SegmentType,
    Spanner, SpannerAnchor, SpannerType, Staff, StaffText, Tempo, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const SP: i32 = 1024;
const LOW: (u8, i8) = (53, 13);
const HIGH: (u8, i8) = (86, 16);

/// 4/4 measures of G4 quarters, except the quarters listed in `other`.
fn score(measures: i64, other: &[(i64, (u8, i8))]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    for index in 0..measures {
        let start = Fraction::new(index * 4, 4);
        let mut measure = Measure::new(index as usize, start, Fraction::new(4, 4));
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        for beat in 0..4 {
            let quarter = index * 4 + beat;
            let (pitch, tpc) = other
                .iter()
                .find(|o| o.0 == quarter)
                .map_or((67, 15), |o| o.1);
            let note = score.add_note(Note::new(pitch, tpc));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(quarter, 4), 1);
            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }
    score
}

fn hairpin(score: &mut Score, kind: HairpinType, from: i64, to: i64, placement: Placement) {
    let track = Track::from_raw(0);
    let mut spanner = Spanner::new(
        SpannerType::Hairpin(kind),
        SpannerAnchor::new(Fraction::new(from, 4), track),
        SpannerAnchor::new(Fraction::new(to, 4), track),
    );
    let mut detail = Hairpin::new();
    detail.placement = placement;
    spanner.hairpin = Some(detail);
    let _: &mut Spanner = {
        let id = score.add_spanner(spanner);
        score.spanner_mut(id)
    };
}

fn annotate(score: &mut Score, quarter: i64, annotation: Annotation) {
    score.measures[(quarter / 4) as usize]
        .segments
        .iter_mut()
        .find(|s| s.kind == SegmentType::ChordRest && s.tick == Fraction::new(quarter, 4))
        .expect("segment")
        .add_annotation(Track::from_raw(0), annotation);
}

fn dynamic(score: &mut Score, quarter: i64, text: &str) {
    annotate(score, quarter, Annotation::Dynamic(Dynamic::new(text)));
}

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

/// Axis of each hairpin segment: the middle of its two strokes' starts.
fn axes(list: &DisplayList) -> Vec<i32> {
    let starts: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Hairpin)
        .filter_map(|item| match item.geometry {
            Geometry::Beam { y1, width, .. } => Some(y1 + width / 2),
            _ => None,
        })
        .collect();
    starts.chunks(2).map(|c| (c[0] + c[1]) / 2).collect()
}

/// Optical centres of the dynamics: 0.46 sp above the baseline.
fn dynamics(list: &DisplayList) -> Vec<i32> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Dynamic)
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { y, .. } => Some(y - (0.46 * f64::from(SP)) as i32),
            _ => None,
        })
        .collect()
}

fn near(a: i32, b: i32) {
    assert!((a - b).abs() <= 2, "{a} != {b}");
}

#[test]
fn a_diminuendo_follows_the_crescendo_pushed_by_a_low_note() {
    let mut score = score(2, &[(1, LOW)]);
    hairpin(&mut score, HairpinType::Crescendo, 0, 4, Placement::Below);
    hairpin(&mut score, HairpinType::Diminuendo, 4, 7, Placement::Below);
    let axes = axes(&engrave(&score));
    assert_eq!(axes.len(), 2, "{axes:?}");
    near(axes[0], axes[1]);
}

#[test]
fn hairpins_of_opposite_sides_keep_their_own_height() {
    let mut score = score(2, &[(1, LOW)]);
    hairpin(&mut score, HairpinType::Crescendo, 0, 4, Placement::Below);
    hairpin(&mut score, HairpinType::Diminuendo, 4, 7, Placement::Above);
    let axes = axes(&engrave(&score));
    assert!(axes[0] - axes[1] > 4 * SP, "{axes:?}");
}

#[test]
fn both_dynamics_of_a_hairpin_take_its_height() {
    let mut score = score(2, &[(1, LOW)]);
    dynamic(&mut score, 0, "p");
    dynamic(&mut score, 3, "f");
    hairpin(&mut score, HairpinType::Crescendo, 0, 3, Placement::Below);
    let page = engrave(&score);
    let (axes, dynamics) = (axes(&page), dynamics(&page));
    assert_eq!(dynamics.len(), 2);
    near(dynamics[0], axes[0]);
    near(dynamics[1], axes[0]);
}

#[test]
fn an_expression_sits_beside_its_dynamic_at_its_height() {
    let mut score = score(1, &[]);
    dynamic(&mut score, 0, "f");
    let mut dolce = StaffText::new("dolce");
    dolce.placement = Placement::Below;
    annotate(&mut score, 0, Annotation::Expression(dolce));
    let page = engrave(&score);
    let glyph = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Dynamic)
        .and_then(|item| item.bbox(&page))
        .expect("dynamic");
    let letters: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffText)
        .collect();
    let left = letters
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.0)
        .min()
        .expect("expression");
    // 0.2 sp after a forte, times half of (1 + 11 / 10).
    near(left, glyph.2 + (0.2 * 1.05 * f64::from(SP)) as i32);
    let Geometry::Text { y, size, .. } = letters[0].geometry else {
        panic!("text");
    };
    let x_height = scoretk_smufl::text_glyph(u16::from(b'x'), false, true)
        .unwrap()
        .bbox[3];
    near(y - i32::from(x_height) * size / 2000, dynamics(&page)[0]);
}

#[test]
fn a_chain_stops_at_the_system_break() {
    let plain = |low: &[(i64, (u8, i8))], f: bool| {
        let mut score = score(2, low);
        score.measures[0].line_break = true;
        hairpin(&mut score, HairpinType::Crescendo, 1, 6, Placement::Below);
        if f {
            dynamic(&mut score, 6, "f");
        }
        engrave(&score)
    };
    let page = plain(&[(5, LOW)], true);
    let (axes, dynamics) = (axes(&page), dynamics(&page));
    near(dynamics[0], axes[1]);
    // The first system's segment stays where it is without the low note.
    near(axes[0], self::axes(&plain(&[], true))[0]);
}

#[test]
fn a_lone_dynamic_does_not_move() {
    let mut alone = score(2, &[]);
    dynamic(&mut alone, 0, "p");
    let mut with_hairpin = score(2, &[(5, LOW)]);
    dynamic(&mut with_hairpin, 0, "p");
    hairpin(
        &mut with_hairpin,
        HairpinType::Crescendo,
        4,
        7,
        Placement::Below,
    );
    near(
        dynamics(&engrave(&alone))[0],
        dynamics(&engrave(&with_hairpin))[0],
    );
}

#[test]
fn a_tempo_clears_the_hairpin_at_its_aligned_height() {
    let mut score = score(2, &[(1, HIGH)]);
    hairpin(&mut score, HairpinType::Crescendo, 0, 4, Placement::Above);
    hairpin(&mut score, HairpinType::Diminuendo, 4, 7, Placement::Above);
    annotate(&mut score, 4, Annotation::Tempo(Tempo::new("Andante")));
    let page = engrave(&score);
    let tempo_bottom = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Tempo)
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.3)
        .max()
        .expect("tempo");
    assert!(
        tempo_bottom < axes(&page)[1],
        "{tempo_bottom} {:?}",
        axes(&page)
    );
}
