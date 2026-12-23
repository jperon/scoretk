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

//! Runtime part exclusion and measure ranges for cantus' `engrave` options.
//!
//! Excluding a part is the engraving equivalent of removing its `<part>` from
//! MusicXML: the staves of `Part::show() == false` are not part of a `System`
//! (`crates/scoretk-core/src/model/score.rs::staff_shown`, port of
//! `engraving/dom/staff.cpp:1420-1423`), so neither their height nor their
//! bracket/name indent is reserved. A measure range keeps the source measure
//! numbers and note identities: `MeasureAtom::ordinal` is the index in the
//! **full** `Score::measures`, which is the anchoring key of `timeline`.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StaffBracket, TimeSig, Track,
};
use scoretk_engrave::{AtomKind, EngraveOptions, Engraver, ItemKind, MeasureRange};

fn note(score: &mut Score, measure: &mut Measure, staff: usize, pitch: u8) {
    let id = score.add_note(Note::new(pitch, 14));
    let mut chord = Chord::default();
    chord.notes.push(id);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::new(score.staves[staff].id, 0),
        SegmentItem::ChordRest(rest),
    );
    measure.add_segment(segment);
}

fn header(measure: &mut Measure, staff: usize, clef: ClefType, key: Key, time: (i32, i32)) {
    let track = Track::new(score_staff_id(staff), 0);
    let mut seg = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    seg.set_element(track, SegmentItem::Clef(Clef::new(clef)));
    measure.add_segment(seg);
    let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    seg.set_element(track, SegmentItem::KeySig(KeySig::new(key)));
    measure.add_segment(seg);
    let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    seg.set_element(track, SegmentItem::TimeSig(TimeSig::new(time.0, time.1)));
    measure.add_segment(seg);
}

// The staff ids of the test scores are the raw indices 0, 1, 2.
fn score_staff_id(staff: usize) -> scoretk_core::model::StaffId {
    scoretk_core::model::StaffId::from_raw(staff as u32)
}

fn three_parts() -> Score {
    let mut score = Score::new();
    for index in 0..3 {
        let part = score.add_part(Part::new(format!("Part {index}"), format!("P{index}.")));
        let staff = score.add_staff_with(part, Staff::new(part));
        if index == 0 {
            score.staves[staff.index()].brackets.push(StaffBracket {
                kind: 1,
                span: 3,
                visible: true,
            });
        }
    }
    for number in 0..2 {
        let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
        header(&mut measure, 0, ClefType::G, Key::C, (4, 4));
        for staff in 0..3 {
            note(&mut score, &mut measure, staff, 67 + staff as u8);
        }
        score.add_measure(measure);
    }
    score
}

#[test]
fn excluding_the_middle_part_engraves_only_the_other_two_staves() {
    let score = three_parts();
    let plain = Engraver::from_score(&score).unwrap();
    let options = EngraveOptions {
        exclude_parts: vec![1],
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).unwrap();

    assert_eq!(plain.staffs().len(), 3);
    assert_eq!(engraver.staffs().len(), 2, "the hidden part has no staff");
    assert_eq!(
        engraver
            .staffs()
            .iter()
            .map(|staff| staff.index)
            .collect::<Vec<_>>(),
        vec![0, 2]
    );
    let page = engraver.page(0);
    assert_eq!(page.count(ItemKind::StaffLine), 2 * 5);
    assert_eq!(page.count(ItemKind::Notehead), 4, "2 staves × 2 measures");
    assert_eq!(
        page.count(ItemKind::Bracket),
        1,
        "the brace spans the remaining staves"
    );
    assert_eq!(
        page.count(ItemKind::InstrumentName) * 3,
        plain.page(0).count(ItemKind::InstrumentName) * 2,
        "only two instrument names are drawn"
    );
    assert!(
        page.items.iter().all(|item| item.source.part() != Some(1)),
        "no ink from the excluded part"
    );
    let ids: Vec<String> = page
        .items
        .iter()
        .filter_map(|item| item.source.xml_id(&page.sources))
        .collect();
    assert!(
        ids.iter().all(|id| !id.contains("-s1-")),
        "no note id from the excluded staff: {ids:?}"
    );
    // The model is not mutated: changing the exclusion is a pure relayout.
    assert!(score.staves[1].visible);
    assert!(score.parts[1].visible);
}

