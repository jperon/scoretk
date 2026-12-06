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

fn layout_score() -> scoretk_core::model::Score {
    read_capx(&zip_xml(include_str!("data/layout.score.xml"))).expect("CapXML valide")
}

/// `CapXML-5.4.0.xsd`, type `Pages` : `paperSize`, `paperSizeX/Y` et les quatre
/// marges sont des `Millimeter`, `landscape` inverse largeur/hauteur. Le pivot
/// porte ces valeurs en pouces dans `StyleSettings` (`style.rs`).
#[test]
fn reads_page_size_and_margins_into_the_style() {
    let score = layout_score();
    let style = &score.engraving.style;
    assert!(
        (style.page_width_in - 11.0).abs() < 0.01,
        "Letter en paysage"
    );
    assert!((style.page_height_in - 8.5).abs() < 0.01);
    assert!((style.page_odd_left_margin_in - 20.0 / 25.4).abs() < 1e-6);
    assert!((style.page_odd_top_margin_in - 15.0 / 25.4).abs() < 1e-6);
    assert!((style.page_odd_right_margin_in - 25.0 / 25.4).abs() < 1e-6);
    assert!((style.page_odd_bottom_margin_in - 18.0 / 25.4).abs() < 1e-6);
    assert!((style.page_even_left_margin_in - 20.0 / 25.4).abs() < 1e-6);
}

/// `capxLayoutDistances` (`capxml.cpp:1228-1244`) lit `staffLines/@normal`
/// (millimètres) et `staffLines/@small`, et `convertCapella`
/// (`capella.cpp:1189-1191`) en tire `Spatium` et `smallStaffMag`. Les
/// distances `systems/@between` et `staffLayout/distances` sont en unités
/// « staffline distance » (`xsd:Gap` du schéma) : le pivot les porte dans
/// `StyleSettings` (`style.rs`).
#[test]
fn reads_staff_and_system_distances_into_the_style() {
    let score = layout_score();
    let style = &score.engraving.style;
    assert_eq!(style.spatium_mm, 2.0);
    assert!((style.small_staff_mag - 0.55).abs() < 1e-9);
    assert_eq!(style.min_system_distance_sp, 11.0);
    assert_eq!(style.frame_system_distance_sp, 8.0);
    assert_eq!(style.staff_distance_sp, 9.0);
    assert_eq!(style.akkolade_distance_sp, 5.0);
}

/// `convertCapella` (`capella.cpp:1363-1383`) pose un `LayoutBreak::LINE` à la
/// fin de chaque `CapSystem`. `@pageBreak` (`xsd:253`) distingue le système qui
/// termine une page : le pivot porte alors `Measure::page_break`, qui implique
/// le saut de système.
#[test]
fn reads_system_and_page_breaks() {
    let score = layout_score();
    assert_eq!(score.measures.len(), 3);
    assert!(score.measures[1].line_break, "deux systèmes dans la source");
    assert!(!score.measures[0].line_break);
    assert!(!score.measures[1].page_break);
    assert!(score.measures[2].page_break, "@pageBreak du second système");
    assert!(
        score.measures[2].line_break,
        "une page se termine aussi par un système"
    );
    assert_eq!(
        score.engraving.style.first_system_indentation_sp, 3.0,
        "system/@leftIndent du premier système"
    );
}

/// `readCapxDrawObjectArray` (`capxml.cpp:759-765`) lit `<text>` et ignore
/// `<richText>`. Un `<text>` ancré à une page devient un titre/compositeur/
/// parolier selon `align` (`capella.cpp:1293-1335`) ; ancré à une durée, il
/// devient un `StaffText` (`capella.cpp:280-330`).
#[test]
fn reads_page_texts_as_credits_and_chord_texts_as_staff_text() {
    use scoretk_core::model::{Annotation, CreditStyle};

    let score = layout_score();
    let styles: Vec<_> = score
        .engraving
        .credits
        .iter()
        .map(|credit| credit.style.clone())
        .collect();
    assert_eq!(
        styles,
        vec![
            CreditStyle::Title,
            CreditStyle::Composer,
            CreditStyle::Lyricist
        ]
    );
    assert_eq!(score.engraving.credits[0].text.plain(), "Layout Title");
    assert_eq!(score.engraving.credits[1].text.plain(), "Layout Composer");
    let track = Track::new(StaffId::from_index(0), 0);
    let mut staff_texts = Vec::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            for annotation in segment.annotations_on(track) {
                if let Annotation::StaffText(text) = annotation {
                    staff_texts.push(text.text.plain().to_owned());
                }
            }
        }
    }
    assert_eq!(staff_texts, vec!["first".to_owned()]);
}

/// `<wedge decrescendo>` est un soufflet (`capxml.cpp:783-787`,
/// `capella.cpp:1101-1130`) ; `<richText>` n'a pas de contenu inline dans le
/// schéma (`RichText` : `file`, `fileHtml`, `textFormat`, géométrie) et est
/// signalé comme perte, pas confondu avec un texte lu.
#[test]
fn reads_decrescendo_and_reports_unreadable_rich_text() {
    use scoretk_core::model::{HairpinType, Layers, SpannerType};

    let score = layout_score();
    assert!(score
        .spanners
        .iter()
        .any(|spanner| matches!(spanner.kind, SpannerType::Hairpin(HairpinType::Diminuendo))));
    assert!(score
        .spanners
        .iter()
        .any(|spanner| matches!(spanner.kind, SpannerType::Volta)));
    let rich = score
        .report
        .losses
        .iter()
        .filter(|loss| loss.item.contains("richText"))
        .count();
    assert_eq!(rich, 2, "une ancrée à la page, une ancrée à une durée");
    assert!(score.report.lost(Layers::ENGRAVING) > 0);
}
