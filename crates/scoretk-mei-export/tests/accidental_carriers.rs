// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests réduits des porteurs d'altération dans le
// MEI gravé par Verovio. Rédigé en Rust en 2026.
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

//! Une altération venant de `<alter>` sans `<accidental>` doit être imprimée
//! si elle diffère de l'armure ou des altérations précédentes de la mesure
//! (`@accid`) ; elle reste gestuelle (`@accid.ges`) quand l'armure la couvre
//! déjà. Les deux porteurs sont nécessaires :`@accid` seul partout élargissait
//! les mesures (57 pages au lieu de 40 sur le Magnificat de Bach), mais
//! `@accid.ges` seul laisse Verovio graver une fausse hauteur.

use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;
use scoretk_musicxml_import::read_musicxml;

fn score(fifths: i8, alter: &str, accidental: &str) -> scoretk_core::model::Score {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <key><fifths>{fifths}</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>F</step>{alter}<octave>4</octave></pitch>
        <duration>4</duration><type>whole</type>
        {accidental}
      </note>
    </measure>
  </part>
</score-partwise>
"#
    );
    read_musicxml(xml.as_bytes()).expect("reduced MusicXML")
}

#[test]
fn implicit_alter_outside_the_key_is_printed() {
    let score = score(0, "<alter>1</alter>", "");
    assert!(
        score.notes[0].accidental.is_none(),
        "the source has no printed sign"
    );
    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains("accid=\"s\""),
        "F# in C must be printed: {mei}"
    );
    assert!(!mei.contains("accid.ges"), "{mei}");
    let back = read_mei(mei.as_bytes()).expect("MEI import");
    assert_eq!(back.notes[0].pitch, score.notes[0].pitch);
    assert!(back.notes[0].accidental.is_some());
}

#[test]
fn implicit_alter_covered_by_the_key_stays_gestural() {
    let score = score(1, "<alter>1</alter>", "");
    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains("accid.ges=\"s\""),
        "F# is already in the G major key: {mei}"
    );
    assert!(!mei.contains("accid=\"s\""), "{mei}");
}

#[test]
fn printed_accidental_is_written_as_accid() {
    let score = score(0, "<alter>1</alter>", "<accidental>sharp</accidental>");
    let mei = write_mei(&score).expect("MEI export");
    assert!(mei.contains("accid=\"s\""), "{mei}");
    assert!(!mei.contains("accid.ges"), "{mei}");
}