#[test]
fn relayout_can_exclude_another_part_without_reloading() {
    let score = three_parts();
    let first = EngraveOptions {
        exclude_parts: vec![1],
        ..EngraveOptions::default()
    };
    let mut engraver = Engraver::owned(score, &first).unwrap();
    assert_eq!(engraver.staffs().len(), 2);
    engraver
        .relayout(&EngraveOptions {
            exclude_parts: vec![0],
            ..EngraveOptions::default()
        })
        .unwrap();
    assert_eq!(
        engraver
            .staffs()
            .iter()
            .map(|staff| staff.index)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
}

/// Four measures; the clef, key and time signature change in measure 1 and
/// are never repeated afterwards, as in a MuseScore score carrying headers on
/// the first measure and changes on the second one only.
fn changing_headers() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for number in 0..4 {
        let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
        match number {
            0 => header(&mut measure, 0, ClefType::G, Key::C, (4, 4)),
            1 => {
                let track = Track::from_raw(0);
                let mut seg = Segment::new(SegmentType::Clef, Fraction::ZERO, 1);
                seg.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
                measure.add_segment(seg);
                let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
                seg.set_element(track, SegmentItem::KeySig(KeySig::new(Key::D)));
                measure.add_segment(seg);
                let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
                seg.set_element(track, SegmentItem::TimeSig(TimeSig::new(3, 4)));
                measure.add_segment(seg);
            }
            _ => {}
        }
        note(&mut score, &mut measure, 0, 60 + number as u8);
        score.add_measure(measure);
    }
    score
}

#[test]
fn a_measure_range_keeps_the_source_headers_numbers_and_note_ids() {
    let score = changing_headers();
    let options = EngraveOptions {
        measure_range: Some(MeasureRange { start: 2, end: 4 }),
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).unwrap();
    let atoms = engraver.atoms(0);
    assert_eq!(atoms.len(), 2, "only measures 2 and 3 are engraved");
    assert_eq!(atoms[0].number, 2, "displayed numbering is the source one");
    assert_eq!(atoms[1].number, 3);
    assert_eq!(atoms[0].ordinal, 2, "ids still refer to the full score");
    assert_eq!(
        atoms[0].clef,
        ClefType::F,
        "clef in force at the range start"
    );
    assert_eq!(atoms[0].key_fifths, 2, "key in force at the range start");
    assert!(atoms[0].events.iter().any(|event| matches!(
        event.kind,
        AtomKind::KeySig {
            fifths: 2,
            prev_fifths: 2,
            ..
        }
    )));
    assert!(atoms[0].events.iter().any(|event| matches!(
        event.kind,
        AtomKind::TimeSig {
            numerator: 3,
            denominator: 4,
            ..
        }
    )));

    let page = engraver.page(0);
    assert_eq!(page.count(ItemKind::Notehead), 2);
    assert!(
        page.items.iter().any(|item| item.kind == ItemKind::Clef),
        "the inherited clef is drawn at the first engraved measure"
    );
    assert_eq!(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::Accidental)
            .count(),
        2,
        "the two sharps of the inherited key are drawn"
    );
    assert!(
        page.items.iter().any(|item| item.kind == ItemKind::TimeSig),
        "the inherited time signature is drawn"
    );
    assert!(
        page.items
            .iter()
            .all(|item| item.source.measure_ordinal() != Some(0)
                && item.source.measure_ordinal() != Some(1)),
        "no item comes from the measures before the range"
    );
    assert!(
        page.items
            .iter()
            .any(|item| item.source.xml_id(&page.sources).as_deref() == Some("m2-s0-v0-c0-n0")),
        "the note id is the one of the full score"
    );
}

#[test]
fn a_range_defaults_to_the_whole_score() {
    let score = changing_headers();
    let all = Engraver::from_score(&score).unwrap();
    let options = EngraveOptions {
        measure_range: Some(MeasureRange { start: 0, end: 4 }),
        ..EngraveOptions::default()
    };
    let explicit = Engraver::from_score_with_options(&score, &options).unwrap();
    assert_eq!(explicit.atoms(0), all.atoms(0));
}
