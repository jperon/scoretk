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

//! Open ends of lines cut by a system break, through the engraver:
//! `System::firstNoteRestSegmentX(true)` and
//! `System::endingXForOpenEndedLines()` (`dom/system.cpp:1035-1066`).

use scoretk_core::model::{
    BarLineType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig,
    Measure, Note, NoteId, Part, Score, Segment, SegmentItem, SegmentType, Slur, Spanner,
    SpannerAnchor, SpannerNotation, SpannerType, Staff, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind};

const SP: i32 = 1024;

/// Two measures of whole notes in E major, the first ending the system. The
/// second measure optionally starts a repeat.
fn two_measures(start_repeat: bool) -> (Score, NoteId, NoteId) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("S", "S"));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);

    let first = score.add_note(Note::new(64, 18));
    let second = score.add_note(Note::new(64, 18));
    for (index, note) in [(0usize, first), (1usize, second)] {
        let start = Fraction::new(index as i64, 1);
        let mut measure = Measure::new(index, start, Fraction::new(1, 1));
        if index == 0 {
            measure.line_break = true;
            let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
            let mut key = Segment::new(SegmentType::KeySig, start, 1);
            key.set_element(track, SegmentItem::KeySig(KeySig::new(Key::E)));
            measure.add_segment(key);
        } else if start_repeat {
            measure.start_bar_line = BarLineType::StartRepeat;
        }
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    (score, first, second)
}

fn curve_start_end(list: &DisplayList, system: usize, kind: ItemKind) -> (i32, i32) {
    list.items
        .iter()
        .find_map(|item| {
            if item.kind != kind || item.source.system_index() != Some(system) {
                return None;
            }
            match item.geometry {
                Geometry::Curve(path) => Some((path.start.0, path.end.0)),
                _ => None,
            }
        })
        .expect("curve segment on the system")
}

fn bbox(
    list: &DisplayList,
    kind: ItemKind,
    system: usize,
    f: impl Fn(&(i32, i32, i32, i32)) -> bool,
) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == kind && item.source.system_index() == Some(system))
        .filter_map(|item| item.bbox(list))
        .filter(|b| f(b))
        .collect()
}

#[test]
fn a_slur_reentering_on_a_system_starts_after_the_key_signature() {
    let (mut score, first, second) = two_measures(false);
    let track = Track::from_raw(0);
    let mut spanner = Spanner::new(
        SpannerType::Slur,
        SpannerAnchor::new(Fraction::ZERO, track),
        SpannerAnchor::new(Fraction::new(1, 1), track),
    );
    spanner.notation = Some(SpannerNotation::Slur(Slur {
        placement: None,
        visible: true,
    }));
    score.add_spanner(spanner);
    let _ = (first, second);
    let list = Engraver::from_score(&score).expect("engrave").page(0);

    // The slur entering the second system starts after the widest visible
    // key signature of E major plus `headerToLineStartDistance`.
    let key_right = bbox(&list, ItemKind::Accidental, 1, |_| true)
        .iter()
        .map(|b| b.2)
        .max()
        .expect("key signature accidentals on the second system");
    let (start, _) = curve_start_end(&list, 1, ItemKind::Slur);
    assert!(
        (start - (key_right + SP)).abs() <= 4,
        "slur start {start} vs key right {key_right} + 1 sp"
    );

    // On the first system the slur stops before the last bar line by
    // `lineEndToBarlineDistance` (0.25 sp).
    let bar_left = bbox(&list, ItemKind::BarLine, 0, |_| true)
        .iter()
        .map(|b| b.0)
        .max()
        .expect("bar line on the first system");
    let (_, end) = curve_start_end(&list, 0, ItemKind::Slur);
    assert!(
        (end - (bar_left - SP / 4)).abs() <= 4,
        "slur end {end} vs bar left {bar_left} - 0.25 sp"
    );
}

#[test]
fn a_tie_reentering_after_a_repeat_starts_after_the_repeat_bar_line() {
    let (mut score, first, second) = two_measures(true);
    score.notes[first.index()].tie_forward = Some(second);
    score.notes[first.index()].tie_forward_visible = true;
    score.notes[second.index()].tie_back = Some(first);
    let list = Engraver::from_score(&score).expect("engrave").page(0);

    let first_note = bbox(&list, ItemKind::Notehead, 1, |_| true)
        .iter()
        .map(|b| b.0)
        .min()
        .expect("first note on the second system");
    // Repeat ink (thick stroke, thin stroke, dots) stands left of the note;
    // its rightmost bbox edge is the bar line's right edge.
    let repeat_right = bbox(&list, ItemKind::BarLine, 1, |b| b.2 < first_note)
        .iter()
        .map(|b| b.2)
        .max()
        .expect("start repeat bar line");
    let (start, _) = curve_start_end(&list, 1, ItemKind::Tie);
    assert!(
        (start - (repeat_right + SP / 4)).abs() <= 4,
        "tie start {start} vs repeat right {repeat_right} + 0.25 sp"
    );
}
