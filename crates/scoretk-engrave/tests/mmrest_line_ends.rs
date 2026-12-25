// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/spanner.cpp` (`Spanner::endSegment`), de
// `engraving/dom/utils.cpp` (`Score::tick2segment`), de
// `engraving/dom/hairpin.cpp` (`Hairpin::linePos`), de
// `engraving/dom/pedal.cpp` (`Pedal::linePos`), de
// `engraving/dom/trill.cpp` (`Trill::trillLinePos`) et de
// `engraving/dom/ottava.cpp` (`Ottava::linePos`) de MuseScore Studio 4.7.4,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! End of hairpins, pedals, trills and ottavas on a folded multi-measure
//! rest: music `N N R R R R R N N`, the five rests folded into one atom.
//! An end inside the folded rest anchors on the bar line of the preceding
//! atom (the folded rest for trill at its end tick), a hairpin at the folded
//! rest end anchors on the following chord/rest, and an ottava whose last
//! covered chord/rest is the folded rest draws its text alone.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Hairpin, HairpinType,
    HookType, Measure, Note, OttavaType, Part, PedalInfo, Score, Segment, SegmentItem, SegmentType,
    Spanner, SpannerAnchor, SpannerType, Staff, StyleSettings, Track,
};
use scoretk_engrave::atoms::MeasureAtom;
use scoretk_engrave::lines::{LineAtom, LineKind};
use scoretk_engrave::style::SP;
use scoretk_engrave::{atoms, DisplayList, Engraver, Geometry, ItemKind, PageSpec};

const TRACK: Track = Track::from_raw(0);

fn note_measure(score: &mut Score, index: usize) -> Measure {
    let start = Fraction::from_integer(index as i64);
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

fn rest_measure(index: usize) -> Measure {
    let start = Fraction::from_integer(index as i64);
    let mut measure = Measure::new(index, start, Fraction::ONE);
    let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
    segment.set_element(
        TRACK,
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    measure
}

/// `N N R R R R R N N` with source measures 2..=6 folded into one rest.
fn partition(break_before_silence: bool, break_after_fold: bool) -> Score {
    let mut score = Score::new();
    score.engraving.style = StyleSettings::for_version(4);
    score.engraving.style.create_multi_measure_rests = true;
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..9 {
        let mut measure = if matches!(index, 0 | 1 | 7 | 8) {
            note_measure(&mut score, index)
        } else {
            rest_measure(index)
        };
        if index == 2 {
            measure.multi_measure_rest = Some(5);
        }
        if break_before_silence && index == 1 {
            measure.line_break = true;
        }
        if break_after_fold && index == 6 {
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
            info.begin_hook = HookType::Hook90;
            info.end_hook = HookType::Hook90;
            spanner.pedal = Some(info);
        }
        SpannerType::Trill => {}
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
    spanner(score, SpannerType::Trill, start, end);
}

fn line(atom: &MeasureAtom, want: fn(&LineKind) -> bool) -> &LineAtom {
    atom.lines
        .iter()
        .find(|line| want(&line.kind))
        .expect("line kind attached")
}

fn is_pedal(kind: &LineKind) -> bool {
    matches!(kind, LineKind::Pedal(_))
}

fn is_ottava(kind: &LineKind) -> bool {
    matches!(kind, LineKind::Ottava(_))
}

fn is_trill(kind: &LineKind) -> bool {
    matches!(kind, LineKind::Trill(_))
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn systems_with(list: &DisplayList, kind: ItemKind) -> std::collections::BTreeSet<usize> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.source.system_index())
        .collect()
}

fn ottava_beams(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Ottava)
        .filter(|item| matches!(item.geometry, Geometry::Beam { .. }))
        .count()
}

fn ottava_hooks(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Ottava)
        .filter(|item| matches!(item.geometry, Geometry::Rect { .. }))
        .count()
}

fn ottava_texts(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Ottava)
        .filter(|item| matches!(item.geometry, Geometry::Glyph { .. }))
        .count()
}

#[test]
fn an_end_inside_the_folded_rest_anchors_on_the_previous_bar_line() {
    // End tick 4 lies strictly inside the folded rest 2..=6; the previous
    // displayed atom is measure 1.
    let mut score = partition(false, false);
    with_all_lines(&mut score, 0, 4);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(atoms.len(), 5, "measures 2..=6 fold into one atom");
    assert_eq!(atoms[2].ordinal, 2);
    assert_eq!(atoms[2].mm_rest_count, 5);
    let hairpin = &atoms[0].hairpins[0];
    assert_eq!((hairpin.end.measure, hairpin.end.segment), (1, None));
    let pedal = line(&atoms[0], is_pedal);
    assert_eq!((pedal.end.measure, pedal.end.segment), (1, None));
    let trill = line(&atoms[0], is_trill);
    assert_eq!((trill.end.measure, trill.end.segment), (1, None));
    let ottava = line(&atoms[0], is_ottava);
    assert!(ottava.text_only, "ottava keeps its text alone");
    let list = page(&score);
    assert_eq!(ottava_beams(&list), 0, "no ottava line");
    assert_eq!(ottava_hooks(&list), 0, "no ottava hook");
    assert_eq!(ottava_texts(&list), 1, "the ottava text is drawn");
}

