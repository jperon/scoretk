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

//! Métrique partagée : un `\time` dans `Timing` (Score) s'applique à toutes
//! les portées, comme le fait LilyPond (`Time_signature_engraver` sur chaque
//! portée).

use scoretk_core::model::{SegmentItem, SegmentType, Track};
use scoretk_lilypond_import::read_lilypond;

fn time_sigs_on_staff(
    score: &scoretk_core::model::Score,
    staff: usize,
) -> Vec<(scoretk_core::model::Fraction, (i32, i32))> {
    let track = Track::new(scoretk_core::model::StaffId::from_raw(staff as u32), 0);
    let mut found = Vec::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            if segment.kind != SegmentType::TimeSig {
                continue;
            }
            if let Some(SegmentItem::TimeSig(ts)) = segment.element(track) {
                found.push((segment.tick, (ts.numerator, ts.denominator)));
            }
        }
    }
    found
}

#[test]
fn time_signature_is_visible_on_every_staff() {
    let score = read_lilypond(
        r#"\version "2.24.0"
\score { \new ChoirStaff << \new Staff { \time 4/4 c''4 d'' e'' f'' | R1 } \new Staff << { c''1 | c''1 } \\ { c''1 | R1 } >> >> }"#,
    )
    .unwrap();
    assert_eq!(score.staves.len(), 2);
    assert_eq!(
        time_sigs_on_staff(&score, 0),
        vec![(scoretk_core::model::Fraction::ZERO, (4, 4))]
    );
    assert_eq!(
        time_sigs_on_staff(&score, 1),
        vec![(scoretk_core::model::Fraction::ZERO, (4, 4))]
    );
}

#[test]
fn repeated_time_signature_in_each_staff_is_not_duplicated() {
    let score = read_lilypond(
        r#"\version "2.24.0"
\score { << \new Staff { \time 3/4 c''2. } \new Staff { \time 3/4 c''2. } >> }"#,
    )
    .unwrap();
    assert_eq!(score.staves.len(), 2);
    assert_eq!(time_sigs_on_staff(&score, 0).len(), 1);
    assert_eq!(time_sigs_on_staff(&score, 1).len(), 1);
    assert_eq!(time_sigs_on_staff(&score, 0)[0].1, (3, 4));
    assert_eq!(time_sigs_on_staff(&score, 1)[0].1, (3, 4));
}
