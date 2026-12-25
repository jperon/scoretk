// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/spanner.cpp` (`Spanner::startSegment`,
// `Spanner::endSegment`), de `engraving/dom/line.cpp` (`SLine::linePos`), de
// `engraving/dom/score.cpp` (`Score::findChordRestEndingBeforeTickInStaff`) et
// de `engraving/dom/utils.cpp` (`Score::tick2segmentMM`) de MuseScore Studio
// 4.7.4, Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust)
// en 2026.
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

//! Spanners anchored inside a folded multi-measure rest: one measure of notes,
//! four empty measures folded into one atom, one measure of notes. Hairpins,
//! pedals and ottavas starting, ending or crossing the fold must attach to the
//! folded atom and resolve to its segment, and a system break after the fold
//! must split them like MuseScore (`dom/spanner.cpp:1062-1130`,
//! `dom/line.cpp:908-940`, `dom/utils.cpp:101-171`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Hairpin, HairpinType,
    HookType, Measure, Note, OttavaType, Part, PedalInfo, Score, Segment, SegmentItem, SegmentType,
    Spanner, SpannerAnchor, SpannerType, Staff, StyleSettings, Track,
};
use scoretk_engrave::{atoms, DisplayList, Engraver, ItemKind, PageSpec};

const TRACK: Track = Track::from_raw(0);

