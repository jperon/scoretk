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

//! A lone sixteenth inside a beam group carries a *beamlet*: a one-stroke
//! hook of length `beamMinLen` = 1.1 sp (`styledef.cpp:258`) starting at the
//! stem and pointing toward the neighbouring chord that has the same beam
//! level (`beamlayout.cpp:1021-1032, 1059-1145, 1316-1325`). MusicXML calls
//! those `backward hook` (after a dotted eighth) and `forward hook` (at the
//! start of a group); both are produced by the upstream direction rules, not
//! by a separate drawing path.

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fraction,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, TimeSig,
    Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

/// Beamlet length: `beamMinLen` 1.1 sp, with 1 sp = 1024 fixed units.
const BEAMLET_LEN: i32 = 1126;
const BEAM_WIDTH: i32 = 512;

/// One 4/4 measure holding one beam group. `explicit` selects the MusicXML
/// `<Beam>` path (begin/continue/end); otherwise the modes are computed from
/// the time signature as for LilyPond's automatic beaming.
fn group(durations: &[(DurationType, u8)], up: bool, explicit: bool) -> Score {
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
        chord_rest.kind = ChordRestKind::Chord(chord);
        chord_rest.engraving.beam_mode = if !explicit {
            BeamMode::Auto
        } else if index == 0 {
            BeamMode::Begin
        } else if index + 1 == durations.len() {
            BeamMode::End
        } else {
            BeamMode::Mid
        };
        chord_rest.engraving.beam_start = explicit && index == 0;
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

fn render(durations: &[(DurationType, u8)], up: bool, explicit: bool) -> DisplayList {
    Engraver::new(&group(durations, up, explicit), PageSpec::default())
        .expect("engraving")
        .page(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Toward the preceding chord (`backward hook`).
    Before,
    /// Toward the following chord (`forward hook`).
    After,
}

/// The four beam line endpoints of every beam item, in item order.
fn beams(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Beam { x1, y1, x2, y2, .. } => Some((x1, y1, x2, y2)),
            _ => None,
        })
        .collect()
}

fn stem_xs(list: &DisplayList) -> Vec<(i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } => Some((x, x + w)),
            _ => None,
        })
        .collect()
}

/// The single level-1 beamlet of the group, checked against the upstream
/// length (`beamMinLen`), side and notehead-side placement.
fn check_hook(durations: &[(DurationType, u8)], up: bool, explicit: bool, side: Side) {
    let list = render(durations, up, explicit);
    let beams = beams(&list);
    let stems = stem_xs(&list);
    let primary: Vec<_> = beams
        .iter()
        .filter(|(x1, _, x2, _)| (x2 - x1).abs() > BEAMLET_LEN + 1)
        .map(|&(_, y1, _, y2)| (y1 + y2) / 2 + BEAM_WIDTH / 2)
        .collect();
    assert_eq!(primary.len(), 1, "one primary beam: {beams:?}");
    let hooks: Vec<_> = beams
        .iter()
        .filter(|(x1, _, x2, _)| ((x2 - x1).abs() - BEAMLET_LEN).abs() <= 1)
        .collect();
    assert_eq!(hooks.len(), 1, "exactly one beamlet: {beams:?}");
    let &(x1, y1, x2, y2) = hooks[0];
    let centre = (y1 + y2) / 2 + BEAM_WIDTH / 2;
    if up {
        assert!(
            centre > primary[0],
            "up hook {centre} must sit inside the primary beam {p}",
            p = primary[0]
        );
    } else {
        assert!(
            centre < primary[0],
            "down hook {centre} must sit inside the primary beam {p}",
            p = primary[0]
        );
    }
    match side {
        Side::Before => {
            let head = stems
                .iter()
                .find(|&&(_, right)| (right - x2).abs() <= 1)
                .map(|&(_, right)| right)
                .expect("the beamlet must end on a stem right edge");
            assert!(
                (x2 - head).abs() <= 1,
                "backward hook ends on the stem: {x2} vs {head}"
            );
        }
        Side::After => {
            let head = stems
                .iter()
                .find(|&&(left, _)| (left - x1).abs() <= 1)
                .map(|&(left, _)| left)
                .expect("the beamlet must start on a stem left edge");
            assert!(
                (x1 - head).abs() <= 1,
                "forward hook starts on the stem: {x1} vs {head}"
            );
        }
    }
}

