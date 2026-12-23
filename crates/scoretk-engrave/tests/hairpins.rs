// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! Hairpins: one test per rule. Expected values come from the 4.7.4 sources
//! (`styledef.cpp`, `tlayout.cpp`, `autoplace.cpp`, `hairpin.cpp`) or from
//! its SVG export of `hairpin_simple.mscx`, as each test says.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Hairpin, HairpinType, Key, KeySig, Measure, Note, Part, Placement, Score, Segment, SegmentItem,
    SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const SP: i32 = 1024;
/// `hairpinLineWidth` 0.12 sp.
const WIDTH: i32 = SP * 12 / 100;
/// Half of `hairpinHeight` 1.15 sp.
const HALF: i32 = SP * 115 / 200;

/// One stroke: centre line from `(x1, y1)` to `(x2, y2)`, y from the top line
/// of the first staff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stroke {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
}

/// `measures` 4/4 measures of four quarters of MIDI pitch `pitch`.
fn score(measures: i64, pitch: u8) -> Score {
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
            let note = score.add_note(Note::new(
                pitch,
                match pitch {
                    57 => 17,
                    60 => 14,
                    _ => 15,
                },
            ));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(
                SegmentType::ChordRest,
                Fraction::new(index * 4 + beat, 4),
                1,
            );
            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }
    score
}

/// Adds a hairpin from quarter `from` to quarter `to`.
fn hairpin(score: &mut Score, kind: HairpinType, from: i64, to: i64) -> &mut Spanner {
    let track = Track::from_raw(0);
    let mut spanner = Spanner::new(
        SpannerType::Hairpin(kind),
        SpannerAnchor::new(Fraction::new(from, 4), track),
        SpannerAnchor::new(Fraction::new(to, 4), track),
    );
    spanner.hairpin = Some(Hairpin::new());
    let id = score.add_spanner(spanner);
    score.spanner_mut(id)
}

fn engrave(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .expect("staff lines")
}

fn strokes(list: &DisplayList) -> Vec<Stroke> {
    let top = staff_top(list);
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Hairpin)
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } => Some(Stroke {
                x1,
                y1: y1 + width / 2 - top,
                x2,
                y2: y2 + width / 2 - top,
            }),
            _ => None,
        })
        .collect()
}

/// Left edges of the noteheads, in order.
fn heads(list: &DisplayList) -> Vec<i32> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .map(|b| b.0)
        .collect()
}

fn near(a: i32, b: i32) {
    assert!((a - b).abs() <= 2, "{a} != {b}");
}

/// `styledef.cpp:281-288`: 1.75 sp under the bottom line.
const BELOW: i32 = 4 * SP + SP * 175 / 100;

#[test]
fn a_crescendo_opens_from_its_first_note_to_one_space_before_its_last() {
    let mut score = score(2, 67);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let page = engrave(&score);
    let lines = strokes(&page);
    assert_eq!(lines.len(), 2, "{lines:?}");
    let heads = heads(&page);
    for line in &lines {
        // `Hairpin::linePos`: the start segment, and one spatium before the
        // end segment.
        near(line.x1, heads[0]);
        near(line.x2, heads[3] - SP);
        near(line.y1, BELOW);
    }
    // Opening 1.15 sp (`styledef.cpp`, and 95.08/82.68 in the 4.7.4 SVG).
    near(lines[1].y2 - lines[0].y2, 2 * HALF);
    let width = page.items.iter().find_map(|item| match item.geometry {
        Geometry::Beam { width, .. } if item.kind == ItemKind::Hairpin => Some(width),
        _ => None,
    });
    assert_eq!(width, Some(WIDTH));
}

#[test]
fn a_diminuendo_closes_on_its_end() {
    let mut score = score(2, 67);
    hairpin(&mut score, HairpinType::Diminuendo, 0, 3);
    let lines = strokes(&engrave(&score));
    near(lines[1].y1 - lines[0].y1, 2 * HALF);
    assert_eq!(lines[0].y2, lines[1].y2);
}

#[test]
fn a_hairpin_ending_on_a_barline_stops_one_space_before_it() {
    let mut score = score(2, 67);
    hairpin(&mut score, HairpinType::Crescendo, 0, 4);
    let page = engrave(&score);
    let bar = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.0)
        .min()
        .expect("barline");
    // `Hairpin::linePos(Grip::END)` takes the `EndBarLine` segment.
    near(strokes(&page)[0].x2, bar - SP);
}

#[test]
fn a_vocal_staff_takes_its_hairpin_above() {
    let mut score = score(1, 67);
    score.parts[0].instrument.id = "voice.soprano".into();
    score.engraving.style.dynamics_above_vocal_staves = true;
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let lines = strokes(&engrave(&score));
    // `hairpinPosAbove` -1.75 sp (`styledef.cpp:758` selects the side). The
    // up stems stay below that line's box.
    assert!(lines[0].y1 <= -SP * 175 / 100 + 2, "{lines:?}");
}

