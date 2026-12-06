// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original.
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

//! `<divisions>` est propre à chaque partie (et peut changer en cours de
//! partition) : le lecteur ne doit pas utiliser celui de la première partie
//! pour calculer la durée sonore des notes des autres parties.
//!
//! Mesure 2 de la partie 3 de `corelli/opus3no1/1grave.xml` : `divisions=2`
//! alors que les deux premières parties déclarent `divisions=4`. Le décalage
//! faisait écrire une durée sonore moitié, puis un silence invisible de
//! remplissage après chaque note. Le même extrait porte un `<lyric>` dont le
//! texte est coupé par une <elision> (et un autre qui commence par un texte
//! vide).

use scoretk_core::model::{ChordRestKind, SegmentItem, SegmentType, Track};
use scoretk_musicxml_export::export_musicxml;
use scoretk_musicxml_import::read_musicxml;

fn partition() -> Vec<u8> {
    r#"<score-partwise version="4.0">
  <part-list>
    <score-part id="P1"><part-name>Haut</part-name></score-part>
    <score-part id="P2"><part-name>Basse</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>4</divisions>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>16</duration><type>whole</type></note>
    </measure>
  </part>
  <part id="P2">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>F</sign><line>4</line></clef>
      </attributes>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note>
      <note>
        <pitch><step>A</step><octave>3</octave></pitch><duration>2</duration><type>quarter</type>
        <lyric number="1"><syllabic>single</syllabic><text>6</text></lyric>
      </note>
      <note>
        <pitch><step>A</step><octave>2</octave></pitch><duration>1</duration><type>eighth</type>
        <lyric number="1"><syllabic>single</syllabic><text>6</text><elision> </elision><syllabic>single</syllabic><text>5</text></lyric>
      </note>
      <note>
        <pitch><step>G</step><octave>2</octave></pitch><duration>1</duration><type>eighth</type>
        <lyric number="1"><syllabic>single</syllabic><text /><elision> </elision><syllabic>single</syllabic><text>3</text></lyric>
      </note>
    </measure>
  </part>
</score-partwise>"#
        .as_bytes()
        .to_vec()
}

#[test]
fn divisions_de_la_deuxieme_partie_sont_utilisees() {
    let score = read_musicxml(&partition()).expect("lecture");
    let track = Track::new(score.parts[1].staves[0], 0);
    let elements: Vec<_> = score.measures[0]
        .segments
        .iter()
        .filter(|segment| segment.kind == SegmentType::ChordRest)
        .filter_map(|segment| segment.chord_rest(track))
        .collect();
    assert_eq!(elements.len(), 4, "aucun silence de remplissage");
    for element in &elements {
        assert!(
            element
                .ticks
                .is_none_or(|ticks| ticks == element.duration.ticks()),
            "la durée sonore doit suivre la figure : {:?} / {:?}",
            element.ticks,
            element.duration.ticks()
        );
        assert!(
            !matches!(element.kind, ChordRestKind::Rest(_)),
            "pas de silence invisible inséré"
        );
    }
}

#[test]
fn texte_de_lyric_avec_elision_est_concatene() {
    let score = read_musicxml(&partition()).expect("lecture");
    let track = Track::new(score.parts[1].staves[0], 0);
    let lyrics: Vec<_> = score.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.chord_rest(track))
        .flat_map(|element| element.lyrics.iter().map(|lyric| lyric.text.clone()))
        .collect();
    assert_eq!(lyrics, vec!["6", "6\u{a0}5", "\u{a0}3"]);
}

#[test]
fn aller_retour_ne_double_pas_les_notes_de_la_basse() {
    let score = read_musicxml(&partition()).expect("lecture");
    let document = export_musicxml(&score).expect("écriture");
    let parties: Vec<_> = document.split("<part id=").skip(1).collect();
    assert_eq!(parties.len(), 2);
    assert_eq!(parties[1].matches("<note>").count(), 4, "{}", parties[1]);
    assert_eq!(parties[1].matches("<lyric").count(), 3);
    assert!(
        !parties[1].contains("<note print-object=\"no\">"),
        "aucun silence caché"
    );
    // Le silence de remplissage n'existe plus : les huit divisions de la
    // mesure sont exactement couvertes par les quatre notes.
    assert!(!parties[1].contains("<forward"));
    assert!(!parties[1].contains("<backup"));
}

/// Garde contre une régression silencieuse sur la première passe : la durée
/// globale de la mesure est calculée avec les divisions de sa partie.
#[test]
fn longueur_de_mesure_independante_des_divisions() {
    let score = read_musicxml(&partition()).expect("lecture");
    assert_eq!(score.measures[0].len, scoretk_core::model::Fraction::ONE);
    let track = Track::new(score.parts[1].staves[0], 0);
    let has_hidden_rest = score.measures[0].segments.iter().any(|segment| {
        segment
            .element(track)
            .and_then(SegmentItem::as_chord_rest)
            .and_then(|element| element.rest_ref())
            .is_some_and(|rest| !rest.visible)
    });
    assert!(!has_hidden_rest);
}

/// L'attribut `smufl` d'une élision choisit un glyphe, ce n'est pas du texte
/// chanté : une élision vide reste un espace insécable, même avec `smufl`.
#[test]
fn elision_smufl_est_un_glyphe_pas_du_texte() {
    let xml = r#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>1</divisions>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note>
        <pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type>
        <lyric number="1"><syllabic>single</syllabic><text>6</text><elision smufl="lyricsElision"/><syllabic>single</syllabic><text>5</text></lyric>
      </note>
    </measure>
  </part>
</score-partwise>"#;
    let score = read_musicxml(xml.as_bytes()).expect("lecture");
    let track = Track::new(score.parts[0].staves[0], 0);
    let text = score.measures[0]
        .segments
        .iter()
        .filter_map(|segment| segment.chord_rest(track))
        .flat_map(|element| element.lyrics.iter().map(|lyric| lyric.text.as_str()))
        .next()
        .expect("une syllabe");
    assert_eq!(
        text, "6\u{a0}5",
        "le nom du glyphe SMuFL n'est pas du texte"
    );
}
