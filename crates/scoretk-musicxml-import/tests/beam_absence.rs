// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de l'absence de `<beam>` dans un
// MusicXML. Rédigé en Rust en 2026, sans code C++ distribué.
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

//! Un `<beam>` MusicXML est une déclaration : `begin`/`continue`/`end` disent
//! ligaturer. Son absence sur une croche est aussi une déclaration — le
//! MusicXML de `Magnificat_Bach.xml` m. 92 porte une croche par syllabe et
//! aucun `<beam>`, et l'export MusicXML de MuseScore ne lui en ajoute pas.
//! Le lecteur doit donc poser `BeamMode::None`, pas laisser `Auto` (qui
//! reconstruit une ligature) : `Auto` ne signifie « le modèle ne dit rien »
//! que pour les formats qui ne portent pas cette information (.mscx, ly, …).

use scoretk_core::model::{BeamMode, SegmentItem};
use scoretk_musicxml_import::read_musicxml;

fn notes(first_beam: &str, second_beam: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Voice</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type>{first_beam}
        <lyric number="1"><syllabic>single</syllabic><text>la</text></lyric></note>
      <note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type>{second_beam}
        <lyric number="1"><syllabic>single</syllabic><text>mi</text></lyric></note>
    </measure>
  </part>
</score-partwise>
"#
    )
}

fn beam_modes(xml: &str) -> Vec<BeamMode> {
    let score = read_musicxml(xml.as_bytes()).expect("MusicXML");
    score.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.element(scoretk_core::model::Track::from_raw(0)))
        .filter_map(SegmentItem::as_chord_rest)
        .map(|cr| cr.engraving.beam_mode)
        .collect()
}

#[test]
fn eighths_without_a_musicxml_beam_are_not_beamed() {
    assert_eq!(
        beam_modes(&notes("", "")),
        vec![BeamMode::None, BeamMode::None]
    );
}

#[test]
fn explicit_musicxml_beams_are_kept() {
    let beamed = notes(
        "<beam number=\"1\">begin</beam>",
        "<beam number=\"1\">end</beam>",
    );
    assert_eq!(beam_modes(&beamed), vec![BeamMode::Begin, BeamMode::End]);
}
