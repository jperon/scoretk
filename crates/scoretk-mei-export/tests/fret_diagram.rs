// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de l'export des accords chiffrés (`Harmony`) vers MEI :
// une grille sans accord ne doit pas produire de `<harm>` vide.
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
use scoretk_mei_export::write_mei;

fn score_with_annotations(annotations: impl FnOnce(&mut Segment, Track)) -> Score {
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
    annotations(&mut segment, track);
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn grille_sans_accord_n_ecrit_pas_de_harm_vide() {
    let score = score_with_annotations(|segment, track| {
        let mut grid = Harmony::new("");
        grid.fret_diagram = Some(FretDiagram {
            dots: vec![FretDot {
                string: 0,
                fret: 3,
                kind: FretDotType::Normal,
            }],
            ..FretDiagram::default()
        });
        segment.add_annotation(track, Annotation::Harmony(grid));
        segment.add_annotation(track, Annotation::Harmony(Harmony::new("G")));
    });
    let mei = write_mei(&score).expect("écriture MEI");
    assert_eq!(
        mei.matches("<harm ").count(),
        1,
        "seul l'accord réel doit être écrit :\n{mei}"
    );
    assert!(mei.contains(">G</harm>"), "{mei}");
}
