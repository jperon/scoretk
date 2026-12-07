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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Ties and slurs must be engraved, not only carried by the model: the
//! display list gets filled Bézier outlines between the noteheads.
//!
//! Regression scene: `\relative c'' { c4( d e f) g2~ g }` used to engrave the
//! noteheads with no curve at all.

use scoretk_core::model::Score;
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind};

fn engrave(source: &str) -> (Score, Engraver) {
    let score = scoretk_lilypond_import::read_lilypond(source).expect("lecture");
    let engraver = Engraver::from_score(&score).expect("gravure");
    (score, engraver)
}

fn items(list: &DisplayList, kind: ItemKind) -> Vec<&DisplayItem> {
    list.items.iter().filter(|item| item.kind == kind).collect()
}

fn curve_bbox(list: &DisplayList, item: &DisplayItem) -> (i32, i32, i32, i32) {
    assert!(
        matches!(item.geometry, Geometry::Curve(_)),
        "a tie is a curve outline, got {:?}",
        item.geometry
    );
    item.bbox(list).expect("curve bbox")
}

/// Two tied half notes in one system: one arc, between the two heads and on
/// the side opposite the stems (G5 has a down stem, so the tie is above).
#[test]
fn a_tie_is_drawn_between_the_two_heads_opposite_the_stem() {
    let (_score, engraver) = engrave(r#"\relative c'' { g2~ g }"#);
    let list = engraver.page(0);
    let ties = items(&list, ItemKind::Tie);
    assert_eq!(ties.len(), 1, "one tie between the two Gs");
    let (tie_x0, tie_y0, tie_x1, _) = curve_bbox(&list, ties[0]);

    let heads: Vec<(i32, i32, i32, i32)> = items(&list, ItemKind::Notehead)
        .iter()
        .filter_map(|item| item.bbox(&list))
        .collect();
    assert!(heads.len() >= 2, "both tied notes are drawn");
    let first = heads[0];
    let second = heads[1];
    assert!(
        tie_x0 >= first.2 - 4 && tie_x1 <= second.0 + 4,
        "tie [{tie_x0}, {tie_x1}] must run from the first head's right edge \
         ({}) to the second's left edge ({})",
        first.2,
        second.0
    );
    let head_top = heads.iter().map(|bbox| bbox.1).min().unwrap();
    assert!(
        tie_y0 < head_top,
        "down stems put the tie above the heads: tie top {tie_y0} vs head top {head_top}"
    );
}

/// A tie across a system break is two half arcs: one from the first note to
/// the end of its system, one from the start of the next system to the second
/// note.
#[test]
fn a_tie_across_a_system_break_is_two_half_arcs() {
    let (_score, engraver) = engrave("\\relative c'' { g1~ | \\break g1 }");
    assert!(
        engraver.systems().len() >= 2,
        "the forced break splits the score"
    );
    let list = engraver.page(0);
    let ties = items(&list, ItemKind::Tie);
    assert_eq!(ties.len(), 2, "one half arc per system");
    let mut systems: Vec<usize> = ties
        .iter()
        .map(|item| item.source.system_index().expect("system"))
        .collect();
    systems.sort_unstable();
    assert_eq!(systems, vec![0, 1]);
    let staff_span = |system: usize| {
        let boxes: Vec<(i32, i32, i32, i32)> = items(&list, ItemKind::StaffLine)
            .iter()
            .filter(|item| item.source.system_index() == Some(system))
            .filter_map(|item| item.bbox(&list))
            .collect();
        (
            boxes.iter().map(|bbox| bbox.0).min().unwrap(),
            boxes.iter().map(|bbox| bbox.2).max().unwrap(),
        )
    };
    let (left0, right0) = staff_span(0);
    let (left1, right1) = staff_span(1);
    let first: Vec<&DisplayItem> = ties
        .iter()
        .copied()
        .filter(|item| item.source.system_index() == Some(0))
        .collect();
    let second: Vec<&DisplayItem> = ties
        .iter()
        .copied()
        .filter(|item| item.source.system_index() == Some(1))
        .collect();
    let first_bbox = curve_bbox(&list, first[0]);
    let second_bbox = curve_bbox(&list, second[0]);
    assert!(
        (first_bbox.2 - right0).abs() <= 4,
        "the first half arc ends on the system edge: {} vs {right0}",
        first_bbox.2
    );
    assert!(
        (second_bbox.0 - left1).abs() <= 4,
        "the second half arc starts on the next system edge: {} vs {left1}",
        second_bbox.0
    );
    assert!(
        first_bbox.0 >= left0 && second_bbox.2 <= right1,
        "half arcs stay inside their systems"
    );
}
