// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests de gravure des cadres horizontaux.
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

//! Cadres horizontaux (`<HBox>`) : leur largeur est prise telle quelle entre
//! les mesures (`horizontalspacing.cpp:66-100`, `systemlayout.cpp:165-263`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, HorizontalFrame, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::Engraver;

/// 5 sp in engraver units.
const BOX: i32 = 5 * 1024;

fn score(line_break: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    for index in 0..4 {
        let mut measure = Measure::new(index, Fraction::ZERO, Fraction::ONE);
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::new(staff, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        measure.line_break = line_break && index == 1;
        score.add_measure(measure);
    }
    score
}

fn frame(measure: usize) -> HorizontalFrame {
    HorizontalFrame {
        measure,
        ..HorizontalFrame::default()
    }
}

/// `(from, to)` of the top staff line runs, per system from top to bottom.
fn staff_lines(engraver: &Engraver) -> Vec<Vec<(i32, i32)>> {
    let mut rects: Vec<(i32, i32, i32)> = engraver
        .page(0)
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, .. } => Some((y, x, x + w)),
            _ => None,
        })
        .collect();
    rects.sort_unstable();
    let mut systems: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut top = i32::MIN;
    for (y, from, to) in rects {
        // Lines of one staff are one space apart: keep the first of five.
        if y > top.saturating_add(5 * 1024) {
            top = y;
            systems.push(Vec::new());
        }
        if y == top {
            if let Some(system) = systems.last_mut() {
                system.push((from, to));
            }
        }
    }
    systems
}

fn clefs(engraver: &Engraver) -> usize {
    engraver
        .page(0)
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Clef)
        .count()
}

fn engrave(score: &Score) -> Engraver {
    Engraver::from_score(score).expect("engraving")
}

#[test]
fn a_leading_frame_indents_the_first_system_only() {
    let mut boxed = score(true);
    boxed.engraving.horizontal_frames.push(frame(0));
    let plain = staff_lines(&engrave(&score(true)));
    let boxed = staff_lines(&engrave(&boxed));
    assert_eq!(boxed.len(), 2);
    assert_eq!(boxed[0][0].0, plain[0][0].0 + BOX);
    // Justification rounds each segment down.
    assert!((boxed[0][0].1 - plain[0][0].1).abs() <= 64);
    assert_eq!(boxed[1], plain[1]);
}

#[test]
fn a_frame_with_a_break_ends_its_system() {
    let mut boxed = score(false);
    boxed.engraving.horizontal_frames.push(HorizontalFrame {
        line_break: true,
        ..frame(2)
    });
    let plain = staff_lines(&engrave(&score(true)));
    let engraver = engrave(&boxed);
    assert_eq!(engraver.systems().len(), 2);
    assert_eq!(engraver.systems()[0].count, 2);
    let boxed = staff_lines(&engraver);
    assert_eq!(boxed[0].len(), 1);
    assert_eq!(boxed[0][0].0, plain[0][0].0);
    assert!((boxed[0][0].1 - (plain[0][0].1 - BOX)).abs() <= 64);
    assert_eq!(boxed[1], plain[1]);
}

#[test]
fn a_frame_inside_a_system_cuts_the_staff() {
    let plain = engrave(&score(false));
    for (header, extra_clefs) in [(true, 1), (false, 0)] {
        let mut boxed = score(false);
        boxed.engraving.horizontal_frames.push(HorizontalFrame {
            create_system_header: header,
            ..frame(2)
        });
        let engraver = engrave(&boxed);
        assert_eq!(engraver.systems().len(), 1);
        let lines = staff_lines(&engraver);
        assert_eq!(lines[0].len(), 2, "{lines:?}");
        assert_eq!(lines[0][1].0 - lines[0][0].1, BOX);
        assert_eq!(clefs(&engraver), clefs(&plain) + extra_clefs);
    }
}
