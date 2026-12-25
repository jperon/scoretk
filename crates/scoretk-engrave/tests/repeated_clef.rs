// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp`
// (`MeasureLayout::setClefSegVisibility`, lignes 1751-1809, et
// `MeasureLayout::addHeaderClef`, lignes 2530-2590) et
// `engraving/rendering/score/segmentlayout.cpp` (lignes 42-48) de MuseScore
// Studio 4.7.4, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! A repeated clef is drawn when it belongs to a `SegmentType::Clef`
//! segment after the start of its measure: `setClefSegVisibility`
//! (`measurelayout.cpp:1751-1809`) never compares it with the previous clef,
//! and every `Clef` segment is laid out at `smallClefMag`
//! (`segmentlayout.cpp:42-47`). The same-segment skip stays for `HeaderClef`
//! and for a clef sitting at the measure start tick.

use scoretk_core::model::{
    ChordRest, Clef, ClefType, Duration, Fraction, Measure, Part, Score, Segment, SegmentItem,
    SegmentType, Staff, Track,
};
use scoretk_engrave::{AtomKind, Engraver, MeasureAtom};
use scoretk_musescore_import::{read::read_score, MsczContainer};

/// Two 4/4 measures, each with a whole-measure rest; the caller adds clefs.
fn two_measures() -> Score {
    let mut score = Score::new();
    score.engraving.draw_repeated_clefs = true;
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..2usize {
        let start = Fraction::from_integer(index as i64);
        let mut measure = Measure::new(index, start, Fraction::ONE);
        let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    score
}

fn header_clef(score: &mut Score, measure: usize, clef: ClefType) {
    let mut segment = Segment::new(
        SegmentType::HeaderClef,
        score.measures[measure].start_tick,
        1,
    );
    segment.set_element(Track::from_raw(0), SegmentItem::Clef(Clef::new(clef)));
    score.measures[measure].add_segment(segment);
}

fn clef_segment(score: &mut Score, measure: usize, tick: Fraction, clef: Clef) {
    let mut segment = Segment::new(SegmentType::Clef, tick, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::Clef(clef));
    score.measures[measure].add_segment(segment);
}

fn engrave(score: &Score) -> Vec<MeasureAtom> {
    let engraver = Engraver::from_score(score).expect("engraving");
    engraver.atoms(0).to_vec()
}

/// `(x, small)` of every clef event of `atom`.
fn clefs(atom: &MeasureAtom) -> Vec<(i32, bool)> {
    atom.events
        .iter()
        .filter_map(|event| match event.kind {
            AtomKind::Clef { small, .. } => Some((event.x, small)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_repeated_clef_at_the_end_of_a_measure_is_drawn_as_courtesy() {
    let mut score = two_measures();
    header_clef(&mut score, 0, ClefType::G);
    clef_segment(
        &mut score,
        0,
        Fraction::from_integer(1),
        Clef::new(ClefType::G),
    );
    let atoms = engrave(&score);
    let clef_events = clefs(&atoms[0]);
    assert_eq!(
        clef_events.iter().filter(|(_, small)| *small).count(),
        1,
        "the repeated G clef at measure 1 end must be drawn small: {clef_events:?}"
    );
    assert!(
        atoms[0].end_clef.is_some(),
        "the trailing clef goes through the courtesy preparation"
    );
    let rest_x = atoms[0]
        .events
        .iter()
        .find(|event| matches!(event.kind, AtomKind::Rest { .. }))
        .map(|event| event.x)
        .expect("the measure rest");
    let small_x = clef_events
        .iter()
        .find(|(_, small)| *small)
        .map(|(x, _)| *x)
        .expect("the small clef");
    assert!(small_x > rest_x, "the clef follows the rest");
}

#[test]
fn a_repeated_clef_inside_the_measure_is_drawn() {
    let mut score = Score::new();
    score.engraving.draw_repeated_clefs = true;
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let mut first = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    for tick in [Fraction::ZERO, Fraction::new(1, 2)] {
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::rest(Duration::half())),
        );
        first.add_segment(segment);
    }
    let mut second = Measure::new(1, Fraction::ONE, Fraction::ONE);
    add_rest(&mut second, Fraction::ONE);
    score.add_measure(first);
    score.add_measure(second);
    header_clef(&mut score, 0, ClefType::G);
    clef_segment(&mut score, 0, Fraction::new(1, 2), Clef::new(ClefType::G));
    let atoms = engrave(&score);
    let clef_events = clefs(&atoms[0]);
    assert_eq!(
        clef_events.iter().filter(|(_, small)| *small).count(),
        1,
        "the repeated G clef inside measure 1 must be drawn small: {clef_events:?}"
    );
    assert!(atoms[0].end_clef.is_none());
}

fn add_rest(measure: &mut Measure, start: Fraction) {
    let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
    segment.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
}

#[test]
fn a_repeated_clef_at_the_measure_start_is_not_drawn() {
    let mut score = two_measures();
    header_clef(&mut score, 0, ClefType::G);
    // Measure 2 starts on G too, as a `Clef` at its start tick and as the
    // `HeaderClef` the model may carry there.
    clef_segment(
        &mut score,
        1,
        Fraction::from_integer(1),
        Clef::new(ClefType::G),
    );
    header_clef(&mut score, 1, ClefType::G);
    let atoms = engrave(&score);
    assert!(
        clefs(&atoms[1]).is_empty(),
        "a repeated clef at the measure start tick is skipped: {:?}",
        clefs(&atoms[1])
    );
    assert!(atoms[1].end_clef.is_none());
}

#[test]
fn a_repeated_clef_is_hidden_at_the_end_of_the_score() {
    let mut score = Score::new();
    score.engraving.draw_repeated_clefs = true;
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let track = Track::from_raw(0);
    let mut rest = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    rest.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(rest);
    let mut header = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    header.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(header);
    let mut end = Segment::new(SegmentType::Clef, Fraction::ONE, 1);
    end.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(end);
    score.add_measure(measure);

    let atoms = engrave(&score);
    let clef_events = clefs(&atoms[0]);
    assert_eq!(
        clef_events.iter().filter(|(_, small)| *small).count(),
        0,
        "no courtesy clef at the end of the score: {clef_events:?}"
    );
    assert_eq!(
        clef_events.len(),
        1,
        "only the header clef remains: {clef_events:?}"
    );
}

#[test]
fn a_repeated_clef_is_hidden_before_a_section_break() {
    let mut score = two_measures();
    header_clef(&mut score, 0, ClefType::G);
    clef_segment(
        &mut score,
        0,
        Fraction::from_integer(1),
        Clef::new(ClefType::G),
    );
    score.measures[1].section_break_before = true;
    let atoms = engrave(&score);
    assert!(
        clefs(&atoms[0]).iter().all(|(_, small)| !*small),
        "no courtesy clef before a section break: {:?}",
        clefs(&atoms[0])
    );
}

#[test]
fn a_repeated_clef_refusing_its_courtesy_is_hidden_at_a_system_end() {
    let mut score = two_measures();
    header_clef(&mut score, 0, ClefType::G);
    let mut clef = Clef::new(ClefType::G);
    clef.show_courtesy = false;
    clef_segment(&mut score, 0, Fraction::from_integer(1), clef);
    score.measures[0].line_break = true;
    let atoms = engrave(&score);
    assert!(
        clefs(&atoms[0]).iter().all(|(_, small)| !*small),
        "a clef refusing its courtesy disappears at the system end: {:?}",
        clefs(&atoms[0])
    );

    let mut score = two_measures();
    header_clef(&mut score, 0, ClefType::G);
    clef_segment(
        &mut score,
        0,
        Fraction::from_integer(1),
        Clef::new(ClefType::G),
    );
    score.measures[0].line_break = true;
    score.engraving.style.gen_courtesy_clef = false;
    let atoms = engrave(&score);
    assert!(
        clefs(&atoms[0]).iter().all(|(_, small)| !*small),
        "genCourtesyClef=false removes the repeated clef at the system end: {:?}",
        clefs(&atoms[0])
    );
}

const REPEATED_MUSICXML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
      <note><pitch><step>c</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
    <measure number="2">
      <attributes><clef><sign>G</sign><line>2</line></clef></attributes>
      <note><pitch><step>d</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
    <measure number="3">
      <attributes><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><pitch><step>e</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn musicxml_repeated_clefs_are_hidden_but_a_real_change_is_drawn() {
    // `MusicXmlParserPass2::clef` (`importmusicxmlpass2.cpp:6259-6285`)
    // moves a measure-start clef to `prevMeasure()->getSegment(Clef, tick)`.
    // MuseScore 4.7.4 draws the repeated G clefs at the ends of measures 1
    // and 2, but the project deliberately keeps hiding them for imported
    // MusicXML (commit fed070f8); the genuine G-to-F change at measure 3
    // stays drawn at the end of measure 2.
    let score = scoretk_musicxml_import::read_musicxml(REPEATED_MUSICXML.as_bytes())
        .expect("MusicXML import");
    let atoms = engrave(&score);
    let small: Vec<(usize, i32, ClefType)> = atoms
        .iter()
        .enumerate()
        .flat_map(|(index, atom)| {
            atom.events
                .iter()
                .filter_map(move |event| match event.kind {
                    AtomKind::Clef {
                        clef, small: true, ..
                    } => Some((index, event.x, clef)),
                    _ => None,
                })
        })
        .collect();
    assert_eq!(
        small.len(),
        1,
        "only the real clef change remains: {small:?}"
    );
    assert_eq!(small[0].0, 1, "the F clef is drawn at the end of measure 2");
    assert_eq!(small[0].2, ClefType::F);
    let headers = atoms
        .iter()
        .flat_map(|atom| &atom.events)
        .filter(|event| {
            matches!(
                event.kind,
                AtomKind::Clef {
                    small: false,
                    clef: ClefType::G,
                    ..
                }
            )
        })
        .count();
    assert_eq!(headers, 1, "a single header clef");
}

#[test]
fn metadata_alone_does_not_enable_repeated_clefs() {
    let mut score = two_measures();
    score.engraving.draw_repeated_clefs = false;
    score.metadata.msc_version = "4.00".to_owned();
    score.metadata.platform = "Linux".to_owned();
    header_clef(&mut score, 0, ClefType::G);
    clef_segment(
        &mut score,
        0,
        Fraction::from_integer(1),
        Clef::new(ClefType::G),
    );
    let atoms = engrave(&score);
    assert!(
        clefs(&atoms[0]).iter().all(|(_, small)| !*small),
        "metadata fields do not stand for the engraving flag: {:?}",
        clefs(&atoms[0])
    );
}

#[test]
fn musescore_readers_enable_repeated_clefs() {
    let v3 = br#"<museScore version="3.02"><Score><Division>480</Division>
<Part><Staff id="1"/></Part>
<Staff id="1"><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure></Staff>
</Score></museScore>"#;
    let v4 = br#"<museScore version="4.00"><Score><Division>480</Division>
<Part id="1"><Staff id="1"/></Part>
<Staff id="1"><Measure><voice><Rest><durationType>measure</durationType></Rest></voice></Measure></Staff>
</Score></museScore>"#;
    for source in [v3.as_slice(), v4.as_slice()] {
        let score = read_score(&MsczContainer::from_bytes(source).expect("MSCZ container"))
            .expect("MuseScore score");
        assert!(score.engraving.draw_repeated_clefs);
    }
}

#[test]
fn lilypond_repeated_clef_is_not_drawn() {
    let source = r#"\fixed c' { c4 \clef treble d e f }"#;
    let score = scoretk_lilypond_import::read_lilypond(source).expect("LilyPond read");
    let atoms = engrave(&score);
    assert!(
        atoms[0]
            .events
            .iter()
            .all(|event| !matches!(event.kind, AtomKind::Clef { small: true, .. })),
        "a repeated LilyPond clef is not drawn: {:?}",
        clefs(&atoms[0])
    );
}
