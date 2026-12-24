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

//! C and cut C signs of `\time`, following LilyPond 2.27.

use scoretk_core::model::{SegmentItem, TimeSigType};
use scoretk_lilypond_import::read_lilypond;
use TimeSigType::{AllaBreve as Cut, FourFour as C, Normal as N};

/// Kinds of the time signatures, by staff then by measure.
fn kinds(source: &str) -> Vec<Vec<TimeSigType>> {
    let score = read_lilypond(source).expect("source read");
    let mut kinds = vec![Vec::new(); score.staves.len()];
    for measure in &score.measures {
        for segment in &measure.segments {
            for (track, item) in segment.iter_elements() {
                if let SegmentItem::TimeSig(time) = item {
                    kinds[track.staff().index()].push(time.kind);
                }
            }
        }
    }
    kinds
}

#[test]
fn default_style_prints_c_signs_only_for_four_four_and_two_two() {
    assert_eq!(
        kinds("{ \\time 4/4 c1 \\time 2/2 c1 \\time 3/4 c2. \\time 4/2 c\\breve }"),
        [vec![C, Cut, N, N]]
    );
}

#[test]
fn numeric_and_default_commands() {
    assert_eq!(
        kinds(
            "{ \\numericTimeSignature \\time 4/4 c1 \\time 2/2 c1 \
             \\defaultTimeSignature \\time 4/4 c1 }"
        ),
        [vec![N, N, C]]
    );
    // Written after the `\time` of the same moment, it still applies.
    assert_eq!(kinds("{ \\time 4/4 \\numericTimeSignature c1 }"), [vec![N]]);
    // Later on, it does not change what is already printed.
    assert_eq!(
        kinds("{ \\time 4/4 c1 \\numericTimeSignature c1 }"),
        [vec![C]]
    );
}

#[test]
fn numeric_command_acts_on_every_staff() {
    assert_eq!(
        kinds(
            "<< \\new Staff { \\time 4/4 c1 } \
             \\new Staff { \\numericTimeSignature \\time 4/4 c1 } >>"
        ),
        [vec![N], vec![N]]
    );
}

#[test]
fn overrides_and_their_scope() {
    assert_eq!(
        kinds(
            "<< \\new Staff { \\override Staff.TimeSignature.style = #'numbered \\time 4/4 c1 } \
             \\new Staff { \\time 4/4 c1 } >>"
        ),
        [vec![N], vec![C]]
    );
    assert_eq!(
        kinds("{ \\override Timing.TimeSignature.style = #'() \\time 4/4 c1 }"),
        [vec![C]]
    );
    assert_eq!(
        kinds(
            "{ \\override Staff.TimeSignature.style = #'numbered \\time 4/4 c1 \
             \\revert Staff.TimeSignature.style \\time 2/2 c1 }"
        ),
        [vec![N, Cut]]
    );
    // Unqualified, the override lands in `Voice` and changes nothing.
    assert_eq!(
        kinds("{ \\override TimeSignature.style = #'numbered \\time 4/4 c1 }"),
        [vec![C]]
    );
}
