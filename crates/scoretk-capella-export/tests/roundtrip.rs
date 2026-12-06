// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'aller-retour sur des partitions CapXML
// de test écrites pour scoretk (CC0-1.0).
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

//! Aller-retour CapXML → modèle → CapXML → modèle.

use std::io::Cursor;

use scoretk_capella_export::write_capx;
use scoretk_capella_import::read_capx;
use scoretk_core::model::{Annotation, Score, StaffId, Track};
use zip::{write::SimpleFileOptions, ZipWriter};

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

fn statistics(score: &Score) -> (Vec<u8>, Vec<String>, usize, usize, usize) {
    let track = Track::new(StaffId::from_index(0), 0);
    let mut pitches = Vec::new();
    let mut words = Vec::new();
    let mut dynamics = 0;
    for measure in &score.measures {
        for segment in &measure.segments {
            for annotation in segment.annotations_on(track) {
                if matches!(annotation, Annotation::Dynamic(_)) {
                    dynamics += 1;
                }
            }
            if let Some(chord_rest) = segment.chord_rest(track) {
                words.extend(chord_rest.lyrics.iter().map(|lyric| lyric.text.clone()));
                if let Some(chord) = chord_rest.chord_ref() {
                    pitches.extend(chord.notes.iter().map(|id| score.note(*id).pitch));
                }
            }
        }
    }
    (
        pitches,
        words,
        dynamics,
        score.measures.len(),
        score.spanners.len(),
    )
}

fn roundtrip(xml: &str) -> Score {
    let original = read_capx(&zip_xml(xml)).expect("import initial");
    let bytes = write_capx(&original).expect("écriture CapXML");
    read_capx(&bytes).expect("relecture CapXML")
}

/// XML CapXML produit par l'écrivain, pour vérifier les attributs écrits.
fn written_xml(xml: &str) -> String {
    let original = read_capx(&zip_xml(xml)).expect("import initial");
    let bytes = write_capx(&original).expect("écriture CapXML");
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("archive écrite");
    let mut file = archive.by_index(0).expect("premier fichier de l'archive");
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text).expect("lecture du score.xml");
    text
}

#[test]
fn roundtrip_keeps_notes_lyrics_and_measures() {
    let original = read_capx(&zip_xml(include_str!(
        "../../scoretk-capella-import/tests/data/minimal.score.xml"
    )))
    .unwrap();
    let rewritten = roundtrip(include_str!(
        "../../scoretk-capella-import/tests/data/minimal.score.xml"
    ));
    assert_eq!(statistics(&original), statistics(&rewritten));
    assert_eq!(original.notes.len(), rewritten.notes.len());
}

#[test]
fn roundtrip_keeps_explicit_accidentals() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/alterations.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    let displays = |score: &Score| {
        score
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
            .collect::<Vec<_>>()
    };
    use scoretk_core::model::AccidentalType;
    let expected = vec![
        Some((AccidentalType::Sharp, true, true, false)),
        Some((AccidentalType::Flat, false, false, false)),
        Some((AccidentalType::Natural, true, false, true)),
        None,
    ];
    assert_eq!(displays(&original), expected);
    assert_eq!(displays(&rewritten), expected);
}

