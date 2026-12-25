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

//! Hand-calculated checks of `BeamTremoloLayout::calculateAnchors`
//! (`beamtremololayout.cpp:591-782`). Expected values are in quarter spaces
//! (one quarter space = 256 fixed units = 0.25 sp), read from the C++ rules:
//! the anchor sits at the middle of the beam (`chordBeamAnchorY`, `:1344-1366`),
//! the default stem length follows `StemLayout::calcDefaultStemLength`
//! (`stemlayout.cpp:42-160`), and the shortening, collision, valid-position
//! and final-slant passes are applied in the order of `calculateAnchors`.

use scoretk_core::model::{
    tpc, BeamMode, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType,
    Fraction, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection,
    TimeSig, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const QS: i32 = SP / 4;

struct Spec {
    pitch: u8,
    tpc_value: i8,
    duration: DurationType,
}

fn eighth(pitch: u8, tpc_value: i8) -> Spec {
    Spec {
        pitch,
        tpc_value,
        duration: DurationType::Eighth,
    }
}

fn beam_score(specs: &[Spec], up: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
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
    let mut tick = Fraction::ZERO;
    for (index, spec) in specs.iter().enumerate() {
        let duration = Duration::new(spec.duration);
        let note = score.add_note(Note::new(spec.pitch, spec.tpc_value));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(duration);
        cr.kind = ChordRestKind::Chord(chord);
        cr.engraving.beam_mode = if index == 0 {
            BeamMode::Begin
        } else if index + 1 == specs.len() {
            BeamMode::End
        } else {
            BeamMode::Mid
        };
        cr.engraving.beam_start = index == 0;
        cr.engraving.beam_direction = Some(if up {
            StemDirection::Up
        } else {
            StemDirection::Down
        });
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
        tick += duration.ticks();
    }
    score.add_measure(measure);
    score
}

fn render(specs: &[Spec], up: bool) -> DisplayList {
    Engraver::new(&beam_score(specs, up), PageSpec::default())
        .expect("engraving")
        .page(0)
}

/// Top staff-line y on the page.
fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(list))
        .map(|b| (b.1 + b.3) / 2)
        .min()
        .expect("staff lines")
}

/// `(x1, start centre y, x2, end centre y)` of every beam, sorted by x and
/// then by y (the primary beam has the smallest y for up stems).
fn beams(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } if item.kind == ItemKind::Beam => Some((x1, y1 + width / 2, x2, y2 + width / 2)),
            _ => None,
        })
        .collect()
}

/// Checks the primary beam's two anchor heights, in fixed units relative to
/// the staff top.
#[track_caller]
fn check_primary(specs: &[Spec], up: bool, start_y: i32, end_y: i32) {
    let list = render(specs, up);
    let top = staff_top(&list);
    let mut beams = beams(&list);
    assert!(!beams.is_empty(), "no beam drawn");
    beams.sort_by_key(|&(_, y1, _, y2)| y1.min(y2));
    let (_, y1, _, y2) = beams[0];
    assert_eq!(y1 - top, start_y, "start anchor y");
    assert_eq!(y2 - top, end_y, "end anchor y");
}

const B4: (u8, i8) = (71, tpc::B);
const G4: (u8, i8) = (67, tpc::G);
const E4: (u8, i8) = (64, tpc::E);
const C4: (u8, i8) = (60, tpc::C);
const A3: (u8, i8) = (57, tpc::A);
const F3: (u8, i8) = (53, tpc::F);
const F5: (u8, i8) = (77, tpc::F);

#[test]
fn a_flat_up_beam_sits_half_a_beam_width_below_the_stem_tip() {
    // Line 4 (middle line): default length 12 qs after the one-beam
    // reduction (`stemlayout.cpp:345-397`); anchor = 8 - 12 + 1 = -3 qs.
    check_primary(
        &[eighth(B4.0, B4.1), eighth(B4.0, B4.1)],
        true,
        -3 * QS,
        -3 * QS,
    );
}

#[test]
fn a_flat_down_beam_sits_half_a_beam_width_above_the_stem_tip() {
    // Same middle line, down stem: anchor = 8 + 12 - 1 = 19 qs.
    check_primary(
        &[eighth(B4.0, B4.1), eighth(B4.0, B4.1)],
        false,
        19 * QS,
        19 * QS,
    );
}

#[test]
fn a_beam_with_one_straight_slope_uses_the_valid_quarter_spaces() {
    // Start at line 8, end at line 6 (two lines apart): desired slant 2 qs;
    // the shortening/valid-position walk leaves pointer-dictator = 1 qs
    // (`beamtremololayout.cpp:251-287,446-510`).
    check_primary(&[eighth(E4.0, E4.1), eighth(G4.0, G4.1)], true, QS, 0);
}

