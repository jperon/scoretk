// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests de gravure des cadres verticaux et de texte.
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

//! Cadres verticaux et de texte (`<VBox>`, `<TBox>`) : systèmes sans portée
//! dans la pagination (`pagelayout.cpp:139-290`, `systemlayout.cpp:2900-2930`,
//! `boxlayout.cpp:337-362`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, CreditJustify, Duration, Fraction, FrameText,
    Measure, Note, Part, RichText, Score, Segment, SegmentItem, SegmentType, Staff, Track,
    VerticalFrame, VerticalFrameKind,
};
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::Engraver;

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

fn text_frame(measure: usize, text: &str) -> VerticalFrame {
    let texts = if text.is_empty() {
        Vec::new()
    } else {
        vec![FrameText {
            text: RichText::new(text),
            justify: CreditJustify::Left,
            font_size: None,
        }]
    };
    VerticalFrame {
        measure,
        kind: VerticalFrameKind::Text,
        texts,
        ..VerticalFrame::default()
    }
}

fn engrave(score: &Score) -> Engraver {
    Engraver::from_score(score).expect("engraving")
}

/// Top staff line of each system of `page`, from top to bottom.
fn system_tops(engraver: &Engraver, page: usize) -> Vec<i32> {
    let mut lines: Vec<i32> = engraver
        .page(page)
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines.into_iter().step_by(5).collect()
}

#[test]
fn a_leading_text_frame_is_drawn_above_the_first_system() {
    let mut boxed = score(false);
    boxed
        .engraving
        .vertical_frames
        .push(text_frame(0, "Frame words"));
    let plain = engrave(&score(false));
    let boxed = engrave(&boxed);
    assert!(system_tops(&boxed, 0)[0] > system_tops(&plain, 0)[0]);
    assert!(boxed
        .page(0)
        .items
        .iter()
        .any(|item| matches!(item.geometry, Geometry::Text { codepoint, .. } if codepoint == u16::from(b'F'))));
}

#[test]
fn a_vertical_frame_with_a_page_break_ends_the_page() {
    let mut boxed = score(false);
    boxed.engraving.vertical_frames.push(VerticalFrame {
        measure: 2,
        page_break: true,
        ..VerticalFrame::default()
    });
    let boxed = engrave(&boxed);
    assert_eq!(boxed.page_count(), 2);
    assert_eq!(system_tops(&boxed, 0).len(), 1);
    assert_eq!(system_tops(&boxed, 1).len(), 1);
}

#[test]
fn an_empty_text_frame_keeps_two_systems_apart() {
    let mut boxed = score(false);
    boxed.engraving.vertical_frames.push(text_frame(2, ""));
    let boxed = system_tops(&engrave(&boxed), 0);
    assert_eq!(boxed.len(), 2);
    // The staff (4 sp), `systemFrameDistance`, `frameSystemDistance` (7 sp
    // each, `styledef.cpp`) and the empty line of the frame.
    let distance = boxed[1] - boxed[0];
    assert!(distance > 18 * 1024 && distance < 21 * 1024, "{distance}");
}

#[test]
fn a_lone_leading_vertical_frame_keeps_the_title_layout() {
    let mut boxed = score(true);
    boxed
        .engraving
        .vertical_frames
        .push(VerticalFrame::default());
    let plain = engrave(&score(true));
    assert_eq!(engrave(&boxed).page(0).items, plain.page(0).items);
}
