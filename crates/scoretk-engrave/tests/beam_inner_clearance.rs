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

//! A flat beam whose end notes lie low but whose inner notes reach the top
//! line must stay clear of every inner notehead. `BeamTremoloLayout::
//! offsetBeamToRemoveCollisions` (`beamtremololayout.cpp:102-212`) walks the
//! inner chords and moves the beam away until each stem reaches
//! `minStemLength` (11 quarter spaces for one stroke, `:88-100`). Without
//! that pass the beam sits *on* the high inner notehead: its up stem is
//! drawn with a negative height.

use scoretk_core::model::{
    tpc, BeamMode, Chord, ChordRest, Clef, ClefType, Duration, DurationType, Fraction, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

fn group(notes: &[(u8, i8)]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut len = Fraction::ZERO;
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::F)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    for (index, &(pitch, tpc_value)) in notes.iter().enumerate() {
        let duration = Duration::with_dots(DurationType::Eighth, 0);
        let note = score.add_note(Note::new(pitch, tpc_value));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(duration);
        chord_rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        chord_rest.engraving.beam_mode = if index == 0 {
            BeamMode::Begin
        } else {
            BeamMode::Mid
        };
        chord_rest.engraving.beam_start = index == 0;
        chord_rest.engraving.beam_direction = Some(StemDirection::Up);
        let tick = len;
        len += duration.ticks();
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn render(notes: &[(u8, i8)]) -> DisplayList {
    Engraver::new(&group(notes), PageSpec::default())
        .expect("engraving")
        .page(0)
}

#[test]
fn an_inner_note_above_a_flat_beam_keeps_a_positive_stem() {
    // Bottom line (G2) at both ends, top line (A3) in the middle: the end
    // chords' default stem tips lie below the high inner notehead, so the
    // beam must be moved up until the inner stem is long enough.
    let list = render(&[(43, tpc::G), (57, tpc::A), (55, tpc::G), (43, tpc::G)]);
    let mut stems = 0;
    for item in &list.items {
        if item.kind != ItemKind::Stem {
            continue;
        }
        let Geometry::Rect { y, h, .. } = item.geometry else {
            panic!("a stem must be a rectangle");
        };
        assert!(
            h > 0,
            "a stem has negative height {h} at y {y} (beam crossed its notehead)"
        );
        // `minStemLength` of `beamtremololayout.cpp:88-100` in 1/1024 sp.
        assert!(h >= 11 * 256 - 512, "stem too short: {h}");
        stems += 1;
    }
    assert_eq!(stems, 4, "every eighth note carries a stem");
}