#[test]
fn a_wider_slant_reaches_four_quarter_spaces() {
    // Lines 10 -> 6 (interval 4) across a full group: desired slant 4 qs,
    // anchors 4 and 0 qs (a full staff space of rise).
    let mut specs: Vec<Spec> = (0..7).map(|_| eighth(C4.0, C4.1)).collect();
    specs.push(eighth(G4.0, G4.1));
    check_primary(&specs, true, 4 * QS, 0);
}

#[test]
fn an_inner_note_above_the_beam_moves_the_flat_beam_clear() {
    // Both ends on line 8 (anchor 4 qs); an inner note on line 0 has its
    // anchor at -10 qs, so the flat beam walks up until it clears that anchor
    // and the inner stem reaches `minStemLength` 11 qs
    // (`offsetBeamToRemoveCollisions`, `beamtremololayout.cpp:102-211`):
    // the beam stops at -10 qs (`desiredLen` 12 qs).
    check_primary(
        &[eighth(E4.0, E4.1), eighth(F5.0, F5.1), eighth(E4.0, E4.1)],
        true,
        -10 * QS,
        -10 * QS,
    );
}

#[test]
fn a_small_slope_is_limited_to_one_quarter_space() {
    // Start and middle on line 4, end on line 8: the highest inner note is
    // adjacent to the higher end, so `getSlopeConstraint` returns SMALL_SLOPE
    // (`beamtremololayout.cpp:1194-1205`) and `computeDesiredSlant` returns 1
    // qs: start -3 qs, end -2 qs.
    check_primary(
        &[eighth(B4.0, B4.1), eighth(B4.0, B4.1), eighth(E4.0, E4.1)],
        true,
        -3 * QS,
        -2 * QS,
    );
}

#[test]
fn notes_far_below_the_staff_are_flattened_at_the_target_line_anchor() {
    // Lines 12 and 14 (A3, F3): both default tips are past the target line,
    // so `computeDesiredSlant` returns 0 (`beamtremololayout.cpp:1105-1113`).
    // The flat anchors are 9 qs; `addMiddleLineSlant` (`:513-528`) then moves
    // the dictator two quarter spaces to 7 qs because the pointer is on the
    // target line and the interval is not 1.
    check_primary(
        &[eighth(A3.0, A3.1), eighth(F3.0, F3.1)],
        true,
        7 * QS,
        9 * QS,
    );
}

#[test]
fn double_beams_keep_the_anchor_and_spacing() {
    // Two 16th notes on line 4: default length 13 qs, anchor 8 - 13 + 1 =
    // -4 qs; the second beam lies one `beamDist` (3 qs) toward the notes.
    let specs = [
        Spec {
            pitch: B4.0,
            tpc_value: B4.1,
            duration: DurationType::Sixteenth,
        },
        Spec {
            pitch: B4.0,
            tpc_value: B4.1,
            duration: DurationType::Sixteenth,
        },
    ];
    let list = render(&specs, true);
    let top = staff_top(&list);
    let mut beams = beams(&list);
    assert_eq!(beams.len(), 2);
    beams.sort_by_key(|&(_, y1, _, y2)| y1.min(y2));
    assert_eq!(beams[0].1 - top, -4 * QS);
    assert_eq!(beams[1].1 - top, -4 * QS + 3 * QS);
}

#[test]
fn triple_beams_lengthen_the_stem_and_keep_the_anchor() {
    // Two 32nd notes on line 4: `stemLengthBeamAddition` adds 2 qs to the
    // 14-qs default (`stemlayout.cpp:326-342`), `calcMinStemLength` is 15, so
    // the 16-qs default gives anchor 8 - 16 + 1 = -7 qs. Flat and off the
    // target line, `add8thSpaceSlant` does not apply.
    let specs = [
        Spec {
            pitch: B4.0,
            tpc_value: B4.1,
            duration: DurationType::ThirtySecond,
        },
        Spec {
            pitch: B4.0,
            tpc_value: B4.1,
            duration: DurationType::ThirtySecond,
        },
    ];
    let list = render(&specs, true);
    let top = staff_top(&list);
    let mut beams = beams(&list);
    assert_eq!(beams.len(), 3);
    beams.sort_by_key(|&(_, y1, _, y2)| y1.min(y2));
    assert_eq!(beams[0].1 - top, -7 * QS);
    assert_eq!(beams[1].1 - top, -7 * QS + 3 * QS);
    assert_eq!(beams[2].1 - top, -7 * QS + 6 * QS);
}
