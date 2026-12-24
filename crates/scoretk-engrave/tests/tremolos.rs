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

//! Tremolos (`tremololayout.cpp`, `stemlayout.cpp:399-456`,
//! `beamtremololayout.cpp`). Unless a test says otherwise, the expected
//! values were read from MuseScore 4.7.4 SVG (`signe-arpeges` and a scratch
//! score of flagged, whole and buzz-roll tremolos), in hundredths of a staff
//! space under the top line.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Measure, Note, Part, Score,
    Segment, SegmentItem, SegmentType, Staff, Track, Tremolo, TremoloKind,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

/// 0.06 sp.
const EPS: i32 = SP * 6 / 100;

const C4: (u8, i8) = (60, 14);
const G4: (u8, i8) = (67, 15);
const B4: (u8, i8) = (71, 19);
const C5: (u8, i8) = (72, 14);
const D5: (u8, i8) = (74, 16);
const F5: (u8, i8) = (77, 13);

struct Note1 {
    pitch: (u8, i8),
    duration: DurationType,
    tremolo: Option<(TremoloKind, u8)>,
}

fn chord(pitch: (u8, i8), duration: DurationType, tremolo: Option<(TremoloKind, u8)>) -> Note1 {
    Note1 {
        pitch,
        duration,
        tremolo,
    }
}

/// One measure of one-note chords, a quarter of a whole apart.
fn score(chords: &[Note1]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::new(0, 1), Fraction::new(1, 1));
    for (index, spec) in chords.iter().enumerate() {
        let tick = Fraction::new(index as i64, 4);
        let mut chord = Chord::default();
        if let Some((kind, count)) = spec.tremolo {
            chord.tremolo = Some(Tremolo { kind, count });
            chord.tremolo_two_chord = matches!(kind, TremoloKind::Start | TremoloKind::Stop);
        }
        let note = Note::new(spec.pitch.0, spec.pitch.1);
        chord.notes.push(score.add_note(note));
        let mut rest = ChordRest::chord(Duration::new(spec.duration));
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn page(chords: &[Note1]) -> DisplayList {
    Engraver::from_score(&score(chords))
        .expect("engrave")
        .page(0)
}

fn single(pitch: (u8, i8), duration: DurationType, count: u8) -> DisplayList {
    page(&[chord(pitch, duration, Some((TremoloKind::Single, count)))])
}

fn pair(low: (u8, i8), high: (u8, i8), duration: DurationType, count: u8) -> DisplayList {
    page(&[
        chord(low, duration, Some((TremoloKind::Start, count))),
        chord(high, duration, Some((TremoloKind::Stop, count))),
    ])
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    let mut boxes: Vec<Box4> = page
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect();
    boxes.sort_unstable();
    boxes
}

fn union(boxes: &[Box4]) -> Box4 {
    boxes
        .iter()
        .copied()
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("boxes")
}

/// Centre of the top staff line.
fn top_line(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|b| (b.1 + b.3) / 2)
        .min()
        .expect("staff")
}

fn near(value: i32, expected: i32) {
    assert!((value - expected).abs() <= EPS, "{value} != {expected}");
}

/// `x` hundredths of a staff space.
fn sp(x: i32) -> i32 {
    x * SP / 100
}

/// Top and bottom of the bars, and the stem tip.
fn check(page: &DisplayList, top: i32, bottom: i32, tip: Option<i32>) {
    let line = top_line(page);
    let bars = union(&bounds(page, ItemKind::TremoloSingleChord));
    near(bars.1 - line, sp(top));
    near(bars.3 - line, sp(bottom));
    let stems = bounds(page, ItemKind::Stem);
    match tip {
        None => assert!(stems.is_empty()),
        Some(tip) => {
            let stem = union(&stems);
            let end = if tip < 200 { stem.1 } else { stem.3 };
            near(end - line, sp(tip));
        }
    }
}

/// `createBeamSegments` (`tremololayout.cpp:343-353`): 1 sp at both ends,
/// less when the anchors are close.
fn gap(width: i32) -> i32 {
    let short = sp(60) - (width - sp(200));
    if short > 0 {
        (sp(100) - short / 2).max(sp(40))
    } else {
        sp(100)
    }
}

#[test]
fn bars_cross_an_up_stem_and_lengthen_it() {
    let one = single(G4, DurationType::Quarter, 1);
    check(&one, -25, 75, Some(-50));
    // `tremoloWidth` 1.2 sp (`styledef.cpp:699`).
    let bars = bounds(&one, ItemKind::TremoloSingleChord);
    assert_eq!(bars.len(), 1);
    near(bars[0].2 - bars[0].0, sp(120));
    let three = single(G4, DurationType::Quarter, 3);
    assert_eq!(bounds(&three, ItemKind::TremoloSingleChord).len(), 3);
    check(&three, -75, 185, Some(-100));
}

