// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of the placement of a right-aligned clef segment,
// `src/engraving/rendering/score/horizontalspacing.cpp:327-410, 634-678` and
// `paddingtable.cpp:60, 116` of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust) in
// 2026.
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

//! Room taken by a clef in the middle of a measure.
//!
//! MuseScore spaces a segment against the previous ones
//! (`spaceAgainstPreviousSegments`): a clef only has to clear the shapes
//! before it, and pushes the next chord only when that minimum exceeds the
//! width the previous chord's duration already gave. It is then moved right,
//! against the segment that follows (`moveRightAlignedSegments`).

use crate::side_shapes::Part;
use crate::style::SP;

/// NOTE (and REST) to CLEF, `paddingtable.cpp:60, 111`.
const NOTE_CLEF: i32 = SP * 4 / 5;

/// The placement of a mid-measure clef.
pub(crate) struct MidClef {
    /// Where the clef glyph goes.
    pub clef_x: i32,
    /// Where the following segment starts.
    pub next_x: i32,
    /// The segment of the shape the clef has to clear, and the least distance
    /// from it to the following segment, which a squeeze must keep.
    pub minimum: (u16, i32),
}

/// `natural` is the position the durations give the following segment,
/// `previous` the segment, segment x and shapes of the last chord or rest of
/// each voice, `gap` the padding after the clef. `None` without any such
/// shape.
pub(crate) fn mid_measure<'a>(
    natural: i32,
    previous: impl Iterator<Item = (u16, i32, &'a [Part])>,
    width: i32,
    gap: i32,
) -> Option<MidClef> {
    let (right, segment, x) = previous
        .filter_map(|(segment, x, parts)| {
            crate::side_shapes::rightmost(parts).map(|right| (x + right, segment, x))
        })
        .max()?;
    let needed = right + NOTE_CLEF + width + gap;
    let next_x = natural.max(needed);
    Some(MidClef {
        clef_x: next_x - gap - width,
        next_x,
        minimum: (segment, needed - x),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engraver;

    #[test]
    fn a_shape_free_clef_keeps_the_sequential_placement() {
        assert!(mid_measure(4 * SP, core::iter::empty(), 2 * SP, SP).is_none());
    }

    #[test]
    fn a_mid_measure_clef_widens_the_measure_only_by_what_it_lacks() {
        // Four quarters, with and without a clef before the third: the room
        // taken is less than the glyph and its padding added to the duration
        // (`horizontalspacing.cpp:391-414`).
        let plain = engraved_width(false);
        let with_clef = engraved_width(true);
        assert!(with_clef > plain);
        assert!(
            with_clef - plain < 2 * SP + 4 * SP / 5,
            "{}",
            with_clef - plain
        );
    }

    fn engraved_width(clef_change: bool) -> i32 {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note,
            Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("T", "T."));
        score.add_staff_with(part, Staff::new(part));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
        let track = Track::from_raw(0);
        for beat in 0..4 {
            let tick = Fraction::new(beat, 4);
            if clef_change && beat == 2 {
                let mut clef = Segment::new(SegmentType::Clef, tick, 1);
                clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
                measure.add_segment(clef);
            }
            let id = score.add_note(Note::new(60, scoretk_core::model::tpc::C));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let mut rest = ChordRest::chord(Duration::quarter());
            rest.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
            segment.set_element(track, SegmentItem::ChordRest(rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
        Engraver::from_score(&score).expect("engraving").atoms(0)[0].width
    }
}
