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
// this program. If not, see https://www.gnu.org/licenses/gpl-3.0.html.

//! `SlurTieLayout::avoidCollisions` (`slurtielayout.cpp:933-1125`): the
//! curve is unchanged when nothing collides, lifts over an obstacle in the
//! middle, raises the left endpoint when the obstacle is on the left, and
//! behaves symmetrically below the notes.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Placement, Score, Segment, SegmentItem, SegmentType, Slur, Spanner, SpannerAnchor,
    SpannerNotation, SpannerType, Staff, StemDirection, TimeSig, Track,
};
use scoretk_engrave::display::{CurvePath, Geometry};
use scoretk_engrave::{Engraver, ItemKind};

/// One quarter note of the staff: `(pitch, tpc, stem)`.
#[derive(Clone, Copy)]
struct NoteSpec(u8, i8, StemDirection);

const A4: (u8, i8) = (69, 17);
const A5: (u8, i8) = (81, 17);
const A3: (u8, i8) = (57, 17);

fn spec((pitch, tpc): (u8, i8), stem: StemDirection) -> NoteSpec {
    NoteSpec(pitch, tpc, stem)
}

/// A one-measure staff of quarter chords, with a slur from the first to the
/// last chord on the requested side.
fn slur_path(notes: &[NoteSpec], up: bool) -> CurvePath {
    let mut score = Score::new();
    let part = score.add_part(Part::new("S", "S"));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::new(staff, 0);
    let mut segment = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(segment);
    let mut segment = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(segment);
    for (index, note) in notes.iter().enumerate() {
        let id = score.add_note(Note::new(note.0, note.1));
        let mut chord = Chord::default();
        chord.engraving.stem = note.2;
        chord.notes.push(id);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        let tick = Fraction::new(index as i64, 4);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    let last = notes.len() - 1;
    let mut spanner = Spanner::new(
        SpannerType::Slur,
        SpannerAnchor::new(Fraction::ZERO, track),
        SpannerAnchor::new(Fraction::new(last as i64, 4), track),
    );
    spanner.notation = Some(SpannerNotation::Slur(Slur {
        placement: Some(if up {
            Placement::Above
        } else {
            Placement::Below
        }),
        visible: true,
    }));
    score.add_spanner(spanner);
    let list = Engraver::from_score(&score).expect("engrave").page(0);
    list.items
        .iter()
        .find_map(|item| {
            if item.kind != ItemKind::Slur {
                return None;
            }
            match item.geometry {
                Geometry::Curve(path) => Some(path),
                _ => None,
            }
        })
        .expect("slur outline")
}

/// Depth of the curve below/above its endpoint chord, in fixed units.
fn depth(path: CurvePath) -> i32 {
    let controls = (path.c1.1 + path.c2.1) / 2;
    let ends = (path.start.1 + path.end.1) / 2;
    controls - ends
}

#[test]
fn a_slur_without_an_obstacle_is_unchanged_to_the_byte() {
    // No intermediate note: `place_curve` keeps the default shape, so the
    // outline is byte-for-byte the one `computeBezier` produced before the
    // collision pass existed (`docs/agents/engraving.md` § 92).
    let path = slur_path(
        &[spec(A4, StemDirection::Down), spec(A4, StemDirection::Down)],
        true,
    );
    // The header spacing moved the whole outline right by 103 units and the
    // first staff of a page without a frame (`staffUpperBorder`) moved it
    // down by 5685 units; the shape is the same.
    assert_eq!(
        format!("{path:?}"),
        "CurvePath { start: (22776, 17584), end: (26360, 17584), \
         c1: (23672, 16474), c2: (25464, 16474), back1: (23672, 16780), \
         back2: (25464, 16780), stroke: 51 }"
    );
}

#[test]
fn a_middle_obstacle_lifts_the_curve() {
    let plain = slur_path(
        &[
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
        ],
        true,
    );
    let blocked = slur_path(
        &[
            spec(A4, StemDirection::Down),
            spec(A5, StemDirection::Down),
            spec(A4, StemDirection::Down),
        ],
        true,
    );
    assert!(
        depth(blocked) < depth(plain),
        "the high middle chord deepens the upward slur: {} vs {}",
        depth(blocked),
        depth(plain)
    );
}

#[test]
fn a_left_obstacle_raises_the_left_endpoint() {
    let plain = slur_path(
        &[
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
        ],
        true,
    );
    let blocked = slur_path(
        &[
            spec(A4, StemDirection::Down),
            spec(A5, StemDirection::Down),
            spec(A4, StemDirection::Down),
            spec(A4, StemDirection::Down),
        ],
        true,
    );
    assert!(
        blocked.start.1 < plain.start.1,
        "the left endpoint rises: {} vs {}",
        blocked.start.1,
        plain.start.1
    );
}

#[test]
fn a_downward_slur_clears_its_obstacle_symmetrically() {
    let plain = slur_path(
        &[
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
        ],
        false,
    );
    let blocked = slur_path(
        &[
            spec(A4, StemDirection::Up),
            spec(A3, StemDirection::Up),
            spec(A4, StemDirection::Up),
        ],
        false,
    );
    assert!(
        depth(blocked) > depth(plain),
        "the low middle chord deepens the downward slur: {} vs {}",
        depth(blocked),
        depth(plain)
    );
    let left_plain = slur_path(
        &[
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
        ],
        false,
    );
    let left_blocked = slur_path(
        &[
            spec(A4, StemDirection::Up),
            spec(A3, StemDirection::Up),
            spec(A4, StemDirection::Up),
            spec(A4, StemDirection::Up),
        ],
        false,
    );
    assert!(
        left_blocked.start.1 > left_plain.start.1,
        "the left endpoint drops: {} vs {}",
        left_blocked.start.1,
        left_plain.start.1
    );
}