#[test]
fn an_explicit_placement_above_is_kept() {
    let mut score = score(1, 60);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3)
        .hairpin
        .as_mut()
        .unwrap()
        .placement = Placement::Above;
    near(strokes(&engrave(&score))[0].y1, -SP * 175 / 100);
}

#[test]
fn a_low_note_pushes_the_hairpin_down() {
    let mut score = score(1, 57);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let page = engrave(&score);
    let top = staff_top(&page);
    let lowest = page
        .items
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Notehead | ItemKind::Stem))
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.3 - top)
        .max()
        .unwrap();
    // `autoplaceSpannerSegment`: the box top is `hairpinMinDistance` (0.7 sp)
    // under the skyline.
    let box_top = strokes(&page)[0].y1 - HALF - WIDTH / 2;
    assert!(box_top + HALF + WIDTH / 2 > BELOW);
    assert!(
        (box_top - lowest - SP * 7 / 10).abs() <= WIDTH,
        "{box_top} {lowest}"
    );
}

#[test]
fn a_small_staff_scales_the_hairpin() {
    let mut score = score(1, 67);
    score.staves[0].small = true;
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let page = engrave(&score);
    let lines = strokes(&page);
    // `smallStaffMag` 0.7 (`styledef.cpp`): every vertical length follows the
    // staff's spatium (`Staff::staffMag`).
    near(lines[0].y1, BELOW * 716 / 1024);
    near(lines[1].y2 - lines[0].y2, 2 * HALF * 716 / 1024);
}

#[test]
fn an_invisible_hairpin_is_not_drawn() {
    let plain = score(1, 67);
    let mut hidden = plain.clone();
    hairpin(&mut hidden, HairpinType::Crescendo, 0, 3).visible = false;
    assert_eq!(engrave(&hidden).items, engrave(&plain).items);
}

#[test]
fn a_score_without_hairpin_has_no_hairpin_item() {
    let page = engrave(&score(2, 67));
    assert!(strokes(&page).is_empty());
}

/// Adds a dynamic on quarter `quarter` (below the staff).
fn dynamic(score: &mut Score, quarter: i64) {
    let measure = &mut score.measures[(quarter / 4) as usize];
    let segment = measure
        .segments
        .iter_mut()
        .find(|s| s.kind == SegmentType::ChordRest && s.tick == Fraction::new(quarter, 4))
        .expect("segment");
    segment.add_annotation(Track::from_raw(0), Annotation::Dynamic(Dynamic::new("mf")));
}

/// Horizontal extent of the only dynamic.
fn dynamic_edges(list: &DisplayList) -> (i32, i32) {
    let b = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Dynamic)
        .and_then(|item| item.bbox(list))
        .expect("dynamic");
    (b.0, b.2)
}

/// `manageHairpinSnapping` (`tlayout.cpp`): the start moves half a spatium
/// (`styledef.cpp:754`) right of the dynamic, the end stays.
#[test]
fn a_dynamic_at_the_start_pushes_the_start() {
    let mut score = score(2, 67);
    dynamic(&mut score, 0);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let page = engrave(&score);
    let line = strokes(&page)[0];
    near(line.x1, dynamic_edges(&page).1 + SP / 2);
    near(line.x2, heads(&page)[3] - SP);
}

/// Same function: the end stops half a spatium before the dynamic, as in the
/// 4.7.4 SVG of `hairpin_simple` (end 1.21 sp before the note under `f`).
#[test]
fn a_dynamic_at_the_end_pulls_the_end() {
    let mut score = score(2, 67);
    dynamic(&mut score, 3);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3);
    let page = engrave(&score);
    near(strokes(&page)[0].x2, dynamic_edges(&page).0 - SP / 2);
}

/// Same function: a gap of more than 3 sp is filled up to the dynamic. A new
/// key of five sharps after the bar line opens that gap.
#[test]
fn a_far_dynamic_extends_the_end() {
    let mut score = score(2, 67);
    let start = Fraction::new(1, 1);
    let mut key = Segment::new(SegmentType::KeySig, start, 1);
    key.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(Key::B)));
    score.measures[1].segments.insert(0, key);
    dynamic(&mut score, 4);
    hairpin(&mut score, HairpinType::Crescendo, 0, 4);
    let page = engrave(&score);
    near(strokes(&page)[0].x2, dynamic_edges(&page).0 - SP / 2);
}