/// One note measure (four quarters of C5) at `index`.
fn note_measure(score: &mut Score, index: usize) -> Measure {
    let start = Fraction::new(index as i64, 1);
    let mut measure = Measure::new(index, start, Fraction::ONE);
    if index == 0 {
        let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
        clef.set_element(TRACK, SegmentItem::Clef(Clef::new(ClefType::G)));
        measure.add_segment(clef);
    }
    for beat in 0..4 {
        let note = score.add_note(Note::new(60, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(Duration::quarter());
        chord_rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, start + Fraction::new(beat, 4), 1);
        segment.set_element(TRACK, SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    measure
}

/// One empty measure: a single full-measure rest at its start tick.
fn empty_measure(index: usize) -> Measure {
    let start = Fraction::new(index as i64, 1);
    let mut measure = Measure::new(index, start, Fraction::ONE);
    let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
    segment.set_element(
        TRACK,
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    measure
}

/// Measures 0 and 5 hold notes; measures 1..=4 are empty and folded into the
/// multi-measure rest opened by measure 1. `break_after_fold` puts a line
/// break on measure 4 (the last folded source measure).
fn partition(break_after_fold: bool) -> Score {
    let mut score = Score::new();
    score.engraving.style = StyleSettings::for_version(4);
    score.engraving.style.create_multi_measure_rests = true;
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..6 {
        let mut measure = if index == 0 || index == 5 {
            note_measure(&mut score, index)
        } else {
            empty_measure(index)
        };
        if index == 1 {
            measure.multi_measure_rest = Some(4);
        }
        if break_after_fold && index == 4 {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    score
}

fn spanner(score: &mut Score, kind: SpannerType, start: i64, end: i64) {
    let mut spanner = Spanner::new(
        kind,
        SpannerAnchor::new(Fraction::from_integer(start), TRACK),
        SpannerAnchor::new(Fraction::from_integer(end), TRACK),
    );
    match &spanner.kind {
        SpannerType::Hairpin(_) => spanner.hairpin = Some(Hairpin::new()),
        SpannerType::Pedal => {
            let mut info = PedalInfo::new();
            info.begin_text = "<sym>keyboardPedalPed</sym>".to_owned();
            info.end_hook = HookType::Hook90;
            info.begin_hook = HookType::Hook90;
            spanner.pedal = Some(info);
        }
        _ => {}
    }
    score.add_spanner(spanner);
}

fn with_all_lines(score: &mut Score, start: i64, end: i64) {
    spanner(
        score,
        SpannerType::Hairpin(HairpinType::Crescendo),
        start,
        end,
    );
    spanner(score, SpannerType::Pedal, start, end);
    spanner(score, SpannerType::Ottava(OttavaType::OctaveUp), start, end);
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn count(list: &DisplayList, kind: ItemKind) -> usize {
    list.items.iter().filter(|item| item.kind == kind).count()
}

fn systems_with(list: &DisplayList, kind: ItemKind) -> std::collections::BTreeSet<usize> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.source.system_index())
        .collect()
}

/// Every line kind is drawn from its start to a positive length.
#[track_caller]
fn assert_drawn(list: &DisplayList) {
    for (kind, what) in [
        (ItemKind::Hairpin, "hairpin"),
        (ItemKind::Pedal, "pedal"),
        (ItemKind::Ottava, "ottava"),
    ] {
        assert!(count(list, kind) > 0, "{what} not drawn");
    }
}

#[test]
fn a_line_ending_inside_the_folded_rest_anchors_on_the_previous_bar_line() {
    // Measures 0..5: the 3rd empty measure is source measure 3, its end tick
    // is 4 (inside the folded rest 1..=4). The hairpin and pedal end on the
    // bar line of the preceding atom (measure 0), the ottava on the folded
    // rest; the folded atom still carries the ottava only.
    let mut score = partition(false);
    with_all_lines(&mut score, 0, 4);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(atoms.len(), 3, "measures 1..=4 fold into one atom");
    assert_eq!(atoms[1].ordinal, 1);
    assert_eq!(atoms[1].mm_rest_count, 4);
    assert_eq!(
        atoms[0].hairpins[0].end.measure, 0,
        "hairpin end anchored on the preceding bar line"
    );
    assert_eq!(
        atoms[0].lines[0].end.measure, 0,
        "pedal end anchored on the preceding bar line"
    );
    assert_eq!(
        atoms[0].lines[1].end.measure, 1,
        "ottava end anchored on the folded atom"
    );
    assert!(
        atoms[1].hairpins.is_empty(),
        "the folded atom no longer carries the hairpin"
    );
    assert_eq!(
        atoms[1].lines.len(),
        1,
        "the folded atom carries the ottava only"
    );
    assert_drawn(&page(&score));
}

#[test]
fn a_line_starting_at_the_third_empty_measure_starts_at_the_folded_rest() {
    // Start tick 3 is inside the folded rest (source measure 3), so
    // `Spanner::startSegment` (`dom/spanner.cpp:1073-1095`) forces it to the
    // MMRest tick; the line ends at measure 5's end (tick 6).
    let mut score = partition(false);
    with_all_lines(&mut score, 3, 6);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(atoms.len(), 3);
    assert!(atoms[0].hairpins.is_empty(), "not attached before the fold");
    assert!(atoms[0].lines.is_empty());
    assert_eq!(atoms[1].hairpins[0].start.measure, 1);
    assert_eq!(atoms[1].hairpins[0].start.segment, Some(0));
    assert_eq!(atoms[1].lines[0].start.measure, 1);
    assert_eq!(atoms[1].lines[1].start.measure, 1);
    assert!(!atoms[1].hairpins.is_empty());
    assert_eq!(atoms[1].lines.len(), 2);
    assert_eq!(atoms[2].hairpins.len(), 1);
    assert_eq!(atoms[2].lines.len(), 2);
    assert_drawn(&page(&score));
}

#[test]
fn lines_spanning_the_whole_fold_attach_to_every_displayed_measure() {
    let mut score = partition(false);
    with_all_lines(&mut score, 0, 6);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(atoms.len(), 3);
    for atom in atoms {
        assert_eq!(atom.hairpins.len(), 1, "hairpin on atom {}", atom.ordinal);
        assert_eq!(
            atom.lines.len(),
            2,
            "pedal and ottava on atom {}",
            atom.ordinal
        );
    }
    assert_eq!(atoms[2].hairpins[0].end.measure, 5);
    assert_drawn(&page(&score));
}

#[test]
fn a_system_break_after_the_folded_rest_splits_the_lines() {
    let mut score = partition(true);
    with_all_lines(&mut score, 0, 6);
    let all = atoms::compute(&score);
    assert!(
        all[0][1].line_break,
        "the fold keeps its last measure's break"
    );
    let list = page(&score);
    assert_drawn(&list);
    for kind in [ItemKind::Hairpin, ItemKind::Pedal, ItemKind::Ottava] {
        let systems = systems_with(&list, kind);
        assert!(
            systems.len() >= 2,
            "{kind:?} must have a segment on both systems: {systems:?}"
        );
    }
    // The continuation on the second system belongs to measure 5, the atom
    // holding the final notes.
    let continuation = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Hairpin && item.source.measure_ordinal() == Some(5));
    assert!(continuation.is_some(), "hairpin continuation on measure 5");
}
