// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit du porteur du nombre de mesures d'un
// `<multiRest>`. Rédigé en Rust en 2026, sans code C++ distribué.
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

//! MEI 5.1 `mei_att.multiRest.log.attributes` inherits `att.numbered`, whose
//! only attribute is `@num` (`mei-all-5.1.rng`, `mei_att.numbered.attribute.num`)
//! — not `@n` (`att.common`, the element's label/number). Verovio's
//! `MEIInput::ReadMultiRest` calls `ReadNumbered`, so with `@n="15"` it
//! engraves the numeral 1 for the 15-measure rest of `01- Magnificat.mscz`.

use scoretk_core::model::{
    ChordRest, Duration, DurationType, Fraction, Measure, Part, Score, Segment, SegmentItem,
    SegmentType, Track,
};
use scoretk_mei_export::write_mei;
use scoretk_mei_import::read_mei;

fn three_measures_with_a_multi_rest() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno"));
    let staff = score.add_staff(part);
    let track = Track::new(staff, 0);
    for index in 0..3 {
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
            measure.multi_measure_rest = Some(3);
        }
        score.add_measure(measure);
    }
    score
}

#[test]
fn the_count_of_a_multi_rest_is_written_as_num() {
    let score = three_measures_with_a_multi_rest();
    let mei = write_mei(&score).expect("MEI export");
    assert!(
        mei.contains("<multiRest xml:id=\"mr0s0\" num=\"3\"/>"),
        "att.numbered/@num is the MEI 5.1 carrier: {mei}"
    );
    assert!(!mei.contains("<multiRest xml:id=\"mr0s0\" n=\""), "{mei}");
    let back = read_mei(mei.as_bytes()).expect("MEI import");
    assert_eq!(back.measures.len(), 3);
    assert_eq!(back.measures[0].multi_measure_rest, Some(3));
}

#[test]
fn legacy_multi_rest_n_is_still_read() {
    // MuseScore 4.7.4 writes `@n` for `multiRest`; keep importing its files.
    let mei = br#"<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1">
      <music><body><mdiv><score>
        <scoreDef><staffGrp><staffDef n="1" lines="5"/></staffGrp></scoreDef>
        <section><measure n="1"><staff n="1"><layer n="1">
          <multiRest n="15"/>
          </layer></staff></measure></section>
      </score></mdiv></body></music></mei>"#;
    let score = read_mei(mei).expect("MEI import");
    assert_eq!(score.measures[0].multi_measure_rest, Some(15));
}