const DOT8_16: &[(DurationType, u8)] = &[(DurationType::Eighth, 1), (DurationType::Sixteenth, 0)];
const SIXTEENTH_DOT8: &[(DurationType, u8)] =
    &[(DurationType::Sixteenth, 0), (DurationType::Eighth, 1)];
const EIGHTH_16_EIGHTH: &[(DurationType, u8)] = &[
    (DurationType::Eighth, 0),
    (DurationType::Sixteenth, 0),
    (DurationType::Eighth, 0),
];
const BAR_THREE: &[(DurationType, u8)] = &[
    (DurationType::Eighth, 1),
    (DurationType::Sixteenth, 0),
    (DurationType::Eighth, 0),
    (DurationType::Eighth, 0),
];

#[test]
fn a_16th_after_a_dotted_eighth_hooks_back_with_up_stems() {
    check_hook(DOT8_16, true, false, Side::Before);
}

#[test]
fn a_16th_after_a_dotted_eighth_hooks_back_with_down_stems() {
    check_hook(DOT8_16, false, false, Side::Before);
}

#[test]
fn a_16th_before_a_dotted_eighth_hooks_forward_with_up_stems() {
    check_hook(SIXTEENTH_DOT8, true, false, Side::After);
}

#[test]
fn a_16th_before_a_dotted_eighth_hooks_forward_with_down_stems() {
    check_hook(SIXTEENTH_DOT8, false, false, Side::After);
}

#[test]
fn a_lone_16th_between_eighths_hooks_forward_per_upstream() {
    // `calcIsBeamletBefore` (`beamlayout.cpp:1091-1144`): equal neighbour
    // levels and a tick that does not end the beat subdivision → `false`.
    check_hook(EIGHTH_16_EIGHTH, true, false, Side::After);
    check_hook(EIGHTH_16_EIGHTH, false, false, Side::After);
}

#[test]
fn the_third_bar_of_beam_side_breaks_at_the_beat_and_hooks_the_16th_back() {
    // `groups.cpp:71`: in 4/4 the eighth on beat 2 is a group node for 16ths
    // but not when the current beat carries no shorter subdivision; the 16th
    // keeps a backward level-1 hook inside the single group (beam_side, bar 3).
    for &up in &[true, false] {
        let list = render(BAR_THREE, up, false);
        let beams = beams(&list);
        let primary: Vec<_> = beams
            .iter()
            .filter(|(x1, _, x2, _)| (x2 - x1).abs() > BEAMLET_LEN + 1)
            .map(|&(_, y1, _, y2)| (y1 + y2) / 2 + BEAM_WIDTH / 2)
            .collect();
        assert_eq!(primary.len(), 1, "one beam group: {beams:?}");
        let hooks: Vec<_> = beams
            .iter()
            .filter(|(x1, _, x2, _)| ((x2 - x1).abs() - BEAMLET_LEN).abs() <= 1)
            .collect();
        assert_eq!(hooks.len(), 1, "exactly one beamlet: {beams:?}");
        let &(_, y1, x2, y2) = hooks[0];
        let centre = (y1 + y2) / 2 + BEAM_WIDTH / 2;
        if up {
            assert!(
                centre > primary[0],
                "up hook {centre} inside {p}",
                p = primary[0]
            );
        } else {
            assert!(
                centre < primary[0],
                "down hook {centre} inside {p}",
                p = primary[0]
            );
        }
        let head = stem_xs(&list)
            .iter()
            .find(|&&(_, right)| (right - x2).abs() <= 1)
            .map(|&(_, right)| right)
            .expect("the backward hook ends on a stem right edge");
        assert!(
            (x2 - head).abs() <= 1,
            "backward hook ends on {head}, not {x2}"
        );
    }
}

#[test]
fn explicit_musicxml_beams_keep_the_same_hooks() {
    for &up in &[true, false] {
        check_hook(DOT8_16, up, true, Side::Before);
        check_hook(SIXTEENTH_DOT8, up, true, Side::After);
        check_hook(EIGHTH_16_EIGHTH, up, true, Side::After);
    }
}
