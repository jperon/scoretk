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

//! A silent bass staff must not repeat its clef and time signature in every
//! measure: MuseScore only writes them at system starts and at real changes.

use scoretk_engrave::{AtomKind, Engraver};

const SOURCE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>Violin</part-name></score-part>
    <score-part id="P2"><part-name>Bass</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
      <note><pitch><step>c</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
    <measure number="2"><note><pitch><step>d</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure>
    <measure number="3"><note><pitch><step>e</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure>
    <measure number="4"><note><pitch><step>f</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure>
  </part>
  <part id="P2">
    <measure number="1">
      <attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><rest measure="yes"/><duration>4</duration></note>
    </measure>
    <measure number="2">
      <attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><rest measure="yes"/><duration>4</duration></note>
    </measure>
    <measure number="3">
      <attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><rest measure="yes"/><duration>4</duration></note>
    </measure>
    <measure number="4">
      <attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><rest measure="yes"/><duration>4</duration></note>
    </measure>
  </part>
</score-partwise>
"#;

/// Header events use the `u16::MAX` segment sentinel; model clefs and time
/// signatures carry their real segment index.
fn header_events(staff: usize) -> Vec<scoretk_engrave::MeasureAtom> {
    let score = scoretk_musicxml_import::read_musicxml(SOURCE.as_bytes()).expect("MusicXML import");
    let engraver = Engraver::from_score(&score).expect("engraving");
    engraver.atoms(staff).to_vec()
}

const CHANGES: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
      <note><pitch><step>c</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
    <measure number="2">
      <attributes><clef><sign>F</sign><line>4</line></clef></attributes>
      <note><pitch><step>c</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>
    </measure>
    <measure number="3">
      <attributes><time><beats>3</beats><beat-type>4</beat-type></time></attributes>
      <note><pitch><step>d</step><octave>4</octave></pitch><duration>3</duration><type>half</type><dot/></note>
    </measure>
  </part>
</score-partwise>
"#;

fn count_model_events(atoms: &[scoretk_engrave::MeasureAtom], from: usize, clef: bool) -> usize {
    atoms[from..]
        .iter()
        .flat_map(|measure| &measure.events)
        .filter(|event| {
            let target = if clef {
                matches!(event.kind, AtomKind::Clef { .. })
            } else {
                matches!(event.kind, AtomKind::TimeSig { .. })
            };
            // Header events generated at system starts use the sentinel; they
            // are legitimate even on a later measure.
            target && event.segment != u16::MAX
        })
        .count()
}

#[test]
fn unchanged_clef_and_time_are_not_repeated_on_a_silent_staff() {
    let bass = header_events(1);
    assert_eq!(
        count_model_events(&bass, 0, true),
        1,
        "one clef in the first measure"
    );
    assert_eq!(
        count_model_events(&bass, 0, false),
        1,
        "one time signature in the first measure"
    );
    assert_eq!(count_model_events(&bass, 1, true), 0);
    assert_eq!(count_model_events(&bass, 1, false), 0);
    // The treble staff does not write them again either.
    let treble = header_events(0);
    assert_eq!(count_model_events(&treble, 1, true), 0);
    assert_eq!(count_model_events(&treble, 1, false), 0);
}

#[test]
fn real_clef_and_time_changes_are_still_drawn() {
    let score =
        scoretk_musicxml_import::read_musicxml(CHANGES.as_bytes()).expect("MusicXML import");
    let engraver = Engraver::from_score(&score).expect("engraving");
    let atoms = engraver.atoms(0);
    let clefs: Vec<_> = atoms
        .iter()
        .flat_map(|measure| &measure.events)
        .filter_map(|event| match event.kind {
            AtomKind::Clef { clef, .. } => Some(clef),
            _ => None,
        })
        .collect();
    assert_eq!(
        clefs,
        vec![
            scoretk_core::model::ClefType::G,
            scoretk_core::model::ClefType::F
        ]
    );
    assert_eq!(
        count_model_events(atoms, 2, false),
        1,
        "the 4/4 to 3/4 change is drawn"
    );
}
