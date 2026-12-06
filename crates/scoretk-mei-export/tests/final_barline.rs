// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de la barre finale perdue quand la
// dernière mesure visible d'un MEI est un `<multiRest>`. Rédigé en Rust en
// 2026, sans code C++ distribué.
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

//! Un `<multiRest>` remplace plusieurs `<measure>` : la barre de la *dernière*
//! mesure du groupe doit rester sur la seule mesure écrite. Le MusicXML écrit
//! `light-heavy` sur cette mesure (m. 90 de `01- Magnificat.mscz`) ; Verovio ne
//! la grave depuis le MEI que si `@right` est présent. Une dernière mesure sans
//! barline explicite reçoit aussi la barre finale implicite, comme dans
//! l'export MusicXML de MuseScore (`end_bar_line_type`).

use scoretk_core::model::{
    BarLineType, ChordRest, Duration, DurationType, Fraction, Measure, Part, Score, Segment,
    SegmentItem, SegmentType, Track,
};
use scoretk_mei_export::write_mei;

fn score_with_multi_rest(group: u16, final_bar: BarLineType) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno"));
    let staff = score.add_staff(part);
    let track = Track::new(staff, 0);
    for index in 0..(group as usize) {
        let mut measure = Measure::new(
            index,
            Fraction::from_integer(index as i64 * 4),
            Fraction::new(4, 4),
        );
        let mut segment = Segment::new(SegmentType::ChordRest, measure.start_tick, 1);
        segment.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::new(DurationType::Measure))),
        );
        measure.add_segment(segment);
        if index == 0 {
            measure.multi_measure_rest = Some(group);
        }
        if index == group as usize - 1 {
            measure.end_bar_line = final_bar;
        }
        score.add_measure(measure);
    }
    score
}

#[test]
fn the_last_measure_of_a_multi_rest_group_keeps_its_barline() {
    let score = score_with_multi_rest(3, BarLineType::End);
    let mei = write_mei(&score).expect("MEI export");
    assert_eq!(mei.matches("<measure ").count(), 1, "{mei}");
    assert!(
        mei.contains("right=\"end\""),
        "the engraved measure carries the final bar of the group: {mei}"
    );
}

#[test]
fn a_final_double_bar_of_a_covered_measure_survives() {
    let score = score_with_multi_rest(3, BarLineType::Double);
    let mei = write_mei(&score).expect("MEI export");
    assert!(mei.contains("right=\"dbl\""), "{mei}");
}

#[test]
fn an_implicit_final_bar_is_written_when_the_model_has_none() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno"));
    let staff = score.add_staff(part);
    let track = Track::new(staff, 0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::new(DurationType::Measure))),
    );
    measure.add_segment(segment);
    score.add_measure(measure);
    assert_eq!(score.measures[0].end_bar_line, BarLineType::Normal);

    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains("right=\"end\""),
        "MuseScore's implicit final bar is carried by @right: {mei}"
    );
}
