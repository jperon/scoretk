// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp:1564-1599`
// (`ChordLayout::computeUp`, `computeUpBeamCase` at `:1276-1285`) and of the
// explicit direction of `beamlayout.cpp:247-248` (`BeamLayout::layout1`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Stem direction of the chords of a beam with a user direction.
//!
//! `computeUp` gives a beamed chord the direction of its beam, whatever its
//! voice, and beams are built (`measurelayout.cpp:1041`) before
//! `layoutChords1` (`:1070`) offsets colliding voices. Deciding it from the
//! voice alone made two up-stem voices look opposed and widened the measure.
//! Only `<Beam><StemDirection>` is resolved here, within one measure.

use alloc::vec::Vec;

use scoretk_core::model::{BeamMode, Measure, SegmentItem, StemDirection};

/// `(voice, beam mode, rest, beams, …)` per chord/rest of one track, as
/// [`crate::layout::beamed_index_groups`] reads them.
type TrackEvents = Vec<(u8, BeamMode, bool, usize, bool, bool)>;

/// Per voice and segment, `Some(up)` when the chord or rest belongs to a beam
/// whose first element states a direction.
pub(crate) fn explicit_directions(
    measure: &Measure,
    staff_index: usize,
    per_voice_events: &[TrackEvents],
    per_voice_segments: &[Vec<usize>],
) -> Vec<Vec<Option<bool>>> {
    per_voice_events
        .iter()
        .zip(per_voice_segments)
        .enumerate()
        .map(|(voice, (events, segments))| {
            let mut ups = alloc::vec![None; measure.segments.len()];
            for group in crate::layout::beamed_index_groups(events) {
                let direction = group.first().and_then(|&first| {
                    measure.segments[segments[first]]
                        .iter_elements()
                        .find_map(|(track, item)| match item {
                            SegmentItem::ChordRest(cr)
                                if track.staff().index() == staff_index
                                    && usize::from(track.voice()) == voice =>
                            {
                                cr.engraving.beam_direction
                            }
                            _ => None,
                        })
                });
                let up = match direction {
                    Some(StemDirection::Up) => true,
                    Some(StemDirection::Down) => false,
                    _ => continue,
                };
                for index in group {
                    ups[segments[index]] = Some(up);
                }
            }
            ups
        })
        .collect()
}
