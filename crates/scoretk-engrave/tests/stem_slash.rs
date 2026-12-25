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

//! Stem slash of an acciaccatura (`TLayout::layoutStemSlash`,
//! `tlayout.cpp:5214-5285`, `ChordLayout::layoutStem`,
//! `chordlayout.cpp:1262-1275`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Duration, Fraction, GraceChord, GraceType, Measure, Note,
    Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const SP_F: f64 = SP as f64;
/// Leland `noteheadBlack` width (`bbox[2] - bbox[0] = 325` font units).
const HEAD_W: f64 = 1331.0;
/// Leland `flag8thUp` right edge (`bbox[2] = 289`).
const FLAG_UP_RIGHT: f64 = 1184.0;
/// Leland `flag8thDown` right edge (`bbox[2] = 309`).
const FLAG_DOWN_RIGHT: f64 = 1266.0;
/// `styledef.cpp:240-242`: 2.0 sp position, 40 degrees, 0.125 sp thickness.
const POSITION: f64 = 2.0 * SP_F;
const THICKNESS: f64 = 0.125 * SP_F;
const TAN_40: f64 = 0.839_099_631_497_271_6;
const COS_40: f64 = 0.766_044_443_118_978;
const SIN_40: f64 = 0.642_787_609_686_539_3;
/// `graceNoteMag` (`styledef.cpp:474`) in 1/1024.
const OWN: f64 = 717.0;
const OWN_RATIO: f64 = OWN / 1024.0;

#[derive(Clone, Copy)]
struct Grace {
    kind: GraceType,
    duration: Duration,
    stem: StemDirection,
    pitch: u8,
    tpc: i8,
}

impl Grace {
    fn acciaccatura(stem: StemDirection) -> Self {
        Self {
            kind: GraceType::Acciaccatura,
            duration: Duration::eighth(),
            stem,
            pitch: 67,
            tpc: 15,
        }
    }

    fn note(mut self, pitch: u8, tpc: i8) -> Self {
        self.pitch = pitch;
        self.tpc = tpc;
        self
    }
}

fn score(graces: &[Grace], style: impl FnOnce(&mut scoretk_core::model::StyleSettings)) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut chord = Chord::default();
    let main_note = score.add_note(Note::new(60, 14));
    chord.notes.push(main_note);
    for grace in graces {
        let mut value = GraceChord::new(grace.kind, grace.duration);
        value.chord.engraving.stem = grace.stem;
        let note = score.add_note(Note::new(grace.pitch, grace.tpc));
        value.chord.notes.push(note);
        chord.grace_chords.push(value);
    }
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    measure.add_segment(segment);
    score.add_measure(measure);
    style(&mut score.engraving.style);
    score
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn render(graces: &[Grace]) -> DisplayList {
    page(&score(graces, |_| {}))
}

#[derive(Clone, Copy, Debug)]
struct Stroke {
    start: (i32, i32),
    end: (i32, i32),
    width: i32,
}

fn slashes(list: &DisplayList) -> Vec<Stroke> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StemSlash)
        .map(|item| match item.geometry {
            Geometry::Stroke {
                start,
                c1,
                c2,
                end,
                width,
            } => {
                // Straight line: the two cubic controls lie on the segment.
                for (control, t) in [(c1, 1), (c2, 2)] {
                    let expected = (
                        start.0 + (end.0 - start.0) * t / 3,
                        start.1 + (end.1 - start.1) * t / 3,
                    );
                    assert!(
                        (control.0 - expected.0).abs() <= 1 && (control.1 - expected.1).abs() <= 1,
                        "non collinear control {control:?} vs {expected:?}"
                    );
                }
                Stroke { start, end, width }
            }
            other => panic!("a stem slash is a stroke, got {other:?}"),
        })
        .collect()
}

fn grace_id<'a>(list: &'a DisplayList, item: &'a scoretk_engrave::DisplayItem) -> bool {
    item.source
        .xml_id(&list.sources)
        .is_some_and(|id| id.contains("-g"))
}

fn grace_heads(list: &DisplayList) -> Vec<(i32, i32)> {
    let mut heads: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead && grace_id(list, item))
        .filter_map(|item| match item.geometry {
            Geometry::Path { x, y, .. } => Some((x, y)),
            _ => None,
        })
        .collect();
    heads.sort_unstable();
    heads
}

