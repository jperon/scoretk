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

//! Every `ClefType` against the `pOff` column of MuseScore 4.7.4
//! `ClefInfo::clefTable` (`engraving/dom/clef.cpp:50-91`), and the baritone
//! clef of `layout_elements.mscx` measure 7 (the first `do` of the chord,
//! pitch 48, must sit in the space just above the bottom line: 3.5 sp below
//! the top line).

use scoretk_core::model::tpc;
use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::{AtomKind, Engraver, ItemKind};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;

fn score_with_clef(clef: ClefType) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let mut header = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    header.set_element(track, SegmentItem::Clef(Clef::new(clef)));
    measure.add_segment(header);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(track, SegmentItem::KeySig(KeySig::new(Key::C)));
    measure.add_segment(key);
    let id = score.add_note(Note::new(60, tpc::C));
    let mut chord = Chord::default();
    chord.notes.push(id);
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(cr));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn engraved_line(clef: ClefType) -> i32 {
    let score = score_with_clef(clef);
    let engraver = Engraver::from_score(&score).expect("engraving");
    let event = engraver.atoms(0)[0]
        .events
        .iter()
        .find(|event| event.kind == AtomKind::Chord)
        .expect("one chord");
    event.chord.as_ref().expect("chord atom").notes[0].line
}

#[test]
fn every_clef_type_uses_the_cpp_pitch_offset() {
    // (`ClefType`, `pOff`) from `clef.cpp:50-91`; `Invalid` is absent upstream
    // and keeps the engraver's historical fallback (`G` pOff 45, E4 bottom
    // line). For a concert C4 (`diatonic` 28, `pOff` C4 = 35), the rendered
    // half-space line is `pOff - 35`.
    let table = [
        (ClefType::G, 45),
        (ClefType::G8Vb, 38),
        (ClefType::G8Va, 52),
        (ClefType::G15Mb, 31),
        (ClefType::G15Ma, 59),
        (ClefType::G1, 47),
        (ClefType::C1, 43),
        (ClefType::C2, 41),
        (ClefType::C3, 39),
        (ClefType::C4, 37),
        (ClefType::C5, 35),
        (ClefType::F, 33),
        (ClefType::F8Vb, 26),
        (ClefType::F8Va, 40),
        (ClefType::F15Mb, 19),
        (ClefType::F15Ma, 47),
        (ClefType::FBaritone, 35),
        (ClefType::FSubbass, 31),
        (ClefType::Perc, 45),
        (ClefType::Perc2, 45),
        (ClefType::Tab, 45),
        (ClefType::Tab4, 45),
        (ClefType::TabSerif, 45),
        (ClefType::Tab4Serif, 45),
        (ClefType::Invalid, 45),
    ];
    for (clef, p_off) in table {
        assert_eq!(
            engraved_line(clef),
            p_off - 35,
            "{clef:?} must use pOff {p_off}"
        );
    }
}

#[test]
fn layout_elements_measure_7_baritone_clef_puts_do_in_the_first_space() {
    let bytes = include_bytes!("../../../tests/corpus/v3/layout_elements.mscx");
    let score = read_score(&MsczContainer::from_bytes(bytes.as_slice()).expect("MSCZ container"))
        .expect("MSCX score");
    let engraver = Engraver::from_score(&score).expect("engraving");

    // Measure 7 is ordinal 6 (0-based). Its first chord begins with the do
    // (pitch 48) after the F3 (baritone) clef written at the end of measure 6.
    let measure = engraver
        .atoms(0)
        .iter()
        .find(|measure| measure.ordinal == 6)
        .expect("measure 7");
    assert_eq!(measure.clef, ClefType::FBaritone);
    let chord = measure
        .events
        .iter()
        .find(|event| event.kind == AtomKind::Chord)
        .and_then(|event| event.chord.as_ref())
        .expect("first chord of measure 7");
    let do_note = chord
        .notes
        .iter()
        .find(|note| note.spelling.1 == 48)
        .expect("do2 pitch 48 in the first chord");
    assert_eq!(do_note.line, 7, "first space above the bottom line");

    // Same geometry in the display list: highest? no, the do is the lowest
    // head of the first chord; its centre sits 7 half-spaces (3.5 sp) below
    // the staff top line.
    let page = (0..engraver.page_count())
        .find(|&page| {
            engraver
                .page_measures(page)
                .is_some_and(|(first, last, _)| first <= 7 && 7 <= last)
        })
        .expect("page holding measure 7");
    let list = engraver.page(page);
    let mut heads: Vec<_> = list
        .items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::Notehead
                && item.source.measure_ordinal() == Some(6)
                && item.source.staff() == Some(0)
        })
        .filter_map(|item| {
            item.bbox(&list)
                .map(|bbox| (bbox, item.source.system_index()))
        })
        .collect();
    let left = heads
        .iter()
        .map(|(bbox, _)| bbox.0)
        .min()
        .expect("noteheads in measure 7");
    heads.retain(|(bbox, _)| bbox.0 == left);
    let (do_box, system) = heads
        .into_iter()
        .max_by_key(|(bbox, _)| (bbox.1 + bbox.3) / 2)
        .expect("the do head");
    let centre = (do_box.1 + do_box.3) / 2;
    let system = system.expect("notehead system");
    let top = list
        .items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::StaffLine
                && item.source.system_index() == Some(system)
                && item.source.staff() == Some(0)
        })
        .filter_map(|item| item.bbox(&list))
        .map(|bbox| (bbox.1 + bbox.3) / 2)
        .min()
        .expect("top staff line");
    // The outline bbox rounds the head centre by at most one 1/1024 sp unit.
    let below = centre - top;
    assert!(
        (below - 7 * SP / 2).abs() <= 1,
        "head centre is {below}, expected 3.5 sp = {}",
        7 * SP / 2
    );
}

#[test]
fn a_clef_after_the_time_signature_on_the_first_tick_is_drawn() {
    // `read400/measurerw.cpp:360-382`: a clef that follows the key or time
    // signature of the first tick is a `Clef` segment, not the `HeaderClef`
    // one, so it is drawn after the header and the chord follows it
    // (`clef-1`, first measure of the 4.7.4 SVG).
    let mut score = score_with_clef(ClefType::G);
    let mut change = Segment::new(SegmentType::Clef, Fraction::ZERO, 1);
    change.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::F)),
    );
    let segments = &mut score.measures[0].segments;
    let at = segments.len() - 1;
    segments.insert(at, change);
    let engraver = Engraver::from_score(&score).expect("engraving");
    let events = &engraver.atoms(0)[0].events;
    let clefs: Vec<i32> = events
        .iter()
        .filter(|event| matches!(event.kind, AtomKind::Clef { .. }))
        .map(|event| event.x)
        .collect();
    let chord = events
        .iter()
        .find(|event| event.kind == AtomKind::Chord)
        .expect("one chord");
    assert_eq!(clefs.len(), 2);
    assert!(chord.x > clefs[1] + SP, "the chord clears the small clef");
}
