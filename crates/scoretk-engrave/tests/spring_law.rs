// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! The spring law of justification (`stretchSegmentsToWidth`,
//! `horizontalspacing.cpp:1087-1115`): a stretched segment takes
//! `force * stretch`, whatever its natural width.

use scoretk_engrave::{DisplayItem, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

/// Triplet quarters (1/6) beside quintuplet sixteenths (1/30): with the
/// slope 1.5 their widths are in the ratio `1.5^log2(5)` = 2.56, as
/// MuseScore 4.7.4 draws them (2.55), although the sixteenths' natural width
/// is held up by the head and the minimum note distance.
#[test]
fn justified_widths_follow_the_duration_stretch() {
    let mscx = include_bytes!("../../../tests/corpus/v3/testTuplets8.mscx");
    let score = read_score(&MsczContainer::from_bytes(mscx).expect("container")).expect("score");
    let list = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mut heads: Vec<i32> = list
        .items
        .iter()
        .filter(|item: &&DisplayItem| {
            item.kind == ItemKind::Notehead && item.source.measure_ordinal() == Some(0)
        })
        .filter_map(|item| match item.geometry {
            Geometry::Path { x, .. } => Some(x),
            _ => None,
        })
        .collect();
    heads.sort_unstable();
    assert_eq!(heads.len(), 7, "two quarters and five sixteenths");
    let quarter = f64::from(heads[1] - heads[0]);
    let sixteenth = f64::from(heads[3] - heads[2]);
    let ratio = quarter / sixteenth;
    assert!((2.5..2.62).contains(&ratio), "{ratio}");
}

/// A mid-measure clef is taken out of the spring of the chord before it
/// (`Segment::widthOffset`, `horizontalspacing.cpp:676, 1109`): on a justified
/// system, equal durations stay equally spaced across the clef.
#[test]
fn a_mid_measure_clef_stays_inside_the_preceding_spring() {
    // The second measure is too long to share the first system, which is
    // therefore stretched far beyond the clef's natural room.
    let source = format!(
        "{{ {} {} }}",
        r"\clef treble c''4 c'' \clef bass c c | \time 20/4",
        "c16 ".repeat(80)
    );
    let score = scoretk_lilypond_import::read_lilypond(&source).expect("read");
    let list = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let mut heads: Vec<i32> = list
        .items
        .iter()
        .filter(|item: &&DisplayItem| {
            item.kind == ItemKind::Notehead && item.source.measure_ordinal() == Some(0)
        })
        .filter_map(|item| match item.geometry {
            Geometry::Path { x, .. } => Some(x),
            _ => None,
        })
        .collect();
    heads.sort_unstable();
    assert_eq!(heads.len(), 4);
    let before = heads[1] - heads[0];
    let across = heads[2] - heads[1];
    assert!((across - before).abs() <= 2, "{before} {across}");
}