/// `StemLayout::calcDefaultStemLength` for one grace note with a hook:
/// chord height 0, stem part `14/4 * 0.7 sp`, no reduction in the middle
/// staff (`linked-ties` rules). The notehead anchor and the hook anchor are
/// the raw SMuFL anchors scaled by `graceNoteMag` (`Note::stemUpSE` /
/// `stemDownNW`, `Hook::smuflAnchor`).
fn hand_stem_top_and_bottom(head_y: i32, up: bool) -> (i32, i32) {
    // Pitch 67 (line 6). Up: `stemEndPositionMag = 12 - 9.8 = -1.8 > -3`,
    // no reduction, `stemLength = 14` quarter spaces. Down:
    // `stemEndPositionMag = 12 + 9.8 = 21.8 >= 19`,
    // extension = `ceil(21.8) - 19 = 3`, half-spaces 1, reduction row 0 = 2
    // capped at 1 by the traditional hook (`stemlayout.cpp:378-383`), so
    // `stemLength = 13`; both scale only the stem part (`:120`).
    let stem_qs = if up { 14.0 } else { 13.0 };
    let stem_len = (stem_qs / 4.0 * SP_F * OWN_RATIO).round() as i32;
    let note_anchor = if up {
        (-40.0 * SP_F / 250.0 * OWN_RATIO).round() as i32
    } else {
        (42.0 * SP_F / 250.0 * OWN_RATIO).round() as i32
    };
    let hook_anchor = if up {
        (2.0 * SP_F / 250.0 * OWN_RATIO).round() as i32
    } else {
        (-SP_F / 250.0 * OWN_RATIO).round() as i32
    };
    if up {
        (head_y - stem_len + hook_anchor, head_y + note_anchor)
    } else {
        (head_y + note_anchor, head_y + stem_len + hook_anchor)
    }
}

/// `(x, y, w, h)` of the grace stems, left to right.
fn grace_stems(list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    let mut stems: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem && grace_id(list, item))
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, h } => Some((x, y, w, h)),
            _ => None,
        })
        .collect();
    stems.sort_unstable();
    stems
}

fn near(value: i32, expected: f64, label: &str) {
    assert!(
        (f64::from(value) - expected).abs() <= 2.0,
        "{label}: {value} vs {expected:.2} (diff {})",
        f64::from(value) - expected
    );
}

#[test]
fn isolated_eighth_stem_up_follows_the_hook_case() {
    let list = render(&[Grace::acciaccatura(StemDirection::Up)]);
    let slash = slashes(&list);
    assert_eq!(slash.len(), 1, "one stem slash");
    let stem = grace_stems(&list)[0];
    let head = grace_heads(&list)[0];
    let line = slash[0];
    let stem_x = f64::from(stem.0);
    let stem_width = 102.0 * OWN_RATIO;
    let left_hang = HEAD_W * OWN_RATIO / 2.0;
    // `tlayout.cpp:5244-5246`: startX = stem right - leftHang,
    // startY = stem tip + 0.7 * 2 sp (hook, no height reduction 0.66).
    let start_x = stem_x + stem_width - left_hang;
    let (hand_top, hand_bottom) = hand_stem_top_and_bottom(head.1, true);
    near(stem.1, f64::from(hand_top), "stem top");
    near(stem.1 + stem.3, f64::from(hand_bottom), "stem bottom");
    let start_y = f64::from(hand_top) + POSITION * OWN_RATIO;
    // `tlayout.cpp:5258-5259`: endX = hook bbox right,
    // endY = startY + up * (endX - startX) * tan(40 deg), up = -1.
    let end_x = stem_x + FLAG_UP_RIGHT * OWN_RATIO;
    let end_y = start_y - (end_x - start_x) * TAN_40;
    near(line.start.0, start_x, "start x");
    near(line.start.1, start_y, "start y");
    near(line.end.0, end_x, "end x");
    near(line.end.1, end_y, "end y");
    // `tlayout.cpp:5279`: 0.125 sp * graceNoteMag 0.7 = 0.0875 sp.
    near(line.width, THICKNESS * OWN_RATIO, "width");
}

