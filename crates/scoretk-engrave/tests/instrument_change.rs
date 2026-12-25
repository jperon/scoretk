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

//! Instrument changes: text, repeated key signatures, written pitch and
//! instrument names, plus the no-change path.

use std::fs;
use std::path::PathBuf;

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Instrument,
    InstrumentChange, Key, KeySig, Measure, Note, Part, Placement, RichText, Score, Segment,
    SegmentItem, SegmentType, Staff, StaffId, StaffText, TimeSig, Track, Transpose,
};
use scoretk_engrave::atoms::{AtomKind, DirectionKind};
use scoretk_engrave::display::{DisplayList, Geometry, ItemKind};
use scoretk_engrave::layout::text_font_em;
use scoretk_engrave::style::{SP, STAFF_TEXT_FONT_SIZE};
use scoretk_engrave::{omitted_elements, EngraveOptions, Engraver, PageSpec, StaffInfo};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn corpus(name: &str) -> Score {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/v3")
        .join(name);
    let bytes = fs::read(path).expect("corpus file");
    let container = MsczContainer::from_bytes(&bytes).expect("container");
    read_score(&container).expect("score")
}

fn staff_top(page: &DisplayList) -> i32 {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => {
                Some(y + scoretk_engrave::strokes::Strokes::default().staff_line_width / 2)
            }
            _ => None,
        })
        .min()
        .expect("staff line")
}

fn kind_text(page: &DisplayList, kind: ItemKind) -> String {
    let mut chars: Vec<(i32, char)> = page
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| match item.geometry {
            Geometry::Text { codepoint, x, .. } => {
                char::from_u32(u32::from(codepoint)).map(|character| (x, character))
            }
            _ => None,
        })
        .collect();
    chars.sort_by_key(|(x, _)| *x);
    chars.into_iter().map(|(_, character)| character).collect()
}

fn text_items(page: &DisplayList, kind: ItemKind) -> Vec<(i32, i32, i32, bool)> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| match item.geometry {
            Geometry::Text {
                x, y, size, bold, ..
            } => Some((x, y, size, bold)),
            _ => None,
        })
        .collect()
}

fn rest_measure(index: usize, start: Fraction) -> Measure {
    let mut measure = Measure::new(index, start, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, start, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let mut chord = Segment::new(SegmentType::ChordRest, start, 1);
    chord.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
    );
    measure.add_segment(chord);
    measure
}

// Point 1: an instrument change is a drawn bold text in the instrument-change
// style, not an omitted annotation.
#[test]
fn instrument_change_text_is_drawn_in_the_legacy_style() {
    let score = corpus("change.mscx");
    let spec = PageSpec::from_score(&score);
    let engraver = Engraver::new(&score, spec.clone()).expect("engrave");
    let page = engraver.page(0);
    let text = kind_text(&page, ItemKind::InstrumentChange);
    assert_eq!(text, "Instrument");
    let items = text_items(&page, ItemKind::InstrumentChange);
    assert!(!items.is_empty());
    let expected = text_font_em(&spec, 12.0, true);
    assert!(items
        .iter()
        .all(|&(_, _, size, bold)| size == expected && bold));
    let top = staff_top(&page);
    let baseline = items.iter().map(|&(_, y, _, _)| y).max().expect("baseline");
    // Reference MuseScore 4.7.4 (change.mscx): the instrument-change text
    // starts at the staff top and autoplace clears it by 0.5 sp; its baseline
    // is about -0.59 sp from the top line.
    assert!(
        (baseline - top + 59 * SP / 100).abs() <= SP / 10,
        "baseline {baseline} top {top}"
    );
    assert!(!omitted_elements(&score, &EngraveOptions::default())
        .losses
        .iter()
        .any(|loss| loss.item == "instrument-change"));

    let layout = corpus("layout_elements.mscx");
    let spec = PageSpec::from_score(&layout);
    let layout_engraver = Engraver::new(&layout, spec).expect("engrave layout_elements");
    let found = (0..layout_engraver.page_count()).any(|page| {
        let list = layout_engraver.page(page);
        let text = kind_text(&list, ItemKind::InstrumentChange);
        text.contains("Change") && text.contains("Instr.")
    });
    assert!(found, "Change Instr. must be drawn in layout_elements");
}

