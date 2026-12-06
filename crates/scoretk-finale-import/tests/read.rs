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
