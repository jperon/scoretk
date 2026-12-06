// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'écriture des ruptures MEI.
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

//! `MeiExporter::writeScore` (`meiexporter.cpp:277-309`) place `<pb>` avant la
//! mesure qui ouvre une page et `<sb>` avant celle qui ouvre un système.

use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;
use scoretk_musicxml_import::read_musicxml;

const TWO_MEASURES: &str = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure>
    <measure number="2"><note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure>
  </part>
</score-partwise>"#;

#[test]
fn page_break_ecrit_pb_et_survit_a_la_relecture() {
    let mut score = read_musicxml(TWO_MEASURES.as_bytes()).expect("lecture MusicXML");
    score.measures[0].set_page_break();
    let mei = write_mei(&score).expect("écriture MEI");
    assert!(
        mei.contains(r#"<pb type="mscore-manual"/>"#),
        "le saut de page est porté par pb : {mei}"
    );
    assert!(
        !mei.contains(r#"<sb type="mscore-manual"/>"#),
        "pas de sb en plus du pb : {mei}"
    );
    let back = read_mei(mei.as_bytes()).expect("relecture MEI");
    assert!(back.measures[0].page_break);
    assert!(back.measures[0].line_break);
}

#[test]
fn line_break_ecrit_sb_seul() {
    let mut score = read_musicxml(TWO_MEASURES.as_bytes()).expect("lecture MusicXML");
    score.measures[0].line_break = true;
    let mei = write_mei(&score).expect("écriture MEI");
    assert!(mei.contains(r#"<sb type="mscore-manual"/>"#), "{mei}");
    assert!(!mei.contains(r#"<pb type="mscore-manual"/>"#), "{mei}");
    let back = read_mei(mei.as_bytes()).expect("relecture MEI");
    assert!(back.measures[0].line_break);
    assert!(!back.measures[0].page_break);
}