// Point 2: an explicit repeated key signature is drawn, without naturals;
// it does not trigger a courtesy key at the end of a system.
#[test]
fn repeated_key_signature_is_drawn_without_courtesy_or_naturals() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for (index, key) in [(0usize, Some(-3i8)), (1, None), (2, Some(-3))] {
        let start = Fraction::new(index as i64, 1);
        let mut measure = rest_measure(index, start);
        if let Some(fifths) = key {
            let mut seg = Segment::new(SegmentType::KeySig, start, 1);
            seg.set_element(
                Track::from_raw(0),
                SegmentItem::KeySig(KeySig::new(Key::new(fifths))),
            );
            measure.segments.insert(0, seg);
        }
        score.add_measure(measure);
    }
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let atoms = engraver.atoms(0);
    let repeated = atoms[2]
        .events
        .iter()
        .find_map(|event| match event.kind {
            AtomKind::KeySig {
                fifths,
                prev_fifths,
                ..
            } => Some((fifths, prev_fifths)),
            _ => None,
        })
        .expect("key at measure 3");
    assert_eq!(repeated, (-3, -3));
    let page = engraver.page(0);
    assert_eq!(
        page.count(ItemKind::Accidental),
        6,
        "two groups of three flats"
    );

    // The same repeated key on the first measure of a system is a header,
    // and the previous measure does not announce a courtesy key.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..2 {
        let start = Fraction::new(index as i64, 1);
        let mut measure = rest_measure(index, start);
        let mut seg = Segment::new(SegmentType::KeySig, start, 1);
        seg.set_element(
            Track::from_raw(0),
            SegmentItem::KeySig(KeySig::new(Key::new(-3))),
        );
        measure.segments.insert(0, seg);
        score.add_measure(measure);
    }
    score.measures[0].line_break = true;
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    assert!(engraver.atoms(0)[0]
        .trailer
        .and_then(|trailer| trailer.key)
        .is_none());
    assert_eq!(engraver.page(0).count(ItemKind::Accidental), 6);
}

fn instrument_change_score() -> Score {
    let mut score = Score::new();
    let mut part = Part::new("A Clarinet", "A Cl.");
    part.instrument.transpose = Some(Transpose::new(-2, -3));
    let part_id = score.add_part(part);
    score.add_staff_with(part_id, Staff::new(part_id));
    let second = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(second, Staff::new(second));

    let mut changed = Instrument::new("wind.reed.clarinet.bflat", "B♭ Clarinet", "B♭ Cl.");
    changed.transpose = Some(Transpose::new(-1, -2));
    let change = InstrumentChange {
        text: RichText::new("B♭ Clarinet"),
        placement: Placement::Above,
        visible: true,
        instrument: Some(changed.clone()),
    };
    let mut notes = Vec::new();
    for index in 0..2 {
        let start = Fraction::new(index as i64, 1);
        let mut measure = Measure::new(index, start, Fraction::new(1, 1));
        let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
        for (staff, clef_type) in [(0usize, ClefType::G), (1, ClefType::F)] {
            clef.set_element(
                Track::new(StaffId::from_raw(staff as u32), 0),
                SegmentItem::Clef(Clef::new(clef_type)),
            );
        }
        measure.add_segment(clef);
        let mut time = Segment::new(SegmentType::TimeSig, start, 1);
        for staff in 0..2 {
            time.set_element(
                Track::new(StaffId::from_raw(staff as u32), 0),
                SegmentItem::TimeSig(TimeSig::new(4, 4)),
            );
        }
        measure.add_segment(time);
        let mut note = Note::new(60, 14);
        // Written spelling of concert C4: Eb4 on the A clarinet, D4 on the
        // B-flat clarinet (`Note::tpc()` reads `tpc2`, the written spelling).
        note.tpc_transposed = if index == 0 { 11 } else { 16 };
        let note_id = score.add_note(note);
        notes.push(note_id);
        let mut chord = Chord::default();
        chord.notes.push(note_id);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = ChordRestKind::Chord(chord);
        let mut seg = Segment::new(SegmentType::ChordRest, start, 1);
        seg.set_element(
            Track::new(StaffId::from_raw(0), 0),
            SegmentItem::ChordRest(cr),
        );
        let mut rest = ChordRest::rest(Duration::measure());
        rest.kind = ChordRestKind::Rest(Default::default());
        seg.set_element(
            Track::new(StaffId::from_raw(1), 0),
            SegmentItem::ChordRest(rest),
        );
        if index == 1 {
            seg.add_annotation(
                Track::new(StaffId::from_raw(0), 0),
                Annotation::InstrumentChange(change.clone()),
            );
        }
        measure.add_segment(seg);
        score.add_measure(measure);
    }
    score.measures[0].line_break = true;
    score
        .parts
        .get_mut(0)
        .expect("part")
        .set_instrument_at(Fraction::new(1, 1), changed);
    score
}

