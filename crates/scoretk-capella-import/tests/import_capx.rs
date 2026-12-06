// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : partition CapXML minimale écrite pour ce test,
// dans le domaine public (CC0-1.0).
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

//! Lecture d'une partition CapXML 2.0 minimale : deux mesures, paroles,
//! armure et indication de mesure.

use std::io::Cursor;

use scoretk_capella_import::read_capx;
use scoretk_core::model::{StaffId, Track};
use zip::{write::SimpleFileOptions, ZipWriter};

const SCORE: &str = include_str!("data/minimal.score.xml");

fn zip_xml(xml: &str) -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut output));
        zip.start_file("score.xml", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, xml.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    output
}

fn capx() -> Vec<u8> {
    zip_xml(SCORE)
}

/// `capella3` est une police de symboles : `p` et `f` sont des nuances, pas
/// des textes (`format-ref/capella.md` §7). Les dessins à portée donnent des
/// spanners dont l'étendue vient du `<basic noteRange>`.
#[test]
fn reads_dynamics_texts_and_spanners() {
    use scoretk_core::model::Annotation;

    let score =
        read_capx(&zip_xml(include_str!("data/dynamics.score.xml"))).expect("CapXML valide");
    assert_eq!(score.notes.len(), 5);
    assert_eq!(score.measures.len(), 2);
    assert_eq!(
        score.measures[1].end_bar_line,
        scoretk_core::model::BarLineType::EndRepeat
    );
    assert_eq!(score.spanners.len(), 4);
    let annotations: Vec<&Annotation> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.annotations_on(Track::new(StaffId::from_index(0), 0)))
        .collect();
    assert_eq!(
        annotations
            .iter()
            .filter(|annotation| matches!(annotation, Annotation::Dynamic(_)))
            .count(),
        2
    );
    assert_eq!(
        annotations
            .iter()
            .filter(|annotation| matches!(annotation, Annotation::StaffText(_)))
            .count(),
        1
    );
    assert!(score.notes.iter().any(|note| note.tie_forward.is_some()));
}

