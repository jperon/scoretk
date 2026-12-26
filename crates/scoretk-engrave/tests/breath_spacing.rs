// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `HorizontalSpacing::spaceAgainstPreviousSegments` and
// `moveRightAlignedSegments` (`engraving/rendering/score/horizontalspacing.cpp:
// 345-412, 634-678`) and of the padding table (`engraving/rendering/paddingtable.cpp:
// 176-180`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore
// Limited and others, modified (rewritten in Rust) in 2026.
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

//! Right-aligned breaths: padding BREATH = 1.0 sp against every item
//! (`paddingtable.cpp:176-180`), same-voice NON_KERNING
//! (`horizontalspacing.cpp:1648-1663`), and right alignment against the
//! following note/rest/bar line (`:634-678`).

use scoretk_core::model::{
    Breath, BreathType, Chord, ChordRest, ChordRestKind, Duration, Fraction, Measure, Note, Part,
    Placement, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

const COMMA_WIDTH: i32 = 782; // `units_to_fixed(191)`
const CAESURA_WIDTH: i32 = 1507; // `units_to_fixed(368)`
const BREATH_PADDING: i32 = SP;
const EPS: i32 = 4;

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= EPS,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
}

fn single_score() -> (Score, Track) {
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    (score, Track::from_raw(0))
}

fn note_item(score: &mut Score, pitch: u8, tpc: i8) -> SegmentItem {
    let note = score.add_note(Note::new(pitch, tpc));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    SegmentItem::ChordRest(cr)
}

fn add_segment(
    measure: &mut Measure,
    kind: SegmentType,
    tick: Fraction,
    track: Track,
    item: SegmentItem,
) {
    let mut segment = Segment::new(kind, tick, 1);
    segment.set_element(track, item);
    measure.add_segment(segment);
}

fn breath_item(kind: BreathType, placement: Placement) -> SegmentItem {
    SegmentItem::Breath(Breath {
        kind,
        placement,
        pause_ms: None,
    })
}

fn boxes(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn noteheads(page: &DisplayList) -> Vec<Box4> {
    let mut heads = boxes(page, ItemKind::Notehead);
    heads.sort_by_key(|b| b.0);
    heads
}

fn breath_box(page: &DisplayList) -> Box4 {
    let breaths: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Breath)
        .filter_map(|item| item.bbox(page))
        .collect();
    assert_eq!(breaths.len(), 1, "one breath: {breaths:?}");
    breaths[0]
}

fn two_notes_with_breath(
    kind: BreathType,
    placement: Placement,
    pitch: u8,
    tpc: i8,
) -> DisplayList {
    let (mut score, track) = single_score();
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let first = note_item(&mut score, pitch, tpc);
    let second = note_item(&mut score, pitch, tpc);
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        first,
    );
    add_segment(
        &mut measure,
        SegmentType::Breath,
        Fraction::new(1, 4),
        track,
        breath_item(kind, placement),
    );
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::new(1, 4),
        track,
        second,
    );
    score.add_measure(measure);
    Engraver::from_score(&score).expect("engrave").page(0)
}

#[test]
fn a_caesura_between_two_quarters_keeps_one_space_and_its_width() {
    // NOTE -> BREATH and BREATH -> NOTE are both 1.0 sp
    // (`paddingtable.cpp:176-180`), on the same voice NON_KERNING
    // (`horizontalspacing.cpp:1624-1626, 1648-1663`).
    let page = two_notes_with_breath(BreathType::CaesuraCurved, Placement::Above, 71, 19);
    let heads = noteheads(&page);
    assert_eq!(heads.len(), 2);
    let breath = breath_box(&page);
    near(breath.0 - heads[0].2, BREATH_PADDING, "note -> breath left");
    near(
        heads[1].0 - breath.2,
        BREATH_PADDING,
        "breath right -> note",
    );
    near(
        heads[1].0 - heads[0].2,
        BREATH_PADDING + CAESURA_WIDTH + BREATH_PADDING,
        "quarter -> quarter across caesura",
    );
    near(breath.2 - breath.0, CAESURA_WIDTH, "caesura width");
}

#[test]
fn an_above_staff_comma_still_reserves_its_note_padding_without_vertical_overlap() {
    // Low notes do not intersect the comma above the staff; the same-voice
    // NON_KERNING branch (`horizontalspacing.cpp:1624-1626`) still adds
    // BREATH = 1.0 sp on both sides.
    let page = two_notes_with_breath(BreathType::Comma, Placement::Above, 60, 14);
    let heads = noteheads(&page);
    let breath = breath_box(&page);
    near(breath.0 - heads[0].2, BREATH_PADDING, "note -> comma left");
    near(heads[1].0 - breath.2, BREATH_PADDING, "comma right -> note");
    near(
        heads[1].0 - heads[0].2,
        BREATH_PADDING + COMMA_WIDTH + BREATH_PADDING,
        "quarter -> quarter across comma",
    );
}

