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

//! `R` (silence de mesure entière) dans une voix autre que la première.

use scoretk_core::model::{ChordRestKind, SegmentItem, StaffId, Track};
use scoretk_lilypond_import::read_lilypond;

fn measure_rests(
    score: &scoretk_core::model::Score,
    staff: usize,
    voice: usize,
    measure_index: usize,
) -> Vec<bool> {
    let track = Track::new(StaffId::from_raw(staff as u32), voice as u8);
    let mut found = Vec::new();
    let Some(measure) = score.measures.get(measure_index) else {
        return found;
    };
    for segment in &measure.segments {
        let Some(SegmentItem::ChordRest(cr)) = segment.element(track) else {
            continue;
        };
        if let ChordRestKind::Rest(rest) = &cr.kind {
            found.push(rest.full_measure);
        }
    }
    found
}

fn has_note(
    score: &scoretk_core::model::Score,
    staff: usize,
    voice: usize,
    measure_index: usize,
) -> bool {
    let track = Track::new(StaffId::from_raw(staff as u32), voice as u8);
    let Some(measure) = score.measures.get(measure_index) else {
        return false;
    };
    measure.segments.iter().any(|segment| {
        matches!(
            segment.element(track),
            Some(SegmentItem::ChordRest(cr)) if matches!(&cr.kind, ChordRestKind::Chord(_))
        )
    })
}

#[test]
fn secondary_voice_measure_rest_is_kept() {
    let score = read_lilypond(
        r#"\version "2.24.0"
\score { \new ChoirStaff << \new Staff { \time 4/4 c''4 d'' e'' f'' | R1 } \new Staff << { c''1 | c''1 } \\ { c''1 | R1 } >> >> }"#,
    )
    .unwrap();
    // Staff 1 (second staff), voice 1, measure 2 (index 1): R1 must be kept.
    assert!(has_note(&score, 1, 0, 1), "voice 0 still has a note");
    assert_eq!(measure_rests(&score, 1, 1, 1), vec![true]);
}

#[test]
fn all_voices_measure_rest_keeps_single_silence() {
    let score = read_lilypond(
        r#"\version "2.24.0"
\score { \new Staff << { R1 } \\ { R1 } >> }"#,
    )
    .unwrap();
    assert_eq!(measure_rests(&score, 0, 0, 0), vec![true]);
    assert!(
        measure_rests(&score, 0, 1, 0).is_empty(),
        "redundant secondary R must not be duplicated"
    );
}
