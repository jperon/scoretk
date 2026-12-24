// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Members of a tuplet are spaced for their sounding length. // Port of
//! `Segment::shortestChordRest` (`dom/segment.cpp:2905-2921`, `actualTicks()`)
//! used by `HorizontalSpacing::computeSegmentDurationStretch`
//! (`rendering/score/horizontalspacing.cpp:748-781`).

use scoretk_core::model::{
    ChordRest, Clef, ClefType, Duration, Fraction, Measure, Note, Part, Segment, SegmentItem,
    SegmentType, Staff, Track, Tuplet,
};
use scoretk_engrave::{Engraver, ItemKind, PageSpec};

#[test]
fn triplet_eighths_are_spaced_for_a_twelfth_of_a_whole_note() {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let tuplet = score.add_tuplet(Tuplet::new(
        Fraction::new(3, 2),
        Fraction::new(1, 8),
        Fraction::ZERO,
        Fraction::new(1, 4),
    ));
    for index in 0..3 {
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index, 12), 1);
        let note = score.add_note(Note::new(67, 14));
        let mut chord = ChordRest::chord(Duration::eighth());
        chord.tuplet = Some(tuplet);
        chord.chord_mut().expect("a chord").notes.push(note);
        segment.set_element(track, SegmentItem::ChordRest(chord));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let mut heads: Vec<i32> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&page))
        .map(|bbox| bbox.0)
        .collect();
    heads.sort_unstable();
    assert_eq!(heads.len(), 3);
    // 3.5 sp * 1.5^log2(1/3) = 1.84 sp; the written eighth would give 2.33 sp
    // and the former mix of both 1.56 sp.
    for pair in heads.windows(2) {
        let step = f64::from(pair[1] - pair[0]) / 1024.0;
        assert!((1.82..=1.86).contains(&step), "step={step}");
    }
}