#[test]
fn roundtrip_keeps_prolong_flag() {
    use scoretk_capella_export::write_capx;

    let xml = include_str!("../../scoretk-capella-import/tests/data/tuplet-prolong.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let bytes = write_capx(&original).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut entry = archive.by_name("score.xml").unwrap();
    let mut written = String::new();
    std::io::Read::read_to_string(&mut entry, &mut written).unwrap();
    assert!(written.contains("prolong=\"true\""), "{written}");
    let rewritten = read_capx(&bytes).unwrap();
    assert_eq!(original.tuplets.len(), rewritten.tuplets.len());
    assert_eq!(
        original.tuplets[0].displayed_numbers(),
        rewritten.tuplets[0].displayed_numbers()
    );
    assert_eq!(original.tuplets[0].ratio, rewritten.tuplets[0].ratio);
}

/// Une portée sans nom dans la source doit rester sans nom : l'écrivain ne
/// doit pas inventer `Staff1`, sinon l'export MusicXML diffère de c1.
#[test]
fn roundtrip_keeps_empty_staff_names_empty() {
    use scoretk_capella_export::write_capx;

    let xml = include_str!("../../scoretk-capella-import/tests/data/empty-names.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    assert!(original.parts[0].long_name.is_empty());
    assert!(original.parts[0].short_name.is_empty());

    let bytes = write_capx(&original).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut entry = archive.by_name("score.xml").unwrap();
    let mut written = String::new();
    std::io::Read::read_to_string(&mut entry, &mut written).unwrap();
    assert!(written.contains("name=\"\" abbrev=\"\""), "{written}");
    assert!(!written.contains("<name>Staff1</name>"), "{written}");

    let rewritten = read_capx(&bytes).unwrap();
    assert!(rewritten.parts[0].long_name.is_empty());
    assert!(rewritten.parts[0].short_name.is_empty());
    assert!(rewritten.parts[0].instrument.long_name.is_empty());
}

#[test]
fn roundtrip_keeps_info_metadata() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/tempo-metadata.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    let metadata = |score: &Score| {
        (
            score.metadata.composer.clone(),
            score.metadata.work_title.clone(),
            score.metadata.lyricist.clone(),
            score.metadata.msc_version.clone(),
        )
    };
    assert_eq!(
        metadata(&original),
        (
            "Ada Composer".to_owned(),
            "Spring Song".to_owned(),
            "Lyrics by Bea Poet".to_owned(),
            "capella 10".to_owned(),
        )
    );
    assert_eq!(metadata(&rewritten), metadata(&original));
}

#[test]
fn roundtrip_keeps_system_tempo() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/tempo-metadata.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    let tempos = |score: &Score| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments.iter())
            .flat_map(|segment| segment.annotations_on(Track::new(StaffId::from_index(0), 0)))
            .filter_map(|annotation| match annotation {
                Annotation::Tempo(tempo) => Some(tempo.text.plain().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(tempos(&original), vec!["80 0 84.3".to_owned()]);
    assert_eq!(tempos(&rewritten), tempos(&original));
}

#[test]
fn roundtrip_keeps_all_articulation_codes() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/articulations.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    let articulations = |score: &Score| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments.iter())
            .filter_map(|segment| segment.chord_rest(Track::new(StaffId::from_index(0), 0)))
            .filter_map(|chord_rest| chord_rest.chord_ref())
            .flat_map(|chord| {
                chord
                    .articulations
                    .iter()
                    .map(|articulation| articulation.kind.clone())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(articulations(&original), articulations(&rewritten));
    assert_eq!(articulations(&rewritten).len(), 8);
}

#[test]
fn roundtrip_keeps_inferred_grace_types() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/graces-advanced.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    let kinds = |score: &Score| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments.iter())
            .filter_map(|segment| segment.chord_rest(Track::new(StaffId::from_index(0), 0)))
            .filter_map(|chord_rest| chord_rest.chord_ref())
            .flat_map(|chord| chord.grace_chords.iter())
            .map(|grace| (grace.chord.grace, grace.duration))
            .collect::<Vec<_>>()
    };
    use scoretk_core::model::GraceType;
    let expected = vec![
        (
            Some(GraceType::Acciaccatura),
            scoretk_core::model::Duration::eighth(),
        ),
        (
            Some(GraceType::Appoggiatura),
            scoretk_core::model::Duration::eighth(),
        ),
        (
            Some(GraceType::Grace16After),
            scoretk_core::model::Duration::new(scoretk_core::model::DurationType::Sixteenth),
        ),
    ];
    assert_eq!(kinds(&original), expected);
    assert_eq!(kinds(&rewritten), expected);
}

#[test]
fn roundtrip_keeps_grace_notes() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/grace.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    assert_eq!(original.notes.len(), rewritten.notes.len());
    let grace_count = |score: &Score| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments.iter())
            .flat_map(|segment| segment.iter_elements())
            .filter_map(|(_, item)| item.as_chord_rest())
            .filter_map(|chord_rest| chord_rest.chord_ref())
            .map(|chord| chord.grace_chords.len())
            .sum::<usize>()
    };
    assert_eq!(grace_count(&original), 1);
    assert_eq!(grace_count(&rewritten), 1);
    assert_eq!(statistics(&original).0, statistics(&rewritten).0);
}

