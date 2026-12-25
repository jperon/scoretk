// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `HorizontalSpacing::spaceAgainstPreviousSegments` and
// `moveRightAlignedSegments` (`engraving/rendering/score/horizontalspacing.cpp:
// 345-412, 634-678`) and of the padding table
// (`engraving/rendering/paddingtable.cpp:60-125`) of MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! A right-aligned clef at the end of a measure:
//! `HorizontalSpacing::spaceAgainstPreviousSegments` (`horizontalspacing.cpp:
//! 345-412`) and `moveRightAlignedSegments` (`:634-678`). The clef sits
//! `clefBarlineDistance` (scaled by the average magnitude, 0.45 sp for a small
//! clef and a bar line) before the bar line (`paddingtable.cpp:123`), is bounded
//! by its own staff's previous shapes only, and reserves no room of its own.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{AtomKind, DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

fn boxes(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= 4,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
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

fn rest_item() -> SegmentItem {
    SegmentItem::ChordRest(ChordRest::rest(Duration::whole()))
}

fn note_item(score: &mut Score, pitch: u8, tpc: i8, duration: Duration) -> SegmentItem {
    let mut chord = Chord::default();
    chord.notes.push(score.add_note(Note::new(pitch, tpc)));
    let mut cr = ChordRest::chord(duration);
    cr.kind = ChordRestKind::Chord(chord);
    SegmentItem::ChordRest(cr)
}

fn add_rest(score: &mut Score, measure: usize, tick: Fraction, track: Track) {
    add_segment(
        &mut score.measures[measure],
        SegmentType::ChordRest,
        tick,
        track,
        rest_item(),
    );
}

fn add_note(
    score: &mut Score,
    measure: usize,
    tick: Fraction,
    track: Track,
    pitch: u8,
    tpc: i8,
    duration: Duration,
) {
    let item = note_item(score, pitch, tpc, duration);
    add_segment(
        &mut score.measures[measure],
        SegmentType::ChordRest,
        tick,
        track,
        item,
    );
}

/// Two 4/4 measures, `staves` staves, with a header clef on every staff.
fn score_with_two_measures(staves: usize) -> Score {
    let mut score = Score::new();
    score.engraving.style.last_system_fill_limit = 1.0;
    let part = score.add_part(Part::new("Piano", "Pno."));
    for _ in 0..staves {
        score.add_staff_with(part, Staff::new(part));
    }
    for index in 0..2usize {
        let start = Fraction::from_integer(index as i64);
        score.add_measure(Measure::new(index, start, Fraction::ONE));
    }
    for staff in 0..staves {
        let track = Track::from_raw((staff * 4) as u32);
        let clef = if staff == 0 { ClefType::G } else { ClefType::F };
        add_segment(
            &mut score.measures[0],
            SegmentType::HeaderClef,
            Fraction::ZERO,
            track,
            SegmentItem::Clef(Clef::new(clef)),
        );
    }
    score
}

fn end_clef(score: &mut Score, measure: usize, track: Track, clef: Clef, tick: Fraction) {
    add_segment(
        &mut score.measures[measure],
        SegmentType::Clef,
        tick,
        track,
        SegmentItem::Clef(clef),
    );
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engraving").page(0)
}

fn clef_boxes(page: &DisplayList) -> Vec<Box4> {
    let mut clefs = boxes(page, ItemKind::Clef);
    clefs.sort_by_key(|b| b.0);
    clefs
}

fn bar_boxes(page: &DisplayList) -> Vec<Box4> {
    let mut bars = boxes(page, ItemKind::BarLine);
    bars.sort_by_key(|b| b.0);
    bars
}

/// The first bar line to the right of `clef` (the measure end it precedes).
fn bar_after(bars: &[Box4], clef: Box4) -> Box4 {
    *bars
        .iter()
        .filter(|bar| bar.0 >= clef.2)
        .min_by_key(|bar| bar.0)
        .expect("bar line after the clef")
}

const SMALL_CLEF_BARLINE: i32 = SP / 2 * 9 / 10;

#[test]
fn a_single_staff_end_clef_sits_clef_barline_distance_before_the_bar() {
    // Small clef mag 0.8 (`smallClefMag`, `styledef.cpp:478`) and bar line
    // mag 1.0: CLEF -> BAR_LINE = clefBarlineDistance 0.5 sp scaled by
    // `(0.8 + 1.0) / 2 = 0.9` (`paddingtable.cpp:123`,
    // `horizontalspacing.cpp:1438-1460`), so 0.45 sp.
    let mut score = score_with_two_measures(1);
    let track = Track::from_raw(0);
    add_note(
        &mut score,
        0,
        Fraction::ZERO,
        track,
        72,
        14,
        Duration::whole(),
    );
    add_rest(&mut score, 1, Fraction::ONE, track);
    end_clef(&mut score, 0, track, Clef::new(ClefType::F), Fraction::ONE);
    let page = page(&score);
    let clefs = clef_boxes(&page);
    let clef = *clefs.last().expect("end clef");
    let bar = bar_after(&bar_boxes(&page), clef);
    near(
        bar.0 - clef.2,
        SMALL_CLEF_BARLINE,
        "clef right edge to bar line",
    );
}

#[test]
fn a_second_staff_clef_overhangs_the_other_staff_note_without_widening() {
    // Only the clef's own staff bounds it (each staff shape is compared with
    // the clef shape on the same staff, `horizontalspacing.cpp:1229-1239`);
    // the other staff reaches the bar line on its own, and the clef reserves
    // no room of its own (`moveRightAlignedSegments`, `:634-678`, with the
    // preceding chord width offset `prevCRSeg->addWidthOffset`).
    let build = |with_clef: bool| {
        let mut score = score_with_two_measures(2);
        let top = Track::from_raw(0);
        let bottom = Track::from_raw(4);
        // Top staff: only an early rest, far from the bar line.
        add_rest(&mut score, 0, Fraction::ZERO, top);
        // Bottom staff: four quarter notes reaching the bar line.
        for index in 0..4i64 {
            add_note(
                &mut score,
                0,
                Fraction::new(index, 4),
                bottom,
                60,
                14,
                Duration::quarter(),
            );
        }
        add_rest(&mut score, 1, Fraction::ONE, top);
        add_rest(&mut score, 1, Fraction::ONE, bottom);
        if with_clef {
            end_clef(&mut score, 0, top, Clef::new(ClefType::F), Fraction::ONE);
        }
        score
    };
    let score = build(true);
    let without = build(false);
    let with_page = page(&score);
    let without_page = page(&without);
    // Same bar lines everywhere: the clef adds no width to the measure.
    assert_eq!(bar_boxes(&with_page), bar_boxes(&without_page));
    let clefs = clef_boxes(&with_page);
    let clef = *clefs.last().expect("end clef");
    let notes = boxes(&with_page, ItemKind::Notehead);
    let last = notes.iter().max_by_key(|b| b.2).expect("bottom note");
    assert!(
        clef.0 < last.2,
        "the top-staff clef must overhang the bottom staff's last note: \
         clef left {} vs note right {}",
        clef.0,
        last.2
    );
    let bars = bar_boxes(&with_page);
    let bar = bar_after(&bars, clef);
    near(bar.0 - clef.2, SMALL_CLEF_BARLINE, "end clef to bar line");
}

#[test]
fn a_hidden_end_clef_leaves_the_same_width_as_without_any_clef() {
    // `setClefSegVisibility` (`measurelayout.cpp:1751-1809`) hides the
    // courtesy clef at the end of a system when it refuses its courtesy;
    // with the right-aligned placement it had already reserved no room, so
    // removing it leaves the measure width unchanged.
    let build = |with_clef: bool| {
        let mut score = score_with_two_measures(1);
        let track = Track::from_raw(0);
        add_note(
            &mut score,
            0,
            Fraction::ZERO,
            track,
            72,
            14,
            Duration::whole(),
        );
        add_rest(&mut score, 1, Fraction::ONE, track);
        score.measures[0].line_break = true;
        if with_clef {
            let mut clef = Clef::new(ClefType::F);
            clef.show_courtesy = false;
            end_clef(&mut score, 0, track, clef, Fraction::ONE);
        }
        score
    };
    let score = build(true);
    let without = build(false);
    let ew = Engraver::from_score(&score).unwrap();
    let ewo = Engraver::from_score(&without).unwrap();
    assert_eq!(ew.atoms(0)[0].width, ewo.atoms(0)[0].width);
    assert!(
        ew.atoms(0)[0]
            .events
            .iter()
            .all(|event| !matches!(event.kind, AtomKind::Clef { small: true, .. })),
        "the courtesy clef must be hidden at the system end"
    );
}

#[test]
fn an_end_clef_before_a_courtesy_key_clears_the_bar_line() {
    // The courtesy key (`KeySigAnnounce` after the end bar line on a system
    // end, `measurelayout.cpp:1937-2039, 2790`) follows the clef. The bar
    // line keeps CLEF -> BAR_LINE = 0.45 sp before it; the key signature is
    // drawn after the bar line (`keysigLeftMargin` 0.5 sp).
    let mut score = score_with_two_measures(1);
    let track = Track::from_raw(0);
    add_note(
        &mut score,
        0,
        Fraction::ZERO,
        track,
        72,
        14,
        Duration::whole(),
    );
    // Next measure changes to G major: `courtesy::prepare` records a key
    // trailer for measure 0, kept because it ends the system.
    add_segment(
        &mut score.measures[1],
        SegmentType::KeySig,
        Fraction::ONE,
        track,
        SegmentItem::KeySig(KeySig::new(Key::G)),
    );
    add_rest(&mut score, 1, Fraction::ONE, track);
    score.measures[0].line_break = true;
    end_clef(&mut score, 0, track, Clef::new(ClefType::F), Fraction::ONE);
    let engraver = Engraver::from_score(&score).expect("engraving");
    let atoms = engraver.atoms(0);
    assert!(
        atoms[0]
            .trailer
            .is_some_and(|trailer| trailer.key.is_some()),
        "the courtesy key must be planned after the bar line"
    );
    let page = engraver.page(0);
    let clefs = clef_boxes(&page);
    let clef = *clefs.last().expect("end clef");
    let bars = bar_boxes(&page);
    let bar = bar_after(&bars, clef);
    near(bar.0 - clef.2, SMALL_CLEF_BARLINE, "clef before bar line");
    // The key signature of the trailer stands after the bar line's left edge.
    let key_boxes: Vec<Box4> = boxes(&page, ItemKind::Accidental)
        .into_iter()
        .filter(|b| b.0 > clef.2)
        .collect();
    assert!(
        !key_boxes.is_empty(),
        "the courtesy key signature must be drawn after the bar line"
    );
    let key = key_boxes.iter().min_by_key(|b| b.0).expect("key");
    assert!(
        key.0 >= bar.2 - 2,
        "the courtesy key must follow the bar line: key left {} bar right {}",
        key.0,
        bar.2
    );
}

#[test]
fn an_end_key_signature_before_the_clef_bounds_it() {
    // Segment order at the end tick is `KeySig` before `Clef`
    // (`dom/segment.h:41-77`). `spaceAgainstPreviousSegments` uses the key
    // shape as a preceding shape: KEYSIG -> CLEF = 1.0 sp scaled by
    // `(1.0 + 0.8) / 2 = 0.9` -> 0.9 sp, and the clef glyph hangs to the
    // left of its right edge, so the bar line moves right to leave the key
    // signature and the clef.
    let mut score = score_with_two_measures(1);
    let track = Track::from_raw(0);
    add_note(
        &mut score,
        0,
        Fraction::ZERO,
        track,
        72,
        14,
        Duration::whole(),
    );
    add_segment(
        &mut score.measures[0],
        SegmentType::KeySig,
        Fraction::ONE,
        track,
        SegmentItem::KeySig(KeySig::new(Key::G)),
    );
    add_rest(&mut score, 1, Fraction::ONE, track);
    end_clef(&mut score, 0, track, Clef::new(ClefType::F), Fraction::ONE);
    let page = page(&score);
    let clefs = clef_boxes(&page);
    let clef = *clefs.last().expect("end clef");
    let bars = bar_boxes(&page);
    let bar = bar_after(&bars, clef);
    // The clef's left edge clears the key signature glyph's right edge by
    // the KEYSIG -> CLEF padding (0.9 sp); the key signature is an accidental
    // glyph before the clef.
    let key = boxes(&page, ItemKind::Accidental)
        .into_iter()
        .filter(|b| b.2 <= clef.0 + 2)
        .max_by_key(|b| b.2)
        .expect("end key signature");

    near(clef.0 - key.2, SP * 9 / 10, "KEYSIG -> CLEF padding");
    near(bar.0 - clef.2, SMALL_CLEF_BARLINE, "clef to bar line");
}
