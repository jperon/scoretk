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

//! Brackets and spanning bar lines when empty staves are condensed.
//!
//! `hide_empty_staves` removes a staff from a system, not the group it belongs
//! to: a bracket/brace (`createBracket`, `systemlayout.cpp:2377-2407`) and a
//! spanning bar line (`nextVisibleSpannedStaff`, `barline.cpp:193-210`) are
//! trimmed to the first and last remaining staff of the group. A group whose
//! staves are all hidden keeps no symbol.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig, Measure,
    Note, Part, Rest, Score, Segment, SegmentItem, SegmentType, Staff, StaffBracket, TimeSig,
    Track,
};
use scoretk_engrave::{DisplayItem, EngraveOptions, Engraver, Geometry, ItemKind, SP};

fn chord_rest(score: &mut Score, measure: &mut Measure, staff: usize, note: bool) {
    let kind = if note {
        let id = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(id);
        ChordRestKind::Chord(chord)
    } else {
        ChordRestKind::Rest(Rest::default())
    };
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = kind;
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::new(score.staves[staff].id, 0),
        SegmentItem::ChordRest(rest),
    );
    measure.add_segment(segment);
}

fn header(measure: &mut Measure, staff: usize) {
    let track = Track::new(score_staff_id(staff), 0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(track, SegmentItem::KeySig(KeySig::new(Key::C)));
    measure.add_segment(key);
}

fn score_staff_id(staff: usize) -> scoretk_core::model::StaffId {
    scoretk_core::model::StaffId::from_raw(staff as u32)
}

/// Two systems. The first piano staff of the first group is silent on the
/// second system, its second staff still sounds; both staves of the second
/// piano group are silent there; one unrelated staff sounds throughout.
fn two_piano_groups() -> Score {
    let mut score = Score::new();
    let piano = score.add_part(Part::new("Piano", "Pno."));
    let first = score.add_staff_with(piano, Staff::new(piano));
    let second = score.add_staff(piano);
    let solo_part = score.add_part(Part::new("Solo", "S."));
    let solo = score.add_staff_with(solo_part, Staff::new(solo_part));
    let silent_part = score.add_part(Part::new("Silent", "Sil."));
    let silent_first = score.add_staff_with(silent_part, Staff::new(silent_part));
    let silent_second = score.add_staff(silent_part);

    for group in [first, silent_first] {
        score.staves[group.index()].brackets.push(StaffBracket {
            kind: 1,
            span: 2,
            visible: true,
        });
        score.staves[group.index()].bar_line_span = true;
    }
    for number in 0..2 {
        let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
        for staff in [first, second, solo, silent_first, silent_second] {
            header(&mut measure, staff.index());
        }
        for staff in [first, second, solo, silent_first, silent_second] {
            let sounds =
                number == 0 || staff.index() == second.index() || staff.index() == solo.index();
            chord_rest(&mut score, &mut measure, staff.index(), sounds);
        }
        if number == 0 {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    score
}

fn on_system(page: &scoretk_engrave::DisplayList, system: usize) -> Vec<&DisplayItem> {
    page.items
        .iter()
        .filter(|item| item.source.system_index() == Some(system))
        .collect()
}

fn brace_boxes(page: &scoretk_engrave::DisplayList, system: usize) -> Vec<(i32, i32)> {
    on_system(page, system)
        .into_iter()
        .filter(|item| matches!(item.geometry, Geometry::Scaled { .. }))
        .filter_map(|item| item.bbox(page).map(|(_, y0, _, y1)| (y0, y1)))
        .collect()
}

#[test]
fn a_condensed_group_keeps_its_brace_and_a_fully_hidden_group_loses_it() {
    let score = two_piano_groups();
    let options = EngraveOptions {
        hide_empty_staves: true,
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).unwrap();
    assert_eq!(engraver.systems()[0].visible_staves, vec![0, 1, 2, 3, 4]);
    assert_eq!(
        engraver.systems()[1].visible_staves,
        vec![1, 2],
        "only the sounding staves of the second system remain"
    );
    let page = engraver.page(0);

    // System 1 keeps both groups' braces, spanning all their staves.
    assert_eq!(brace_boxes(&page, 0).len(), 2);
    // On system 2, the first group's carrier staff is hidden but its second
    // staff sounds: the brace remains, reduced to that one staff. The second
    // group is entirely hidden: no second brace.
    let kept = brace_boxes(&page, 1);
    assert_eq!(kept.len(), 1, "the surviving group keeps its brace");
    let system = &engraver.systems()[1];
    let staff_top = system.y + system.staff_offsets[0];
    assert!(
        (kept[0].0 - staff_top).abs() <= SP / 8,
        "the brace starts at the first visible staff of the group: {:?} vs {}",
        kept,
        staff_top
    );
    assert!(
        (kept[0].1 - (staff_top + SP * 4)).abs() <= SP / 2,
        "the brace ends at the bottom of that staff: {:?}",
        kept
    );

    // The spanning bar line follows the same visible staves: one stroke
    // across the remaining staff of the first group, none for the hidden one.
    let barlines = on_system(&page, 1)
        .into_iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(&page))
        .collect::<Vec<_>>();
    let initial = barlines
        .iter()
        .copied()
        .min_by_key(|box_| box_.0)
        .expect("the system-initial spanning bar line");
    let at_start = barlines.iter().filter(|box_| box_.0 == initial.0).count();
    assert_eq!(at_start, 1, "one spanning bar line, not one per group");
    assert!(
        (initial.3 - (staff_top + SP * 4)).abs() <= SP / 2,
        "the spanning bar line ends on the last visible staff: {initial:?}"
    );

    // Nothing is drawn from the fully hidden staves.
    assert!(
        on_system(&page, 1)
            .iter()
            .all(|item| item.source.staff() != Some(3) && item.source.staff() != Some(4)),
        "no ink from the fully hidden group"
    );
}