#[test]
fn roundtrip_keeps_dynamics_ties_and_spanners() {
    let xml = include_str!("../../scoretk-capella-import/tests/data/dynamics.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);
    assert_eq!(statistics(&original), statistics(&rewritten));
    assert!(rewritten
        .notes
        .iter()
        .any(|note| note.tie_forward.is_some()));
    assert!(rewritten.notes.iter().any(|note| note.tie_back.is_some()));
}

/// Le format CapXML porte la mise en page : le lecteur la met dans `StyleSettings`,
/// `Measure::line_break` et `Engraving::credits`. L'écrivain doit rendre ces
/// données en retour (§ « Mise en page » de `docs/agents/capella.md`).
#[test]
fn roundtrip_keeps_page_layout_system_breaks_texts_and_hairpins() {
    use scoretk_core::model::{Annotation, CreditStyle, HairpinType, SpannerType};

    let xml = include_str!("../../scoretk-capella-import/tests/data/layout.score.xml");
    let original = read_capx(&zip_xml(xml)).unwrap();
    let rewritten = roundtrip(xml);

    let layout = |score: &Score| {
        let style = &score.engraving.style;
        (
            (style.page_width_in * 10000.0).round() as i64,
            (style.page_height_in * 10000.0).round() as i64,
            (style.page_odd_left_margin_in * 100000.0).round() as i64,
            (style.page_odd_top_margin_in * 100000.0).round() as i64,
            style.spatium_mm,
            style.small_staff_mag,
            style.min_system_distance_sp,
            style.frame_system_distance_sp,
            style.staff_distance_sp,
            style.akkolade_distance_sp,
            style.first_system_indentation_sp,
        )
    };
    assert_eq!(layout(&original), layout(&rewritten));

    let breaks = |score: &Score| {
        score
            .measures
            .iter()
            .enumerate()
            .filter_map(|(index, measure)| measure.line_break.then_some(index))
            .collect::<Vec<_>>()
    };
    // Le second système porte `@pageBreak` : sa dernière mesure finit aussi
    // un système, comme le veut `Measure::set_page_break`.
    assert_eq!(breaks(&original), vec![1, 2]);
    assert_eq!(breaks(&rewritten), breaks(&original));

    let page_breaks = |score: &Score| {
        score
            .measures
            .iter()
            .enumerate()
            .filter_map(|(index, measure)| measure.page_break.then_some(index))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        page_breaks(&original),
        vec![2],
        "@pageBreak du second système"
    );
    assert_eq!(page_breaks(&rewritten), page_breaks(&original));
    assert!(
        written_xml(xml).contains(r#"pageBreak="true""#),
        "l'écrivain doit conserver l'attribut @pageBreak"
    );

    let credits = |score: &Score| {
        score
            .engraving
            .credits
            .iter()
            .map(|credit| (credit.style.clone(), credit.text.plain().to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(credits(&original).len(), 3);
    assert_eq!(credits(&rewritten), credits(&original));
    assert!(credits(&rewritten)
        .iter()
        .any(|(style, _)| *style == CreditStyle::Title));

    let track = Track::new(StaffId::from_index(0), 0);
    let texts = |score: &Score| {
        score
            .measures
            .iter()
            .flat_map(|measure| measure.segments.iter())
            .flat_map(|segment| segment.annotations_on(track))
            .filter_map(|annotation| match annotation {
                Annotation::StaffText(text) => Some(text.text.plain().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&original), vec!["first".to_owned()]);
    assert_eq!(texts(&rewritten), texts(&original));

    let hairpins = |score: &Score| {
        score
            .spanners
            .iter()
            .filter(|spanner| matches!(spanner.kind, SpannerType::Hairpin(_)))
            .map(|spanner| match spanner.kind {
                SpannerType::Hairpin(HairpinType::Diminuendo) => "decresc",
                _ => "cresc",
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(hairpins(&original), vec!["decresc"]);
    assert_eq!(hairpins(&rewritten), hairpins(&original));
}
