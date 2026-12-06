// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de la syllabe portée par une note
// supplémentaire d'un accord MusicXML (Bach, Magnificat, mesure 60, voix 5).
// Rédigé en Rust en 2026, sans code C++ distribué.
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

//! Une syllabe peut être écrite sur n'importe quelle note d'un accord, pas
//! seulement sur la première. Le `<lyric>` d'une note `<chord/>` appartient
//! au `ChordRest` entier : Verovio doit en graver un `<syl>`.

use scoretk_mei_export::write_mei;
use scoretk_musicxml_import::read_musicxml;

const CHORD_LYRIC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>Voice</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>4</duration><type>whole</type>
        <lyric number="1"><syllabic>end</syllabic><text>cat,</text></lyric>
      </note>
      <note>
        <pitch><step>D</step><octave>4</octave></pitch>
        <duration>1</duration><type>16th</type>
      </note>
      <note>
        <chord/>
        <pitch><step>F</step><octave>4</octave></pitch>
        <duration>1</duration><type>16th</type>
        <lyric number="1"><syllabic>begin</syllabic><text>ma</text></lyric>
      </note>
      <note>
        <pitch><step>E</step><octave>4</octave></pitch>
        <duration>2</duration><type>half</type>
      </note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn lyric_on_a_chord_note_is_kept_in_mei() {
    let score = read_musicxml(CHORD_LYRIC.as_bytes()).expect("MusicXML with a chord lyric");
    let mei = write_mei(&score).expect("MEI export");
    assert_eq!(mei.matches("<syl").count(), 2, "{mei}");
    assert!(
        mei.contains(">ma</syl>"),
        "the chord note's syllable is lost: {mei}"
    );
}
