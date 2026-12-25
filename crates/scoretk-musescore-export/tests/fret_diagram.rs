// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `TWrite::write(const FretDiagram*)`
// (`engraving/rw/write/twrite.cpp:1438-1519`) : écriture de la grille et de
// ses propriétés comparées au style.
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

use scoretk_core::model::{
    Annotation, ChordRest, Duration, Fraction, FretDiagram, FretDot, FretDotType, Harmony, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Track,
};
use scoretk_musescore_export::write_mscx;

fn score_with_grid(harmony: Harmony) -> Score {
    let mut score = Score::new();
    let part_id = score.add_part(Part::new("Guitare", "Gt."));
    let staff_id = score.add_staff(part_id);
    let track = Track::new(staff_id, 0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, score.staves.len());
    let mut chord = ChordRest::chord(Duration::whole());
    chord
        .chord_mut()
        .expect("accord")
        .notes
        .push(score.add_note(Note::new(64, 18)));
    segment.set_element(track, SegmentItem::ChordRest(chord));
    segment.add_annotation(track, Annotation::Harmony(harmony));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn grid() -> FretDiagram {
    FretDiagram {
        dots: vec![FretDot {
            string: 0,
            fret: 3,
            kind: FretDotType::Normal,
        }],
        ..FretDiagram::default()
    }
}

fn fret_block(xml: &str) -> &str {
    xml.split("<FretDiagram>")
        .nth(1)
        .and_then(|rest| rest.split("</FretDiagram>").next())
        .expect("bloc FretDiagram")
}

#[test]
fn grille_sans_accord_n_ecrit_pas_de_harmony_vide() {
    let mut harmony = Harmony::new("");
    harmony.fret_diagram = Some(grid());
    let xml = write_mscx(&score_with_grid(harmony)).expect("écriture");
    let block = fret_block(&xml);
    assert!(
        !block.contains("<Harmony>"),
        "une grille sans accord ne doit pas écrire de <Harmony> vide :\n{block}"
    );
}