#[test]
fn a_hairpin_at_the_folded_rest_end_anchors_on_the_following_chord_rest() {
    // End tick 7 is the folded rest's end tick; the following displayed atom
    // is measure 7, whose first chord/rest segment is segment 0.
    let mut score = partition(false, false);
    with_all_lines(&mut score, 0, 7);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    let hairpin = &atoms[0].hairpins[0];
    assert_eq!(
        (hairpin.end.measure, hairpin.end.segment),
        (7, Some(0)),
        "hairpin end on the following chord/rest"
    );
    let pedal = line(&atoms[0], is_pedal);
    assert_eq!(
        (pedal.end.measure, pedal.end.segment),
        (1, None),
        "pedal end on the bar line preceding the folded rest"
    );
    let trill = line(&atoms[0], is_trill);
    assert_eq!(
        (trill.end.measure, trill.end.segment),
        (2, None),
        "trill end on the folded rest's own bar line"
    );
    let ottava = line(&atoms[0], is_ottava);
    assert!(ottava.text_only, "ottava keeps its text alone");
    let list = page(&score);
    assert_eq!(ottava_beams(&list), 0, "no ottava line");
    assert_eq!(ottava_hooks(&list), 0, "no ottava hook");
    assert_eq!(ottava_texts(&list), 1, "the ottava text is drawn");
}

#[test]
fn note_end_and_after_controls_are_unchanged() {
    // End tick 2 is the end of measure 1; end tick 8 is one measure further,
    // the end of measure 7. Both are ordinary displayed boundaries.
    let mut score = partition(false, false);
    with_all_lines(&mut score, 0, 2);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(
        (
            atoms[0].hairpins[0].end.measure,
            atoms[0].hairpins[0].end.segment
        ),
        (1, None)
    );
    assert_eq!(
        (
            line(&atoms[0], is_pedal).end.measure,
            line(&atoms[0], is_pedal).end.segment
        ),
        (1, None)
    );
    assert_eq!(
        (
            line(&atoms[0], is_trill).end.measure,
            line(&atoms[0], is_trill).end.segment
        ),
        (1, None)
    );
    let ottava = line(&atoms[0], is_ottava);
    assert!(!ottava.text_only, "ottava keeps its line");
    let list = page(&score);
    assert!(ottava_beams(&list) > 0, "ottava line drawn");
    assert!(ottava_hooks(&list) > 0, "ottava hook drawn");

    let mut score = partition(false, false);
    with_all_lines(&mut score, 0, 8);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    assert_eq!(
        (
            atoms[0].hairpins[0].end.measure,
            atoms[0].hairpins[0].end.segment
        ),
        (7, None)
    );
    assert_eq!(
        (
            line(&atoms[0], is_pedal).end.measure,
            line(&atoms[0], is_pedal).end.segment
        ),
        (7, None)
    );
    assert_eq!(
        (
            line(&atoms[0], is_trill).end.measure,
            line(&atoms[0], is_trill).end.segment
        ),
        (7, None)
    );
    assert!(!line(&atoms[0], is_ottava).text_only);
}

#[test]
fn a_line_starting_inside_the_folded_rest_keeps_its_previous_end() {
    // Start tick 3 and end tick 5 are both inside the folded rest, as in the
    // `fromMM` witnesses: the resolved end must not precede the start.
    let mut score = partition(false, false);
    with_all_lines(&mut score, 3, 5);
    let all = atoms::compute(&score);
    let atoms = &all[0];
    let hairpin = &atoms[2].hairpins[0];
    assert_eq!(hairpin.start.measure, 2);
    assert_eq!(hairpin.end.measure, 2, "end stays on the folded rest");
    assert_eq!(line(&atoms[2], is_pedal).end.measure, 2);
    assert_eq!(line(&atoms[2], is_trill).end.measure, 2);
    assert!(line(&atoms[2], is_ottava).text_only);
    let list = page(&score);
    assert!(list.items.iter().any(|item| item.kind == ItemKind::Hairpin));
}

#[test]
fn a_break_before_the_silence_ends_the_lines_on_the_previous_system() {
    // Forced line break after measure 1: measures 0..=1 are on system 0, the
    // folded rest and measures 7..=8 on system 1. A line ending inside the
    // folded rest must stop on the previous system, with nothing on the next
    // one; the ottava keeps only its text on the next system.
    let mut score = partition(true, false);
    with_all_lines(&mut score, 0, 4);
    let list = page(&score);
    for kind in [ItemKind::Hairpin, ItemKind::Pedal, ItemKind::Trill] {
        let systems = systems_with(&list, kind);
        assert_eq!(
            systems,
            [0].into_iter().collect(),
            "{kind:?} must end on the previous system: {systems:?}"
        );
    }
    let ottava_next: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Ottava && item.source.system_index() == Some(1))
        .collect();
    assert!(
        !ottava_next.is_empty(),
        "ottava continuation text on system 1"
    );
    assert!(
        ottava_next
            .iter()
            .all(|item| matches!(item.geometry, Geometry::Glyph { .. })),
        "only the ottava text is drawn on the next system"
    );
}

#[test]
fn a_hairpin_at_the_folded_end_before_a_system_break_stays_on_the_folded_system() {
    // Forced line break after the folded rest: MuseScore 4.7.4 draws a single
    // one-spatium wedge on the system of the folded rest and nothing on the
    // next system (measured with `mscore`).
    let mut score = partition(false, true);
    with_all_lines(&mut score, 0, 7);
    let list = page(&score);
    let hairpins: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Hairpin)
        .collect();
    assert!(!hairpins.is_empty());
    assert!(
        hairpins
            .iter()
            .all(|item| item.source.system_index() == Some(0)),
        "no hairpin on the following system"
    );
    let (mut left, mut right) = (i32::MAX, i32::MIN);
    for item in hairpins {
        if let Some((x0, _, x1, _)) = item.bbox(&list) {
            left = left.min(x0);
            right = right.max(x1);
        }
    }
    assert!(
        (right - left - SP).abs() <= SP / 20,
        "one-spatium wedge: {left}..{right}"
    );
}
