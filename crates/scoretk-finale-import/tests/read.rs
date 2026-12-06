// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original.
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

mod common;

use scoretk_core::model::{Annotation, ChordRestKind, LyricsSyllabic, SegmentType};
use scoretk_finale_import::read_musx;

use common::musx_from_xml;

#[test]
fn reads_score_from_fixture() {
    let musx = musx_from_xml(&common::fixture_xml());
    let score = read_musx(&musx).unwrap();

    assert_eq!(score.metadata.work_title, "Test Finale");
    assert_eq!(score.metadata.composer, "Test Composer");
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.staves.len(), 1);
    assert_eq!(score.parts[0].long_name, "Violin");
    assert_eq!(score.parts[0].short_name, "Vln");
    assert_eq!(score.measures.len(), 2);
    assert_eq!(
        score.measures[0].end_bar_line,
        scoretk_core::model::BarLineType::Normal
    );
    assert_eq!(
        score.measures[1].end_bar_line,
        scoretk_core::model::BarLineType::End
    );

    assert_eq!(score.notes.len(), 3);
    assert_eq!(score.notes[0].pitch, 60);
    assert_eq!(score.notes[1].pitch, 64);
    assert!(score.notes[0].is_tie_start());
    assert!(score.notes[2].is_tie_stop());
    assert_eq!(
        score.notes[0].tie_forward,
        Some(scoretk_core::model::NoteId::from_index(2))
    );
    assert_eq!(
        score.notes[2].tie_back,
        Some(scoretk_core::model::NoteId::from_index(0))
    );

    let first = score.measures[0]
        .segments_of_type(SegmentType::ChordRest)
        .next()
        .unwrap();
    let chord = first
        .chord_rest(scoretk_core::model::Track::new(score.staves[0].id, 0))
        .unwrap();
    assert_eq!(chord.lyrics.len(), 1);
    assert_eq!(chord.lyrics[0].text, "Kyrie");
    assert_eq!(chord.lyrics[0].syllabic, LyricsSyllabic::Single);
    match &chord.kind {
        ChordRestKind::Chord(value) => assert_eq!(value.notes.len(), 2),
        ChordRestKind::Rest(_) => panic!("attendu un accord"),
    }
    assert!(score.measures[0]
        .segments_of_type(SegmentType::HeaderClef)
        .next()
        .is_some());
    assert!(score.measures[0]
        .segments_of_type(SegmentType::KeySig)
        .next()
        .is_some());

    let dynamic = score.measures[0]
        .segments_of_type(SegmentType::TimeTick)
        .flat_map(|segment| segment.annotations.iter())
        .find_map(|annotation| match &annotation.annotation {
            Annotation::Dynamic(value) => Some(value.text.as_str()),
            _ => None,
        });
    assert_eq!(dynamic, Some("mf"));
}

#[test]
fn rejects_non_musx_bytes() {
    assert!(read_musx(b"not a zip").is_err());
}

#[test]
fn reads_corpus_when_available() {
    let Ok(path) = std::env::var("SCORETK_FINALE_CORPUS") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = read_musx(&bytes).unwrap();
    println!(
        "parts={} staves={} measures={} notes={}",
        score.parts.len(),
        score.staves.len(),
        score.measures.len(),
        score.notes.len()
    );
    assert!(!score.parts.is_empty());
    assert!(!score.measures.is_empty());
}

