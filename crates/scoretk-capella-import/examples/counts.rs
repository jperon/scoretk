// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : outil de mesure du lecteur CapXML.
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

//! `cargo run -p scoretk-capella-import --example counts -- <fichier.capx>...`
//!
//! Compte les notes, mesures, syllabes, silences, liaisons, n-olets, spanners,
//! nuances, sauts de système, textes, soufflets et crédits ; sert de mesure
//! reproductible de la lecture, y compris de la mise en page (L5).

use std::path::Path;

use scoretk_capella_import::read_capx;
use scoretk_core::model::{Annotation, SpannerType, StaffId, Track};

fn main() {
    for argument in std::env::args().skip(1) {
        let bytes = match std::fs::read(&argument) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("{argument} : {error}");
                continue;
            }
        };
        match read_capx(&bytes) {
            Ok(score) => {
                let elements = || {
                    score
                        .measures
                        .iter()
                        .flat_map(|measure| measure.segments.iter())
                        .flat_map(|segment| segment.iter_elements())
                        .filter_map(|(_, element)| element.as_chord_rest())
                };
                let annotations = || {
                    score
                        .measures
                        .iter()
                        .flat_map(|measure| measure.segments.iter())
                        .flat_map(|segment| {
                            (0..score.staves.len()).flat_map(move |staff| {
                                segment.annotations_on(Track::new(StaffId::from_index(staff), 0))
                            })
                        })
                };
                let page = format!(
                    "{:.2}x{:.2}",
                    score.engraving.style.page_width_in * 25.4,
                    score.engraving.style.page_height_in * 25.4
                );
                println!(
                    "{}\tnotes={}\tchords={}\tmeasures={}\tsyllables={}\trests={}\ttpclets={}\tspanners={}\tannotations={}\tdynamics={}\tparts={}\tstaves={}\tlosses={}\tbreaks={}\ttexts={}\tcredits={}\twedges={}\tspatium={}\tpage={}",
                    Path::new(&argument).file_name().unwrap_or_default().to_string_lossy(),
                    score.notes.len(),
                    elements().filter(|element| element.is_chord()).count(),
                    score.measures.len(),
                    elements().map(|element| element.lyrics.len()).sum::<usize>(),
                    elements().filter(|element| element.is_rest()).count(),
                    score.tuplets.len(),
                    score.spanners.len(),
                    annotations().count(),
                    annotations()
                        .filter(|annotation| matches!(annotation, Annotation::Dynamic(_)))
                        .count(),
                    score.parts.len(),
                    score.staves.len(),
                    score.report.losses.len(),
                    score.measures.iter().filter(|measure| measure.line_break).count(),
                    annotations()
                        .filter(|annotation| matches!(annotation, Annotation::StaffText(_)))
                        .count(),
                    score.engraving.credits.len(),
                    score
                        .spanners
                        .iter()
                        .filter(|spanner| matches!(spanner.kind, SpannerType::Hairpin(_)))
                        .count(),
                    score.engraving.style.spatium_mm,
                    page,
                );
            }
            Err(error) => eprintln!("{argument} : {error}"),
        }
    }
}