// Point 3: written pitch and instrument names follow the instrument in force
// at the note/chord tick and at the system's first measure.
#[test]
fn written_pitch_and_names_follow_the_instrument_at_the_tick() {
    let score = instrument_change_score();
    let staffs = StaffInfo::from_score_with_options(&score, &EngraveOptions::default());
    assert_eq!(staffs[0].name_at(0, true), "A Clarinet");
    assert_eq!(staffs[0].name_at(1, false), "B♭ Cl.");
    assert_eq!(staffs[0].name_at(1, true), "B♭ Clarinet");

    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let names = kind_text(&page, ItemKind::InstrumentName);
    assert!(
        names.contains('♭'),
        "the short name of the changed instrument is drawn on system 2: {names:?}"
    );

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let atoms = engraver.atoms(0);
    let note = |measure: usize| {
        atoms[measure]
            .events
            .iter()
            .find_map(|event| event.chord.as_ref())
            .expect("chord")
            .notes[0]
            .clone()
    };
    let first = note(0);
    let second = note(1);
    assert_eq!(first.spelling.1, 63, "A clarinet written pitch");
    assert_eq!(second.spelling.1, 62, "B-flat clarinet written pitch");
    assert_ne!(first.line, second.line);
}

// Point 4: a StaffText keeps its explicit <size> and <bold> from the 3.x
// file, and its legacy staff-text vertical position.
#[test]
fn staff_text_keeps_bold_size_and_legacy_position() {
    let score = corpus("testMultiInstrumentPart3.mscx");
    let spec = PageSpec::from_score(&score);
    let page = Engraver::new(&score, spec.clone())
        .expect("engrave")
        .page(0);
    let text = kind_text(&page, ItemKind::StaffText);
    assert!(text.contains("Clarinet"), "staff text drawn: {text:?}");
    let items = text_items(&page, ItemKind::StaffText);
    assert!(!items.is_empty());
    let expected = text_font_em(&spec, 12.0, true);
    assert!(
        items
            .iter()
            .all(|&(_, _, size, bold)| size == expected && bold),
        "A Clarinet is bold 12 pt: {items:?}, expected em {expected}"
    );
    let top = staff_top(&page);
    let baseline = items.iter().map(|&(_, y, _, _)| y).max().expect("baseline");
    assert!(
        (baseline - top + 2 * SP).abs() <= SP / 10,
        "legacy staffPosAbove -2 sp: baseline {baseline} top {top}"
    );
}

// A score without an instrument change keeps the plain names and the 4.7.4
// staff-text style.
#[test]
fn without_instrument_change_keeps_plain_names_and_staff_text() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = rest_measure(0, Fraction::ZERO);
    let mut cr = ChordRest::chord(Duration::quarter());
    let note = score.add_note(Note::new(60, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    seg.add_annotation(
        Track::from_raw(0),
        Annotation::StaffText(StaffText::new("Plain")),
    );
    measure.segments.push(seg);
    score.add_measure(measure);
    let spec = PageSpec::from_score(&score);
    let engraver = Engraver::new(&score, spec.clone()).expect("engrave");
    let page = engraver.page(0);
    assert_eq!(page.count(ItemKind::InstrumentChange), 0);
    assert_eq!(
        StaffInfo::from_score_with_options(&score, &EngraveOptions::default())[0].name_at(0, true),
        "Piano"
    );
    let expected = text_font_em(&spec, STAFF_TEXT_FONT_SIZE, true);
    let items = text_items(&page, ItemKind::StaffText);
    assert!(
        !items.is_empty()
            && items
                .iter()
                .all(|&(_, _, size, bold)| size == expected && !bold)
    );
    let top = staff_top(&page);
    let baseline = items.iter().map(|&(_, y, _, _)| y).max().expect("baseline");
    assert!(
        (baseline - top + SP).abs() <= SP / 10,
        "4.7.4 staffTextPosAbove -1 sp: baseline {baseline} top {top}"
    );
    assert!(!omitted_elements(&score, &EngraveOptions::default())
        .losses
        .iter()
        .any(|loss| loss.item == "instrument-change"));
}

// Keep the helper used: a DirectionKind::InstrumentChange atom exists once
// the annotation is read.
#[test]
fn instrument_change_annotation_is_a_direction_atom() {
    let score = corpus("change.mscx");
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let atoms = engraver.atoms(0);
    let found = atoms.iter().any(|atom| {
        atom.directions
            .iter()
            .any(|direction| matches!(direction.kind, DirectionKind::InstrumentChange { .. }))
    });
    assert!(found);
}
