// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : mesure de l'aller-retour CapXML.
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

//! `cargo run -p scoretk-capella-export --example roundtrip -- in.capx out.capx`

use std::path::Path;

use scoretk_capella_export::write_capx;
use scoretk_capella_import::read_capx;
use scoretk_core::model::Track;

#[derive(Default, Debug)]
struct Stats {
    notes: usize,
    measures: usize,
    chords: usize,
    lyrics: usize,
    rests: usize,
    durations: usize,
    pitches: Vec<u8>,
    words: Vec<String>,
    dynamics: usize,
}

fn stats(score: &scoretk_core::model::Score) -> Stats {
    let mut result = Stats {
        notes: score.notes.len(),
        measures: score.measures.len(),
        ..Stats::default()
    };
    for staff in 0..score.staves.len() {
        let track = Track::new(scoretk_core::model::StaffId::from_index(staff), 0);
        for measure in &score.measures {
            for segment in &measure.segments {
                for annotation in segment.annotations_on(track) {
                    if matches!(annotation, scoretk_core::model::Annotation::Dynamic(_)) {
                        result.dynamics += 1;
                    }
                }
                if let Some(chord_rest) = segment.chord_rest(track) {
                    result.lyrics += chord_rest.lyrics.len();
                    result
                        .words
                        .extend(chord_rest.lyrics.iter().map(|lyric| lyric.text.clone()));
                    result.durations += chord_rest.duration.dots as usize + 1;
                    if chord_rest.is_chord() {
                        result.chords += 1;
                        if let Some(chord) = chord_rest.chord_ref() {
                            for id in &chord.notes {
                                result.pitches.push(score.note(*id).pitch);
                            }
                        }
                    } else {
                        result.rests += 1;
                    }
                }
            }
        }
    }
    result
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(input) = arguments.next() else {
        eprintln!("usage: roundtrip <in.capx> <out.capx>");
        return;
    };
    let output = arguments.next().unwrap_or_else(|| {
        format!(
            "tmp/corpus-capella/roundtrip-{}",
            Path::new(&input).file_name().unwrap().to_string_lossy()
        )
    });
    let original = std::fs::read(&input).expect("lecture de l'entrée");
    let first = read_capx(&original).expect("import initial");
    let bytes = write_capx(&first).expect("écriture CapXML");
    std::fs::write(&output, &bytes).expect("écriture de la sortie");
    let second = read_capx(&bytes).expect("relecture CapXML");
    let a = stats(&first);
    let b = stats(&second);
    let equal = |x: &[u8], y: &[u8]| x == y;
    println!(
        "{}\tnotes {}/{} measures {}/{} chords {}/{} syllables {}/{} rests {}/{} durations {}/{} dynamics {}/{} pitches={} lyrics={}",
        Path::new(&input).file_name().unwrap().to_string_lossy(),
        a.notes, b.notes, a.measures, b.measures, a.chords, b.chords,
        a.lyrics, b.lyrics, a.rests, b.rests, a.durations, b.durations,
        a.dynamics, b.dynamics,
        if equal(&a.pitches, &b.pitches) { "exact" } else { "DIFF" },
        if a.words == b.words { "exact" } else { "DIFF" },
    );
}
