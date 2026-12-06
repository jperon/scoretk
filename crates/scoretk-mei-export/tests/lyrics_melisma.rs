// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de la perte des syllabes vides d'un
// mélisme entre le MusicXML produit par MuseScore et le MEI gravé par Verovio.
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

//! Une partition MusicXML de MuseScore porte un `<lyric>` sur *chaque* note
//! d'un mélisme : les notes suivantes ont un `<text/>` vide et un
//! `<syllabic>middle</syllabic>`. Verovio grave ces éléments comme autant de
//! `<syl>` (le trait de prolongation en dépend). Le MEI doit donc en contenir
//! un par `<lyric>` de la source.

use scoretk_mei_export::write_mei;
use scoretk_musicxml_import::read_musicxml;

const MELISMA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
        <duration>1</duration><type>quarter</type>
        <lyric number="1"><syllabic>begin</syllabic><text>Ma</text><extend/></lyric>
      </note>
      <note>
        <pitch><step>D</step><octave>4</octave></pitch>
        <duration>1</duration><type>quarter</type>
        <lyric number="1"><syllabic>middle</syllabic><text></text></lyric>
      </note>
      <note>
        <pitch><step>E</step><octave>4</octave></pitch>
        <duration>1</duration><type>quarter</type>
        <lyric number="1"><syllabic>end</syllabic><text>gni</text></lyric>
      </note>
      <note>
        <pitch><step>F</step><octave>4</octave></pitch>
        <duration>1</duration><type>quarter</type>
      </note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn every_musicxml_lyric_becomes_an_mei_syl() {
    let score = read_musicxml(MELISMA.as_bytes()).expect("MusicXML with a melisma");
    let mei = write_mei(&score).expect("MEI export");
    assert_eq!(
        mei.matches("<syl").count(),
        3,
        "the empty middle syllable carries the melisma extender: {mei}"
    );
    assert!(mei.contains("<syl wordpos=\"m\"></syl>"), "{mei}");
}
