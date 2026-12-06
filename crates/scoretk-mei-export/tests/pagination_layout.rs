// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits des porteurs de pagination lus par
// Verovio depuis le MEI (`@scale` de `<staffDef>`). Rédigé en Rust en 2026.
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

//! MusicXML `<staff-size>` devient `Staff::user_mag_percent` dans le modèle.
//! Verovio negrave pas le MEI à la même échelle que le MusicXML sans le
//! `@scale` correspondant sur `<staffDef>` : les mesures deviennent plus
//! larges et le nombre de systèmes (donc de pages) change. Le porteur doit
//! survivre à un aller-retour MEI, d'où la lecture des valeurs en pourcentage.

use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;
use scoretk_musicxml_import::read_musicxml;

const SMALL_STAFF: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
        <staff-details><staff-size>76.67</staff-size></staff-details>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch>
        <duration>4</duration><type>whole</type>
      </note>
    </measure>
  </part>
</score-partwise>
"#;

#[test]
fn staff_size_is_written_as_a_percentage_scale() {
    let score = read_musicxml(SMALL_STAFF.as_bytes()).expect("MusicXML with a staff size");
    assert_eq!(score.staves[0].user_mag_percent, 77);
    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains("scale=\"77.00%\""),
        "Verovio needs the staff scale to lay out the MEI like the MusicXML: {mei}"
    );
}

#[test]
fn staff_scale_percentage_is_read_back() {
    let score = read_musicxml(SMALL_STAFF.as_bytes()).expect("MusicXML with a staff size");
    let mei = write_mei(&score).expect("MEI export");
    let back = read_mei(mei.as_bytes()).expect("MEI import");
    assert_eq!(back.staves[0].user_mag_percent, 77);
}

#[test]
fn default_staff_size_writes_no_scale() {
    let plain = SMALL_STAFF.replace(
        "<staff-details><staff-size>76.67</staff-size></staff-details>",
        "",
    );
    let score = read_musicxml(plain.as_bytes()).expect("plain MusicXML");
    let mei = write_mei(&score).expect("MEI export");
    assert!(!mei.contains("scale="), "{mei}");
}
