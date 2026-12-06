// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests du porteur MEI des accolades/crochets de
// portées (Verovio condense les portées vides quand il voit deux grpSym).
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

//! `Convert::staffGrpToMEI` (`meiconverter.cpp:3135`) porte les groupes de
//! portées sur `@symbol`/`@bar.thru` de `<staffGrp>`. Sans ces attributs,
//! Verovio 4.5.1 ne construit qu'un seul `grpSym` (condense `auto` en exige
//! plusieurs) et grave les portées entièrement en silences sur tous les
//! systèmes. Les deux attributs sont MEI 5.1 `att.staffGrp.vis`.

use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;
use scoretk_musicxml_import::read_musicxml;

const TWO_GROUPS: &str = r#"<score-partwise version="4.0">
  <part-list>
    <part-group number="1" type="start"><group-symbol>bracket</group-symbol><group-barline>yes</group-barline></part-group>
    <score-part id="P1"><part-name>Voix</part-name></score-part>
    <part-group number="1" type="stop"/>
    <part-group number="2" type="start"><group-symbol>line</group-symbol></part-group>
    <score-part id="P2"><part-name>Réduction</part-name></score-part>
    <part-group number="2" type="stop"/>
  </part-list>
  <part id="P1">
    <measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure>
  </part>
  <part id="P2">
    <measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>F</sign><line>4</line></clef></attributes><note><rest/><duration>4</duration><type>whole</type></note></measure>
  </part>
</score-partwise>"#;

#[test]
fn part_groups_are_written_as_staff_group_symbols() {
    let score = read_musicxml(TWO_GROUPS.as_bytes()).expect("lecture MusicXML");
    let mei = write_mei(&score).expect("écriture MEI");
    assert!(
        mei.contains(r#"<staffGrp symbol="bracket" bar.thru="true">"#),
        "le crochet et sa barre commune doivent être portés par staffGrp : {mei}"
    );
    assert!(
        mei.contains(r#"<staffGrp symbol="line">"#),
        "le trait du second groupe doit être porté par staffGrp : {mei}"
    );
    assert_eq!(mei.matches("symbol=").count(), 2, "{mei}");
}

#[test]
fn staff_group_symbols_survive_a_mei_round_trip() {
    let score = read_musicxml(TWO_GROUPS.as_bytes()).expect("lecture MusicXML");
    let mei = write_mei(&score).expect("écriture MEI");
    let back = read_mei(mei.as_bytes()).expect("relecture MEI");
    assert_eq!(back.staves[0].brackets[0].kind, 0, "{mei}");
    assert_eq!(back.staves[1].brackets[0].kind, 2, "{mei}");
    assert!(back.staves[0].bar_line_span, "{mei}");
    assert!(!back.staves[1].bar_line_span, "{mei}");
}

#[test]
fn a_bracket_spanning_two_parts_stays_one_group() {
    // Une accolade couvrant deux parties ne doit pas être dupliquée sur
    // chaque `<staffGrp>` de partie : `writeStaffGrpStart` ouvre un seul
    // groupe et `writeStaffGrpEnd` le ferme après la dernière portée.
    let xml = TWO_GROUPS
        .replace("<part-group number=\"1\" type=\"stop\"/>", "")
        .replace(
            "</part-list>",
            "<part-group number=\"1\" type=\"stop\"/></part-list>",
        );
    let score = read_musicxml(xml.as_bytes()).expect("lecture MusicXML");
    let mei = write_mei(&score).expect("écriture MEI");
    assert_eq!(mei.matches(r#"<staffGrp symbol=""#).count(), 2, "{mei}");
    let back = read_mei(mei.as_bytes()).expect("relecture MEI");
    assert_eq!(back.staves[0].brackets[0].span, 2, "{mei}");
    assert_eq!(back.staves[1].brackets[0].span, 2, "{mei}");
}

#[test]
fn multi_staff_part_gets_the_implicit_brace() {
    // Un instrument à deux portées sans `<part-group>` reçoit une accolade
    // implicite dans MusicXML (`pass1.rs`) ; elle doit arriver dans le MEI.
    const TWO_STAVES: &str = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><staves>2</staves><time><beats>4</beats><beat-type>4</beat-type></time><clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type><staff>1</staff></note>
    <backup><duration>4</duration></backup>
    <note><rest/><duration>4</duration><type>whole</type><staff>2</staff></note>
  </measure></part>
</score-partwise>"#;
    let score = read_musicxml(TWO_STAVES.as_bytes()).expect("lecture MusicXML");
    let mei = write_mei(&score).expect("écriture MEI");
    assert!(
        mei.contains(r#"<staffGrp symbol="brace">"#),
        "l'accolade implicite doit être écrite : {mei}"
    );
}
