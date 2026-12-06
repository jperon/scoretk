// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits du calcul des altérations imprimées
// (armure, état de la mesure, liaisons de prolongation). Rédigé en Rust en
// 2026, sans code C++ distribué.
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

//! Un `<alter>` MusicXML sans `<accidental>` ne dit pas seulement la hauteur :
//! le graveur doit comparer l'altération à l'armure et aux altérations déjà
//! posées dans la mesure pour la même hauteur (MuseScore `AccidentalState`,
//! LilyPond "Accidentals" du Notation Reference). Le MEI doit porter un
//! `@accid` imprimé pour les dièses/bécares/bécars nécessaires, sinon Verovio
//! grave une fausse hauteur.

use scoretk_mei_export::write_mei;
use scoretk_musicxml_import::read_musicxml;

fn score(xml: &str) -> scoretk_core::model::Score {
    read_musicxml(xml.as_bytes()).expect("reduced MusicXML")
}

fn note_tags(mei: &str) -> Vec<String> {
    mei.match_indices("<note")
        .map(|(index, _)| {
            let end = mei[index..].find('>').expect("closed note tag");
            mei[index..index + end + 1].to_owned()
        })
        .collect()
}

const PLAIN_KEY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
    </measure>
    <measure number="2">
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>2</duration><type>half</type></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>2</duration><type>half</type></note>
    </measure>
  </part>
</score-partwise>
"#;

const SHARP_KEY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <key><fifths>1</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration><type>half</type></note>
    </measure>
    <measure number="2">
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration><type>half</type></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>2</duration><type>half</type></note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn accidentals_are_printed_from_the_measure_state() {
    let mei = write_mei(&score(PLAIN_KEY)).expect("MEI export");
    let notes = note_tags(&mei);
    assert_eq!(notes.len(), 6, "{mei}");
    // F# in C, then F natural in the same measure, then F# again: every
    // change of state is printed; the second F# of measure 2 is not.
    assert!(notes[0].contains("accid=\"s\""), "{:?}", notes[0]);
    assert!(!notes[1].contains("accid="), "{:?}", notes[1]);
    assert!(!notes[2].contains("accid="), "{:?}", notes[2]);
    assert!(notes[3].contains("accid=\"n\""), "{:?}", notes[3]);
    assert!(notes[4].contains("accid=\"s\""), "{:?}", notes[4]);
    assert!(!notes[5].contains("accid="), "{:?}", notes[5]);
}

const TIED_NOTE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>2</duration><type>half</type><tie type="start"/></note>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><type>half</type></note>
    </measure>
    <measure number="2">
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>4</duration><type>whole</type><tie type="stop"/></note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn a_tied_note_does_not_repeat_the_accidental() {
    let loaded = score(TIED_NOTE);
    assert!(loaded.notes[2].tie_back.is_some(), "the tie must be read");
    let mei = write_mei(&loaded).expect("MEI export");
    let notes = note_tags(&mei);
    assert_eq!(notes.len(), 3, "{mei}");
    assert!(notes[0].contains("accid=\"s\""), "{:?}", notes[0]);
    assert!(!notes[2].contains("accid="), "{:?}", notes[2]);
}

#[test]
fn key_signature_accidentals_are_the_initial_state() {
    let mei = write_mei(&score(SHARP_KEY)).expect("MEI export");
    let notes = note_tags(&mei);
    assert_eq!(notes.len(), 5, "{mei}");
    assert!(notes[0].contains("accid=\"n\""), "{:?}", notes[0]);
    assert!(notes[1].contains("accid=\"s\""), "{:?}", notes[1]);
    assert!(notes[2].contains("accid=\"n\""), "{:?}", notes[2]);
    assert!(notes[3].contains("accid=\"n\""), "{:?}", notes[3]);
    assert!(notes[4].contains("accid=\"s\""), "{:?}", notes[4]);
}
