// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the frame entries in the page-fill cap.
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

//! Page filling counts one fixed entry per vertical frame
//! (`pagelayout.cpp:628-634,761`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Credit, CreditStyle, Duration, Fraction,
    Measure, Note, Part, RichText, Score, Segment, SegmentItem, SegmentType, Staff, Track,
    VerticalFrame, VerticalFrameKind,
};
use scoretk_engrave::{Engraver, PageSpec, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

/// One whole-note measure per system, with a line break after the measures
/// listed in `breaks`.
fn score(breaks: &[usize]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    for index in 0..=breaks.len() {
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
        measure.line_break = breaks.contains(&index);
        score.add_measure(measure);
    }
    score
}

/// Gaps between the bottom and the top staff line of consecutive systems of
/// `page`, in staff spaces.
fn gaps(engraver: &Engraver, page: usize) -> Vec<f64> {
    let systems: Vec<_> = engraver
        .systems()
        .iter()
        .filter(|system| system.page == page)
        .collect();
    systems
        .windows(2)
        .map(|pair| f64::from(pair[1].y - pair[0].y - pair[0].height) / f64::from(SP))
        .collect()
}

fn assert_gaps(gaps: &[f64], expected: f64, label: &str) {
    for (index, gap) in gaps.iter().enumerate() {
        assert!(
            (gap - expected).abs() <= 0.05,
            "{label} gap {index}: {gap:.3} sp, expected {expected:.3} sp"
        );
    }
}

#[test]
fn a_title_frame_counts_in_the_page_fill_cap() {
    let mut score = score(&[0, 1, 2]);
    let mut credit = Credit::new(RichText::new("Title"), CreditStyle::Title);
    credit.page = 1;
    credit.vbox_height = 10.0;
    score.add_credit(credit);
    let engraver = Engraver::from_score(&score).expect("engrave");
    // 4 staff entries + 1 title frame: 6 * 5 = 30 sp for three gaps, 10 sp
    // each on top of `minSystemSpread` 8.5 sp (`pagelayout.cpp:761`).
    assert_gaps(&gaps(&engraver, 0), 18.5, "title frame");
}

#[test]
fn a_frameless_page_keeps_its_gaps() {
    let engraver = Engraver::from_score(&score(&[0, 1])).expect("engrave");
    // 3 staff entries, no frame: the 18 sp cap gives 9 sp per gap.
    assert_gaps(&gaps(&engraver, 0), 17.5, "frameless");
}

#[test]
fn an_intermediate_frame_adds_one_entry_and_the_title_is_not_counted_twice() {
    let mut score = score(&[0, 1, 2, 3, 4, 5, 6]);
    let mut credit = Credit::new(RichText::new("Title"), CreditStyle::Title);
    credit.page = 1;
    credit.vbox_height = 10.0;
    score.add_credit(credit);
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 0,
        kind: VerticalFrameKind::Vertical,
        height: 10.0,
        first_credit: 0,
        credit_count: 1,
        ..VerticalFrame::default()
    });
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 2,
        kind: VerticalFrameKind::Text,
        height: 1.0,
        ..VerticalFrame::default()
    });
    // A tall page leaves the fill cap, not the free room, binding the gaps.
    let mut spec = PageSpec::from_score(&score);
    spec.page_height = 260 * SP;
    let engraver = Engraver::new(&score, spec).expect("engrave");
    let spec = engraver.spec();
    // The frames path stands in for the title frame: no second title count.
    assert_eq!(spec.title_frame_height, 0);
    assert_eq!(spec.vertical_frames.len(), 2);
    // 8 staff entries + 2 frames = 10 entries, 6 * 10 = 60 sp over the six
    // stretchable gaps (the gap below the intermediate frame is fixed).
    let all = gaps(&engraver, 0);
    assert_eq!(all.len(), 7);
    for index in [0, 2, 3, 4, 5, 6] {
        assert!(
            (all[index] - 18.5).abs() <= 0.05,
            "gap {index}: {:.3} sp, expected 18.500 sp",
            all[index]
        );
    }
}

#[test]
fn a_frame_after_the_last_system_counts_on_its_page() {
    let mut score = score(&[0, 1, 2]);
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 4,
        kind: VerticalFrameKind::Text,
        height: 1.0,
        ..VerticalFrame::default()
    });
    let engraver = Engraver::from_score(&score).expect("engrave");
    let spec = engraver.spec();
    assert!(!spec.vertical_frames.is_empty());
    // 4 staff entries + the trailing frame = 5 entries, 6 * 5 = 30 sp for
    // the three gaps.
    assert_gaps(&gaps(&engraver, 0), 18.5, "trailing frame");
}

// `verticalgapdata.cpp:61-69, 145-148`: the section gap is divided by
// `spreadSystem` before `maxPageFillSpread` caps it, so it gains up to
// `maxPageFillSpread * spreadSystem`. MuseScore 4.7.4 reference: 23.5 sp.
#[test]
fn the_section_gap_gains_the_fill_cap_times_its_factor() {
    let bytes = include_bytes!("../../../tests/corpus/v4/testNoteheads2.mscx");
    let container = MsczContainer::from_bytes(bytes.as_slice()).expect("MSCZ container");
    let score = read_score(&container).expect("MSCX score");
    let engraver = Engraver::new(&score, PageSpec::from_score(&score)).expect("engrave");
    let gaps = gaps(&engraver, 0);
    assert_eq!(gaps.len(), 1);
    assert!((gaps[0] - 23.5).abs() <= 0.1, "gap {:.3} sp", gaps[0]);
}