#[test]
fn reference_corelli_counts_are_reproduced_measure_by_measure() {
    let Ok(path) = std::env::var("SCORETK_FINALE_CORPUS") else {
        return;
    };
    let Ok(reference) = std::env::var("SCORETK_FINALE_REFERENCE_XML") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = read_musx(&bytes).unwrap();
    // Comparaison des comptages du modèle pivot avec l'export Finale de
    // référence, mesure par mesure et par partie.
    fn note_count(element: &scoretk_xml_common::Element) -> usize {
        usize::from(element.name == "note") + element.children.iter().map(note_count).sum::<usize>()
    }
    let reference_text = std::fs::read(reference).unwrap();
    let root = scoretk_xml_common::parse(&reference_text).unwrap();
    let mut parts: Vec<Vec<usize>> = root
        .children_named("part")
        .map(|part| part.children_named("measure").map(note_count).collect())
        .collect();
    // L'export Finale de référence a trois parties ; l'oracle musx2mxl, comme
    // le lecteur, regroupe les portées 1 et 2 de l'accolade de piano en une
    // seule partie (157 notes = 80 + 77).
    if parts.len() == 3 && score.parts.len() == 2 {
        let second = parts.remove(1);
        for (index, count) in second.into_iter().enumerate() {
            parts[0][index] += count;
        }
    }
    assert_eq!(parts.len(), score.parts.len());
    for (part_index, measures) in parts.iter().enumerate() {
        assert_eq!(measures.len(), score.measures.len());
        for (measure_index, expected) in measures.iter().enumerate() {
            let found: usize = score.parts[part_index]
                .staves
                .iter()
                .map(|&staff| {
                    score.measures[measure_index]
                        .segments_of_type(scoretk_core::model::SegmentType::ChordRest)
                        .filter_map(|segment| {
                            segment.chord_rest(scoretk_core::model::Track::new(staff, 0))
                        })
                        .count()
                })
                .sum();
            assert_eq!(
                found,
                *expected,
                "P{} mesure {}",
                part_index + 1,
                measure_index + 1
            );
        }
    }
}

#[test]
fn empty_staff_gets_a_full_measure_rest() {
    let xml = r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <partDef cmper="2"><partOrder>1</partOrder><defaultNameStaff>2</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <staffSpec cmper="2"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <instUsed cmper="0" inci="0" part="2"><inst>2</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
      <gfhold cmper1="2" cmper2="1"><clefID>0</clefID></gfhold>
    </details><entries>
      <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#;
    let score = read_musx(&musx_from_xml(xml)).unwrap();
    assert_eq!(score.staves.len(), 2);
    let staff2 = score.staves[1].id;
    let rests: Vec<_> = score.measures[0]
        .segments_of_type(scoretk_core::model::SegmentType::ChordRest)
        .filter_map(|segment| segment.chord_rest(scoretk_core::model::Track::new(staff2, 0)))
        .collect();
    assert_eq!(
        rests.len(),
        1,
        "portée vide : un silence de mesure entier attendu"
    );
    assert!(rests[0].is_full_measure_rest());
}

#[test]
fn part_view_staff_is_ignored_and_leaves_a_full_measure_rest() {
    // musx2mxl n'exporte pas les entrées de la portée virtuelle 32767 : pour
    // ce type de fichier il écrit un silence de mesure entier sur la portée 1.
    let xml = r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="0"><partOrder>0</partOrder></partDef>
      <partDef cmper="1"><partOrder>1</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <staffSpec cmper="32767"><customStaff/><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="65400" inci="0" part="1" shared="false"><inst>32767</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>4</endEntry></frameSpec>
    </others><details>
      <gfhold cmper1="32767" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
    </details><entries>
      <entry entnum="1" next="2"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>6</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="2" next="3"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>6</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="3" next="4"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>6</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="4" next="0"><dura>1024</dura><numNotes>1</numNotes><isNote/><note id="1"><harmLev>6</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#;
    let score = read_musx(&musx_from_xml(xml)).unwrap();
    assert_eq!(score.notes.len(), 0, "la vue de partie n'est pas exportée");
    let staff = score.staves[0].id;
    let rest = score.measures[0]
        .segments_of_type(scoretk_core::model::SegmentType::ChordRest)
        .find_map(|segment| segment.chord_rest(scoretk_core::model::Track::new(staff, 0)))
        .unwrap();
    assert!(rest.is_full_measure_rest());
}