#[test]
fn bars_cross_a_down_stem() {
    check(&single(D5, DurationType::Quarter, 1), 325, 425, Some(450));
}

#[test]
fn a_flag_keeps_its_room() {
    check(&single(G4, DurationType::Eighth, 1), 100, 200, Some(-74));
    check(&single(C5, DurationType::Eighth, 1), 250, 350, Some(475));
    check(&single(G4, DurationType::Sixteenth, 2), 0, 180, Some(-225));
}

#[test]
fn beams_keep_their_room() {
    // `tremololayout.cpp:160-180`: half a space, then 0.75 sp per beam less
    // the quarter space the stem tip is inside the beam.
    let eighth = || chord(G4, DurationType::Eighth, Some((TremoloKind::Single, 1)));
    let page = page(&[eighth(), eighth()]);
    assert!(bounds(&page, ItemKind::Flag).is_empty());
    let tip = bounds(&page, ItemKind::Stem)[0].1;
    let bars = bounds(&page, ItemKind::TremoloSingleChord);
    assert_eq!(bars.len(), 2);
    near(bars[0].1 - tip, sp(100 - 25));
}

#[test]
fn a_buzz_roll_is_one_glyph() {
    let buzz = |pitch| {
        page(&[chord(
            pitch,
            DurationType::Quarter,
            Some((TremoloKind::Unmeasured, 0)),
        )])
    };
    let up = buzz(G4);
    assert_eq!(bounds(&up, ItemKind::TremoloSingleChord).len(), 1);
    check(&up, -6, 106, Some(-50));
    check(&buzz(C5), 319, 431, Some(475));
}

#[test]
fn a_whole_note_has_the_bars_above_or_below_its_head() {
    check(&single(G4, DurationType::Whole, 1), 100, 200, None);
}

#[test]
fn strokes_join_two_chords_and_stems_reach_them() {
    for duration in [DurationType::Half, DurationType::Quarter] {
        let page = pair(G4, B4, duration, 1);
        assert_eq!(bounds(&page, ItemKind::TremoloTwoChord).len(), 1);
        assert!(bounds(&page, ItemKind::Beam).is_empty());
        assert!(bounds(&page, ItemKind::Flag).is_empty());
        let line = top_line(&page);
        let stems = bounds(&page, ItemKind::Stem);
        near(stems[0].1 - line, sp(-75));
        near(stems[1].1 - line, sp(-100));
        // The anchors are the outer sides of the two stems.
        let stroke = bounds(&page, ItemKind::TremoloTwoChord)[0];
        let gap = gap(stems[1].2 - stems[0].0);
        near(stroke.0 - stems[0].0, gap);
        near(stems[1].2 - stroke.2, gap);
    }
}

#[test]
fn down_stems_and_more_strokes() {
    let page = pair(D5, F5, DurationType::Half, 2);
    let strokes = bounds(&page, ItemKind::TremoloTwoChord);
    assert_eq!(strokes.len(), 2);
    let line = top_line(&page);
    let stems = bounds(&page, ItemKind::Stem);
    near(stems[0].3 - line, sp(425));
    near(stems[1].3 - line, sp(400));
    let three = pair(C4, G4, DurationType::Half, 3);
    assert_eq!(bounds(&three, ItemKind::TremoloTwoChord).len(), 3);
}

#[test]
fn whole_notes_take_strokes_without_stems() {
    let page = pair(G4, B4, DurationType::Whole, 2);
    assert_eq!(bounds(&page, ItemKind::TremoloTwoChord).len(), 2);
    assert!(bounds(&page, ItemKind::Stem).is_empty());
    let heads = bounds(&page, ItemKind::Notehead);
    // MuseScore draws from the right of the first head to the right of the
    // second one, less the gap at both ends.
    let gap = gap(heads[1].2 - heads[0].2);
    for stroke in bounds(&page, ItemKind::TremoloTwoChord) {
        near(stroke.0 - heads[0].2, gap);
        near(heads[1].2 - stroke.2, gap);
    }
}

#[test]
fn a_small_staff_reduces_the_bars() {
    let width = |small: bool| {
        let mut score = score(&[chord(
            G4,
            DurationType::Quarter,
            Some((TremoloKind::Single, 1)),
        )]);
        score.staves[0].small = small;
        let page = Engraver::from_score(&score).expect("engrave").page(0);
        let bar = bounds(&page, ItemKind::TremoloSingleChord)[0];
        bar.2 - bar.0
    };
    near(width(true), width(false) * 7 / 10);
}

#[test]
fn a_score_without_tremolo_has_none() {
    let page = page(&[chord(G4, DurationType::Quarter, None)]);
    assert!(bounds(&page, ItemKind::TremoloSingleChord).is_empty());
    assert!(bounds(&page, ItemKind::TremoloTwoChord).is_empty());
    let stem = bounds(&page, ItemKind::Stem)[0];
    near(stem.1 - top_line(&page), sp(-50));
}
