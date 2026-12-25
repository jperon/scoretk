// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the vertical frame distance rules.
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

//! `SystemLayout::minDistance` (`rendering/score/systemlayout.cpp:2900-2930`):
//! frame padding follows the file's version and a manual n-olet stays out of
//! the skylines (`autoplace.cpp:136-198`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StyleSettings, Track, VerticalFrame,
};
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::{Engraver, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn first_staff_line(engraver: &Engraver, page: usize) -> i32 {
    engraver
        .page(page)
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .min()
        .expect("a staff line")
}

fn corpus(name: &str) -> Score {
    let path = format!(
        "{}/../../tests/corpus/v3/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(path).expect("corpus");
    read_score(&MsczContainer::from_bytes(&bytes).expect("container")).expect("score")
}

#[test]
fn test_tuplets8_first_staff_sits_seven_spaces_below_the_title_frame() {
    let score = corpus("testTuplets8.mscx");
    let engraver = Engraver::from_score(&score).expect("engrave");
    let spec = engraver.spec();
    let frame_bottom = spec.margin_top + spec.title_frame_height - spec.title_frame_bottom_gap;
    assert_eq!(
        first_staff_line(&engraver, 0) - frame_bottom,
        7 * SP,
        "the VBox default bottomGap is frameSystemDistance"
    );
    // The outer triplet of measure 1 has `<autoplace>0</autoplace>` and rises
    // about 6.5 sp; `autoplace.cpp:195-198` adds a n-olet inside
    // `if (item->autoplace())`, so the system's top skyline keeps the inner
    // automatic quintuplet only.
    let min_top = engraver.systems()[0].min_top;
    assert!(min_top > 0 && min_top < 6 * SP, "min_top {min_top}");
}

fn padding_score(version: u32) -> Score {
    let mut score = Score::new();
    score.engraving.style = StyleSettings::for_msc_version(version);
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::ZERO, Fraction::ONE);
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::new(staff, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        let note = score.add_note(Note::new(if index == 0 { 36 } else { 67 }, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(Duration::whole());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 1,
        height: 5.0,
        top_gap: Some(1.0),
        bottom_gap: Some(1.0),
        ..VerticalFrame::default()
    });
    score
}

#[test]
fn both_frame_paddings_depend_on_the_file_version() {
    // `ReadStyleHook`: `paddingToNotationAbove/Below` stay 0 before 4.60,
    // 2 sp from 4.60 on (`styledef.cpp:141-142`).
    for version in [301, 400, 420, 440, 450, 459] {
        let score = padding_score(version);
        let engraver = Engraver::from_score(&score).expect("engrave");
        let spec = engraver.spec();
        assert_eq!(spec.padding_to_notation_above, 0, "{version}");
        assert_eq!(spec.padding_to_notation_below, 0, "{version}");
        let systems = engraver.systems();
        let (upper, lower) = (&systems[0], &systems[1]);
        let expected = 1024.max(upper.min_bottom + spec.padding_to_notation_above)
            + 5 * SP
            + 1024.max(lower.min_top + spec.padding_to_notation_below);
        assert_eq!(
            lower.y - upper.y - upper.height,
            expected,
            "{version}: both paddings apply to a middle frame"
        );
        assert!(
            upper.min_bottom > SP,
            "{version}: the low note must give ink below the staff"
        );
    }
    for version in [460, 470] {
        let score = padding_score(version);
        let engraver = Engraver::from_score(&score).expect("engrave");
        let spec = engraver.spec();
        assert_eq!(spec.padding_to_notation_above, 2 * SP, "{version}");
        assert_eq!(spec.padding_to_notation_below, 2 * SP, "{version}");
        let systems = engraver.systems();
        let (upper, lower) = (&systems[0], &systems[1]);
        let expected =
            (upper.min_bottom + 2 * SP).max(1024) + 5 * SP + (lower.min_top + 2 * SP).max(1024);
        assert_eq!(lower.y - upper.y - upper.height, expected, "{version}");
    }
}

#[test]
fn the_reader_uses_the_version_threshold_for_400_to_459() {
    for (version, expected) in [
        ("3.01", 0.0),
        ("4.00", 0.0),
        ("4.20", 0.0),
        ("4.40", 0.0),
        ("4.50", 0.0),
        ("4.60", 2.0),
        ("4.70", 2.0),
    ] {
        let xml = format!(
            "<museScore version=\"{version}\"><Score><Division>480</Division></Score></museScore>"
        );
        let container = MsczContainer::from_bytes(xml.as_bytes()).expect("container");
        let score = read_score(&container).expect("score");
        assert_eq!(
            score.engraving.style.padding_to_notation_above_sp, expected,
            "{version}"
        );
        assert_eq!(
            score.engraving.style.padding_to_notation_below_sp, expected,
            "{version}"
        );
    }
}