#[test]
fn a_breath_before_a_rest_keeps_one_space_from_the_rest_shape() {
    // BREATH -> REST = 1.0 sp (`paddingtable.cpp:176-180`); the rest's left
    // shape edge is its segment x.
    let (mut score, track) = single_score();
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let first = note_item(&mut score, 67, 14);
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        first,
    );
    add_segment(
        &mut measure,
        SegmentType::Breath,
        Fraction::new(1, 4),
        track,
        breath_item(BreathType::Comma, Placement::Above),
    );
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::new(1, 4),
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let head = noteheads(&page)[0];
    let breath = breath_box(&page);
    let rest = boxes(&page, ItemKind::Rest)[0];
    near(breath.0 - head.2, BREATH_PADDING, "note -> breath left");
    near(
        rest.0 - breath.2,
        BREATH_PADDING,
        "breath right -> rest left",
    );
    near(
        rest.0 - head.2,
        BREATH_PADDING + COMMA_WIDTH + BREATH_PADDING,
        "note -> rest across breath",
    );
}

#[test]
fn a_breath_before_the_measure_barline_sits_one_space_from_it() {
    // A breath at the end of the measure is right-aligned against the bar
    // line with BREATH -> BAR_LINE = 1.0 sp (`paddingtable.cpp:176-180`,
    // `horizontalspacing.cpp:634-678`) and widens the measure if needed.
    //
    // Minimum measure width stretches only ChordRest springs
    // (`HorizontalSpacing::stretchMeasureToTargetWidth`,
    // `horizontalspacing.cpp:1075-1085`); the breath is then re-aligned
    // 1.0 sp before the bar line (`moveRightAlignedSegments`, `:634-678`),
    // so any stretch extra lands between the note and the breath, not
    // between the breath and the bar line. Disable the minimum width here
    // to isolate the breath-padding rule.
    let (mut score, track) = single_score();
    score.engraving.style.min_measure_width_sp = 0.0;
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let note = note_item(&mut score, 67, 14);
    add_segment(
        &mut measure,
        SegmentType::ChordRest,
        Fraction::ZERO,
        track,
        note,
    );
    add_segment(
        &mut measure,
        SegmentType::Breath,
        Fraction::new(1, 4),
        track,
        breath_item(BreathType::CaesuraCurved, Placement::Above),
    );
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let head = noteheads(&page)[0];
    let breath = breath_box(&page);
    let bar = boxes(&page, ItemKind::BarLine)
        .into_iter()
        .filter(|b| b.0 >= breath.2)
        .min_by_key(|b| b.0)
        .expect("measure bar line");
    near(breath.0 - head.2, BREATH_PADDING, "note -> breath left");
    near(bar.0 - breath.2, BREATH_PADDING, "breath right -> bar line");
    near(
        bar.0 - head.2,
        BREATH_PADDING + CAESURA_WIDTH + BREATH_PADDING,
        "note -> bar line across breath",
    );
}

#[test]
fn a_neighbour_staff_without_breath_stays_aligned_with_the_one_carrying_it() {
    // The segment grid is shared by the staves
    // (`horizontalspacing.cpp:262-327`): a breath on the first staff pushes
    // the shared following segment, so the second staff's next note aligns.
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    score.add_staff_with(part, Staff::new(part));
    let top = Track::from_raw(0);
    let bottom = Track::from_raw(4);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let mut first = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    let top_note = score.add_note(Note::new(72, 14));
    let mut chord = Chord::default();
    chord.notes.push(top_note);
    let mut top_cr = ChordRest::chord(Duration::quarter());
    top_cr.kind = ChordRestKind::Chord(chord);
    first.set_element(top, SegmentItem::ChordRest(top_cr));
    let mut bottom_chord = Chord::default();
    let bottom_note = score.add_note(Note::new(60, 14));
    bottom_chord.notes.push(bottom_note);
    let mut bottom_cr = ChordRest::chord(Duration::quarter());
    bottom_cr.kind = ChordRestKind::Chord(bottom_chord);
    first.set_element(bottom, SegmentItem::ChordRest(bottom_cr));
    measure.add_segment(first);
    let mut breath = Segment::new(SegmentType::Breath, Fraction::new(1, 4), 1);
    breath.set_element(top, breath_item(BreathType::Comma, Placement::Above));
    measure.add_segment(breath);
    let mut second = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    let mut chord2 = Chord::default();
    let note2 = score.add_note(Note::new(74, 16));
    chord2.notes.push(note2);
    let mut top_cr2 = ChordRest::chord(Duration::quarter());
    top_cr2.kind = ChordRestKind::Chord(chord2);
    second.set_element(top, SegmentItem::ChordRest(top_cr2));
    let mut bottom_chord2 = Chord::default();
    let bottom_note2 = score.add_note(Note::new(62, 14));
    bottom_chord2.notes.push(bottom_note2);
    let mut bottom_cr2 = ChordRest::chord(Duration::quarter());
    bottom_cr2.kind = ChordRestKind::Chord(bottom_chord2);
    second.set_element(bottom, SegmentItem::ChordRest(bottom_cr2));
    measure.add_segment(second);
    score.add_measure(measure);
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let heads = noteheads(&page);
    let top_second = *heads
        .iter()
        .filter(|b| b.1 < 20 * SP)
        .max_by_key(|b| b.0)
        .unwrap_or_else(|| panic!("top second note: {heads:?}"));
    let bottom_second = *heads
        .iter()
        .filter(|b| b.1 > 20 * SP)
        .max_by_key(|b| b.0)
        .expect("bottom second note");
    near(
        bottom_second.0,
        top_second.0,
        "neighbour staff aligned on following note",
    );
}