/// Two measures on two systems, with a hairpin from the second quarter of the
/// first to the third quarter of the second.
fn broken(kind: HairpinType, niente: bool) -> DisplayList {
    let mut score = score(2, 67);
    score.measures[0].line_break = true;
    hairpin(&mut score, kind, 1, 6)
        .hairpin
        .as_mut()
        .unwrap()
        .niente = niente;
    engrave(&score)
}

/// Half of `hairpinContHeight` 0.5 sp (`styledef.cpp:281-288`).
const CONT: i32 = SP / 4;

/// `layoutSystemSLine` and `layoutHairpinSegment`: a crescendo stops
/// `lineEndToBarlineDistance` (0.25 sp) before the bar line and resumes after
/// the header of the next system, 0.5 sp open.
#[test]
fn a_crescendo_broken_between_two_systems_keeps_its_opening() {
    let page = broken(HairpinType::Crescendo, false);
    let top = strokes(&page);
    assert_eq!(top.len(), 4, "{top:?}");
    let (first, second) = (&top[..2], &top[2..]);
    near(first[0].y1, first[1].y1);
    near(first[1].y2 - first[0].y2, 2 * HALF);
    near(second[1].y1 - second[0].y1, 2 * CONT);
    near(second[1].y2 - second[0].y2, 2 * HALF);
    let bar = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(&page))
        .map(|b| b.0)
        .filter(|&x| x > heads(&page)[3])
        .min()
        .expect("barline");
    near(first[0].x2, bar - SP / 4);
    // The first note of the second system is the fifth one.
    assert!(second[0].x1 <= heads(&page)[4], "{second:?}");
    near(second[0].x2, heads(&page)[6] - SP);
}

/// Same functions: a diminuendo keeps 0.5 sp open at the break.
#[test]
fn a_diminuendo_broken_between_two_systems_closes_on_the_second() {
    let lines = strokes(&broken(HairpinType::Diminuendo, false));
    near(lines[1].y1 - lines[0].y1, 2 * HALF);
    near(lines[1].y2 - lines[0].y2, 2 * CONT);
    near(lines[3].y1 - lines[2].y1, 2 * HALF);
    assert_eq!(lines[2].y2, lines[3].y2);
}

/// Extent of the ink of the hairpin curves (the `niente` circle), sampled:
/// an item's bbox also holds the control points.
fn circle(list: &DisplayList) -> Option<(i32, i32, i32, i32)> {
    let cubic = |p: [(i32, i32); 4], t: f64| {
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let at = |f: fn((i32, i32)) -> i32| {
            p.iter()
                .zip(w)
                .map(|(&p, w)| f64::from(f(p)) * w)
                .sum::<f64>()
                .round() as i32
        };
        (at(|p| p.0), at(|p| p.1))
    };
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Hairpin)
        .filter_map(|item| match item.geometry {
            Geometry::Curve(c) => Some(c),
            _ => None,
        })
        .flat_map(|c| {
            (0..=32).flat_map(move |i| {
                let t = f64::from(i) / 32.0;
                [
                    cubic([c.start, c.c1, c.c2, c.end], t),
                    cubic([c.start, c.back1, c.back2, c.end], t),
                ]
            })
        })
        .fold(None, |b, (x, y)| {
            let b = b.unwrap_or((x, y, x, y));
            Some((b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))
        })
}

/// `layoutHairpinSegment` (`tlayout.cpp`): a circle of radius 0.3 sp on the
/// pointed end, the strokes starting at its far side.
#[test]
fn a_niente_crescendo_starts_with_a_circle() {
    let mut score = score(2, 67);
    hairpin(&mut score, HairpinType::Crescendo, 0, 3)
        .hairpin
        .as_mut()
        .unwrap()
        .niente = true;
    let page = engrave(&score);
    let (x0, y0, x1, y1) = circle(&page).expect("circle");
    let radius = SP * 3 / 10;
    near(x0, heads(&page)[0] - WIDTH / 2);
    assert!((x1 - x0 - 2 * radius - WIDTH).abs() <= 8, "{x0} {x1}");
    assert!((y1 - y0 - 2 * radius - WIDTH).abs() <= 8, "{y0} {y1}");
    near(strokes(&page)[0].x1, heads(&page)[0] + 2 * radius);
}

/// Same function: only the system holding the pointed end draws the circle.
#[test]
fn a_broken_niente_diminuendo_has_one_circle_at_its_end() {
    let page = broken(HairpinType::Diminuendo, true);
    let (x0, ..) = circle(&page).expect("circle");
    assert!(x0 > heads(&page)[4]);
    assert_eq!(
        page.items
            .iter()
            .filter(|item| matches!(item.geometry, Geometry::Curve(_)))
            .filter(|item| item.kind == ItemKind::Hairpin)
            .count(),
        4
    );
}