#[test]
fn isolated_eighth_stem_down_uses_the_down_flag() {
    let list = render(&[Grace::acciaccatura(StemDirection::Down)]);
    let slash = slashes(&list);
    assert_eq!(slash.len(), 1, "one stem slash");
    let stem = grace_stems(&list)[0];
    let head = grace_heads(&list)[0];
    let line = slash[0];
    let stem_x = f64::from(stem.0);
    let stem_width = 102.0 * OWN_RATIO;
    let left_hang = HEAD_W * OWN_RATIO / 2.0;
    let start_x = stem_x + stem_width - left_hang;
    // Stem tip is the bottom of the rect; up sign is +1 for a down stem.
    let (hand_top, hand_bottom) = hand_stem_top_and_bottom(head.1, false);
    near(stem.1, f64::from(hand_top), "stem top");
    near(stem.1 + stem.3, f64::from(hand_bottom), "stem bottom");
    let stem_tip_y = f64::from(hand_bottom);
    let start_y = stem_tip_y - POSITION * OWN_RATIO;
    let end_x = stem_x + FLAG_DOWN_RIGHT * OWN_RATIO;
    let end_y = start_y + (end_x - start_x) * TAN_40;
    near(line.start.0, start_x, "start x");
    near(line.start.1, start_y, "start y");
    near(line.end.0, end_x, "end x");
    near(line.end.1, end_y, "end y");
    near(line.width, THICKNESS * OWN_RATIO, "width");
}

#[test]
fn a_beamed_grace_group_draws_one_slash_on_its_first_note() {
    let first = Grace::acciaccatura(StemDirection::Up);
    let second = Grace::acciaccatura(StemDirection::Up).note(67, 15);
    let list = render(&[first, second]);
    let slash = slashes(&list);
    assert_eq!(slash.len(), 1, "one slash for the beam group");
    let heads = grace_heads(&list);
    assert_eq!(heads.len(), 2);
    assert!(heads[0].0 < heads[1].0, "two grace heads left to right");
    let stems = grace_stems(&list);
    assert_eq!(stems.len(), 2);
    let line = slash[0];
    let stem = stems[0];
    let stem_x = f64::from(stem.0);
    let stem_width = 102.0 * OWN_RATIO;
    let left_hang = HEAD_W * OWN_RATIO / 2.0;
    let start_x = stem_x + stem_width - left_hang;
    // Beamed chord, no hook: `tlayout.cpp:5245-5246` applies 0.66.
    let start_y = f64::from(stem.1) + POSITION * OWN_RATIO * 0.66;
    // `tlayout.cpp:5265-5271`, flat beam: length = 2 sp, angle 40 deg.
    let length = 2.0 * SP_F;
    let end_x = start_x + length * COS_40;
    let end_y = start_y - length * SIN_40;
    near(line.start.0, start_x, "start x");
    near(line.start.1, start_y, "start y");
    near(line.end.0, end_x, "end x");
    near(line.end.1, end_y, "end y");
    // Drawn on the first (leftmost) chord, not the second.
    assert!(
        (f64::from(line.start.0) - start_x).abs() < 2.0
            && (f64::from(line.start.0) - f64::from(stems[1].0)).abs() > 200.0,
        "slash on first stem {:?}, second {:?}",
        stems[0],
        stems[1]
    );
    near(line.width, THICKNESS * OWN_RATIO, "width");
}

#[test]
fn an_appoggiatura_has_no_slash() {
    let appoggiatura = Grace {
        kind: GraceType::Appoggiatura,
        duration: Duration::eighth(),
        stem: StemDirection::Up,
        pitch: 67,
        tpc: 15,
    };
    let list = render(&[appoggiatura]);
    assert!(slashes(&list).is_empty());
    assert!(
        list.items
            .iter()
            .any(|item| item.kind == ItemKind::Flag && grace_id(&list, item)),
        "the eighth still has its hook"
    );
}

#[test]
fn style_sets_the_slash_thickness() {
    let mut score = score(&[Grace::acciaccatura(StemDirection::Up)], |style| {
        style.set_value("stemSlashThickness", "0.25");
    });
    let list = page(&score);
    let slash = slashes(&list);
    assert_eq!(slash.len(), 1);
    // 0.25 sp * 0.7 = 0.175 sp -> round(179.2) = 179.
    near(slash[0].width, 0.25 * SP_F * OWN_RATIO, "width");
    // The exact 4.7.4 default (0.125 sp) is omitted by the writer and gives
    // the 0.0875 sp width of the first test.
    score
        .engraving
        .style
        .set_value("stemSlashThickness", "0.125");
    assert_eq!(slashes(&page(&score))[0].width, 90);
    let _ = PageSpec::from_score(&score);
}
