// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original : mesure non bloquante sur un corpus externe,
// fourni par `SCORETK_FINALE_CORPUS_DIR` (jamais versionné).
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

use std::fs;

use scoretk_finale_import::read_musx;

#[test]
fn measure_external_corpus() {
    let Ok(directory) = std::env::var("SCORETK_FINALE_CORPUS_DIR") else {
        return;
    };
    let mut paths: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "musx")
        })
        .collect();
    paths.sort();
    println!("fichier|parties|portees|mesures|notes|silences|paroles|n-olets");
    for path in paths {
        let bytes = fs::read(&path).unwrap();
        let result = read_musx(&bytes);
        let name = path.file_name().unwrap().to_string_lossy();
        match result {
            Ok(score) => {
                let notes = score.notes.len();
                let rests = score
                    .measures
                    .iter()
                    .flat_map(|measure| &measure.segments)
                    .flat_map(|segment| segment.elements().iter().flatten())
                    .filter_map(|item| item.as_chord_rest())
                    .filter(|rest| rest.is_rest())
                    .count();
                let lyrics: usize = score
                    .measures
                    .iter()
                    .flat_map(|measure| &measure.segments)
                    .flat_map(|segment| segment.elements().iter().flatten())
                    .filter_map(|item| item.as_chord_rest())
                    .map(|rest| rest.lyrics.len())
                    .sum();
                println!(
                    "{}|{}|{}|{}|{}|{}|{}|{}",
                    name,
                    score.parts.len(),
                    score.staves.len(),
                    score.measures.len(),
                    notes,
                    rests,
                    lyrics,
                    score.tuplets.len()
                );
            }
            Err(error) => println!("{}|ERREUR|{}", name, error),
        }
    }
}
