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

fn capx() -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut output));
        zip.start_file("score.xml", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, SCORE.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    output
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