/// Les huit codes `readCapxArticulation` (`capxml.cpp:360-383`) sont
/// convertis en articulations du modèle, sans perte.
#[test]
fn reads_all_eight_articulation_codes() {
    use scoretk_core::model::ArticulationType;

    let score =
        read_capx(&zip_xml(include_str!("data/articulations.score.xml"))).expect("CapXML valide");
    let kinds: Vec<ArticulationType> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .filter_map(|segment| segment.chord_rest(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|chord_rest| chord_rest.chord_ref())
        .flat_map(|chord| chord.articulations.iter())
        .map(|articulation| articulation.kind.clone())
        .collect();
    assert_eq!(
        kinds,
        vec![
            ArticulationType::Staccato,
            ArticulationType::Tenuto,
            ArticulationType::Portato,
            ArticulationType::Staccatissimo,
            ArticulationType::Accent,
            ArticulationType::Marcato,
            ArticulationType::SoftAccent,
            ArticulationType::Stress,
        ]
    );
    assert_eq!(score.report.lost(scoretk_core::model::Layers::EVENTS), 0);
}

/// `<system tempo="80 0 84.3">` est une liste de BPM pour les reprises
/// successives : elle est conservée intégralement dans un `Tempo` du modèle.
#[test]
fn reads_system_tempo_into_the_model() {
    use scoretk_core::model::Annotation;

    let score =
        read_capx(&zip_xml(include_str!("data/tempo-metadata.score.xml"))).expect("CapXML valide");
    let tempos: Vec<&scoretk_core::model::Tempo> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.annotations_on(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|annotation| match annotation {
            Annotation::Tempo(tempo) => Some(tempo),
            _ => None,
        })
        .collect();
    assert_eq!(tempos.len(), 1);
    assert_eq!(tempos[0].text.plain(), "80 0 84.3");
    assert_eq!(tempos[0].beats_per_second, Some(80.0 / 60.0));
}

/// `prolong` ne doit pas être réduit avec le ratio : les nombres affichés
/// du n-olet portent le dénominateur non réduit (3/4 au lieu de 3/4 réduit).
#[test]
fn reads_prolonged_tuplet_without_ambiguity() {
    let score =
        read_capx(&zip_xml(include_str!("data/tuplet-prolong.score.xml"))).expect("CapXML valide");
    assert_eq!(score.tuplets.len(), 1);
    let tuplet = &score.tuplets[0];
    assert_eq!(tuplet.displayed_numbers(), (3, 4));
    assert_eq!(tuplet.ratio, scoretk_core::model::Fraction::new(3, 4));
}

/// `SetCapGraceDuration` (`capella.cpp:119-155`) infère le type : barres de
/// trémolo = acciaccature, `postGrace` = ornement après, sinon appoggiature.
#[test]
fn infers_grace_types_exactly() {
    use scoretk_core::model::GraceType;

    let score =
        read_capx(&zip_xml(include_str!("data/graces-advanced.score.xml"))).expect("CapXML valide");
    let kinds: Vec<Option<GraceType>> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .filter_map(|segment| segment.chord_rest(Track::new(StaffId::from_index(0), 0)))
        .filter_map(|chord_rest| chord_rest.chord_ref())
        .flat_map(|chord| chord.grace_chords.iter())
        .map(|grace| grace.chord.grace)
        .collect();
    assert_eq!(
        kinds,
        vec![
            Some(GraceType::Acciaccatura),
            Some(GraceType::Appoggiatura),
            Some(GraceType::Grace16After),
        ]
    );
}

/// `@display` de `<alter>` porte l'altération explicite : `force` (utilisateur),
/// `suppress` (invisible) et `parenth` (entre parenthèses).
#[test]
fn reads_explicit_accidental_display() {
    use scoretk_core::model::AccidentalType;

    let score =
        read_capx(&zip_xml(include_str!("data/alterations.score.xml"))).expect("CapXML valide");
    let displays: Vec<Option<(AccidentalType, bool, bool, bool)>> = score
        .notes
        .iter()
        .map(|note| {
            note.accidental.as_ref().map(|accidental| {
                (
                    accidental.kind,
                    accidental.visible,
                    accidental.user,
                    accidental.parentheses,
                )
            })
        })
        .collect();
    assert_eq!(
        displays,
        vec![
            Some((AccidentalType::Sharp, true, true, false)),
            Some((AccidentalType::Flat, false, false, false)),
            Some((AccidentalType::Natural, true, false, true)),
            None,
        ]
    );
}

/// Le schéma CapXML n'a pas de champs dédiés au titre ou au parolier : sa
/// convention réversible est `keywords` → titre, `comment` → parolier,
/// `author` → compositeur et `encodingSoftware` → version source.
#[test]
fn reads_info_into_score_metadata() {
    let score =
        read_capx(&zip_xml(include_str!("data/tempo-metadata.score.xml"))).expect("CapXML valide");
    assert_eq!(score.metadata.composer, "Ada Composer");
    assert_eq!(score.metadata.work_title, "Spring Song");
    assert_eq!(score.metadata.lyricist, "Lyrics by Bea Poet");
    assert_eq!(score.metadata.msc_version, "capella 10");
}

#[test]
fn reads_notes_measures_and_lyrics() {
    let score = read_capx(&capx()).expect("CapXML valide");
    assert_eq!(score.notes.len(), 4, "quatre têtes de note");
    assert_eq!(
        score.measures.len(),
        2,
        "deux mesures séparées par une barre"
    );
    let syllables: Vec<&str> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .filter_map(|segment| segment.chord_rest(Track::new(StaffId::from_index(0), 0)))
        .flat_map(|rest| rest.lyrics.iter())
        .map(|lyric| lyric.text.as_str())
        .collect();
    assert_eq!(syllables, ["Sa", "lu"]);
}
