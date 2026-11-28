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

//! The secondary beam of a sixteenth must lie *inside* the primary beam,
//! between it and the noteheads: `BeamLayout::createBeamSegment` offsets level
//! 0 by zero and level > 0 by `beamDist * level` toward the noteheads
//! (`beamlayout.cpp:1218-1248`, `upValue = up ? -1 : 1` followed by
//! `startY -= verticalOffset * grow`). With up stems the secondary level is
//! therefore lower on the page; with down stems it is higher. Stems end at
//! the primary beam (`:1262-1307`), not at the secondary one.

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, Clef, ClefType, Duration, DurationType, Fraction, Measure, Note,
    Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

/// One staff, one 4/4 measure holding one explicit beam group. Every note sits
/// on the middle line so both beam levels are horizontal and can be compared
/// by their y alone.
fn group(durations: &[(DurationType, u8)], up: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut len = Fraction::ZERO;
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    for (index, &(kind, dots)) in durations.iter().enumerate() {
        let duration = Duration::with_dots(kind, dots);
        let note = score.add_note(Note::new(67, 4));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(duration);
        chord_rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        chord_rest.engraving.beam_mode = if index == 0 {
            BeamMode::Begin
        } else {
            BeamMode::Mid
        };
        chord_rest.engraving.beam_start = index == 0;
        chord_rest.engraving.beam_direction = Some(if up {
            StemDirection::Up
        } else {
            StemDirection::Down
        });
        let tick = len;
        len += duration.ticks();
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn render(durations: &[(DurationType, u8)], up: bool) -> DisplayList {
    Engraver::new(&group(durations, up), PageSpec::default())
        .expect("engraving")
        .page(0)
}

fn beam_centres(list: &DisplayList) -> Vec<i32> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Beam)
        .map(|item| match item.geometry {
            Geometry::Beam { y1, width, .. } => y1 + width / 2,
            _ => panic!("a beam must be a slanted rectangle"),
        })
        .collect()
}

fn notehead_y(list: &DisplayList) -> i32 {
    let mut heads = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .map(|(_, top, _, bottom)| (top + bottom) / 2);
    let first = heads.next().expect("at least one notehead");
    assert!(heads.all(|y| y == first), "all notes sit on one line");
    first
}

/// Far end of every stem must stop on the primary beam, not continue past it
/// to the secondary one (`beamlayout.cpp:1278-1307`).
fn stems_stop_at_primary(list: &DisplayList, primary: i32, up: bool) {
    let mut count = 0;
    for item in &list.items {
        let Geometry::Rect { y, h, .. } = item.geometry else {
            continue;
        };
        if item.kind != ItemKind::Stem || h <= 0 {
            continue;
        }
        let far_end = if up { y } else { y + h };
        assert!(
            (far_end - primary).abs() <= 64,
            "stem far end {far_end} is not on the primary beam {primary}"
        );
        count += 1;
    }
    assert!(count > 0, "the group has stems");
}

fn check(durations: &[(DurationType, u8)], up: bool) {
    let list = render(durations, up);
    let centres = beam_centres(&list);
    let heads = notehead_y(&list);
    // The level-0 slab is emitted first; each run of sixteenths then emits
    // one level-1 slab (`beamlayout.cpp:1215-1256`).
    assert!(centres.len() >= 2, "one primary and at least one 16th beam");
    let primary = centres[0];
    for &secondary in &centres[1..] {
        if up {
            assert!(
                primary < secondary && secondary < heads,
                "up beam: primary {primary} < 16th {secondary} < noteheads {heads}"
            );
        } else {
            assert!(
                primary > secondary && secondary > heads,
                "down beam: primary {primary} > 16th {secondary} > noteheads {heads}"
            );
        }
    }
    stems_stop_at_primary(&list, primary, up);
}

const MIXED: &[(DurationType, u8)] = &[
    (DurationType::Eighth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Eighth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
];

const SIXTEENTHS: &[(DurationType, u8)] = &[
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
];

const DOTTED: &[(DurationType, u8)] = &[
    (DurationType::Eighth, 1),
    (DurationType::Sixteenth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Eighth, 0),
];

#[test]
fn a_16th_beam_with_up_stems_sits_between_primary_beam_and_heads() {
    check(MIXED, true);
}

#[test]
fn a_16th_beam_with_down_stems_sits_between_primary_beam_and_heads() {
    check(MIXED, false);
}

#[test]
fn two_full_beams_of_16ths_are_both_inside_with_up_stems() {
    check(SIXTEENTHS, true);
}

#[test]
fn two_full_beams_of_16ths_are_both_inside_with_down_stems() {
    check(SIXTEENTHS, false);
}

#[test]
fn a_dotted_eighth_group_keeps_the_16th_beam_inside() {
    check(DOTTED, true);
    check(DOTTED, false);
}
