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
    let (_score, engraver) = engrave(r#"\fixed c'' { g2~ g }"#);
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
    // `computeDefaultStartOrEndPoint` (`slurtielayout.cpp:1683-1729`), outside
    // placement (`tiePlacementSingleNote` = OUTSIDE): the optical centre of a
    // Leland black head is 0.5 * (0.272 + 1.184) = 0.728 sp, inset by 0.1 sp
    // at the start and at the end (both +sp / -sp), so +0.828 sp and +0.628 sp
    // from the glyph origin (whose bbox left bearing is 0).
    let optical_up = ((0.272f64 + 1.184) / 2.0 * 1024.0).round() as i32;
    let inset = 102;
    assert!(
        (tie_x0 - (first.0 + optical_up + inset)).abs() <= 3
            && (tie_x1 - (second.0 + optical_up - inset)).abs() <= 3,
        "tie [{tie_x0}, {tie_x1}] must run from the optical centre of the \
         first head +0.1 sp to the second's optical centre -0.1 sp \
         (head lefts {} and {})",
        first.0,
        second.0
    );
    let head_centre = heads
        .iter()
        .map(|bbox| (bbox.1 + bbox.3) / 2)
        .min()
        .unwrap();
    assert!(
        tie_y0 < head_centre,
        "down stems put the tie above the head centres: tie top {tie_y0} vs head centre {head_centre}"
    );

    // A low note has an up stem: the tie flips below the heads.
    let (_score, engraver) = engrave(r#"\fixed c' { c4~ c }"#);
    let list = engraver.page(0);
    let ties = items(&list, ItemKind::Tie);
    assert_eq!(ties.len(), 1);
    let (_, _, _, tie_y1) = curve_bbox(&list, ties[0]);
    let heads: Vec<(i32, i32, i32, i32)> = items(&list, ItemKind::Notehead)
        .iter()
        .filter_map(|item| item.bbox(&list))
        .collect();
    let head_centre = heads
        .iter()
        .map(|bbox| (bbox.1 + bbox.3) / 2)
        .max()
        .unwrap();
    assert!(
        tie_y1 > head_centre,
        "up stems put the tie below the head centres: tie bottom {tie_y1} vs head centre {head_centre}"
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
    let (left0, _) = staff_span(0);
    let (_, right1) = staff_span(1);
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
    // `System::endingXForOpenEndedLines`: the last bar line's left edge minus
    // `lineEndToBarlineDistance` (0.25 sp), not the staff edge.
    let end_bar_left = items(&list, ItemKind::BarLine)
        .iter()
        .filter(|item| item.source.system_index() == Some(0))
        .filter_map(|item| item.bbox(&list))
        .map(|bbox| bbox.0)
        .max()
        .expect("the system's closing bar line");
    assert!(
        (first_bbox.2 - (end_bar_left - 256)).abs() <= 4,
        "the first half arc ends before the bar line: {} vs {}",
        first_bbox.2,
        end_bar_left - 256
    );
    let clef_right = items(&list, ItemKind::Clef)
        .iter()
        .filter(|item| item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list))
        .map(|bbox| bbox.2)
        .max()
        .expect("the next system's header clef");
    assert!(
        (second_bbox.0 - (clef_right + 1024)).abs() <= 4,
        "the second half arc starts after the header: {} vs {}",
        second_bbox.0,
        clef_right + 1024
    );
    assert!(
        first_bbox.0 >= left0 && second_bbox.2 <= right1,
        "half arcs stay inside their systems"
    );
}

/// A slur over four notes is one curve from the first head to the last, above
/// the heads when the stems point down, and its apex clears the notes.
#[test]
fn a_slur_over_four_notes_is_one_curve_on_the_head_side() {
    let (_score, engraver) = engrave(r#"\relative c'' { c4( d e f) }"#);
    let list = engraver.page(0);
    let slurs = items(&list, ItemKind::Slur);
    assert_eq!(slurs.len(), 1, "one slur, not one per note");
    let (slur_x0, slur_y0, slur_x1, _) = curve_bbox(&list, slurs[0]);

    let heads: Vec<(i32, i32, i32, i32)> = items(&list, ItemKind::Notehead)
        .iter()
        .filter_map(|item| item.bbox(&list))
        .collect();
    assert_eq!(heads.len(), 4);
    let first_centre = (heads[0].0 + heads[0].2) / 2;
    let last_centre = (heads[3].0 + heads[3].2) / 2;
    assert!(
        (slur_x0 - first_centre).abs() <= 4 && (slur_x1 - last_centre).abs() <= 4,
        "slur [{slur_x0}, {slur_x1}] anchors on the head centres \
         ({first_centre}, {last_centre}), from `slurPos` (slurtielayout.cpp:568, 704)"
    );
    let head_top = heads.iter().map(|bbox| bbox.1).min().unwrap();
    assert!(
        slur_y0 < head_top,
        "down stems put the slur above the heads: slur top {slur_y0} vs head top {head_top}"
    );
}

/// A slur spanning a system break is cut like a tie: the first system keeps
/// the half arc up to its right edge, the next starts at its left edge.
#[test]
fn a_slur_across_a_system_break_is_cut_in_two() {
    let (_score, engraver) = engrave("\\relative c'' { c1( | \\break d1) }");
    assert!(
        engraver.systems().len() >= 2,
        "the forced break splits the score"
    );
    let list = engraver.page(0);
    let slurs = items(&list, ItemKind::Slur);
    assert_eq!(slurs.len(), 2, "one half slur per system");
    let mut systems: Vec<usize> = slurs
        .iter()
        .map(|item| item.source.system_index().expect("system"))
        .collect();
    systems.sort_unstable();
    assert_eq!(systems, vec![0, 1]);
    let end_bar_left = items(&list, ItemKind::BarLine)
        .iter()
        .filter(|item| item.source.system_index() == Some(0))
        .filter_map(|item| item.bbox(&list))
        .map(|bbox| bbox.0)
        .max()
        .unwrap();
    let first = slurs
        .iter()
        .find(|item| item.source.system_index() == Some(0))
        .unwrap();
    let first_bbox = curve_bbox(&list, first);
    assert!(
        (first_bbox.2 - (end_bar_left - 256)).abs() <= 4,
        "the first half slur ends before the bar line: {} vs {}",
        first_bbox.2,
        end_bar_left - 256
    );
}

/// A slur spanning three systems keeps a segment on every system: the middle
/// one has both endpoints outside it but must still draw a full arc
/// (`SlurSegment` per system, `slurtielayout.cpp`).
#[test]
fn a_slur_spanning_three_systems_has_a_middle_segment() {
    let (_score, engraver) = engrave("\\fixed c' { c1( | \\break d1 | \\break e1) }");
    assert_eq!(
        engraver.systems().len(),
        3,
        "two forced breaks, three systems"
    );
    let list = engraver.page(0);
    let slurs = items(&list, ItemKind::Slur);
    assert_eq!(slurs.len(), 3, "one segment per system");
    let mut systems: Vec<usize> = slurs
        .iter()
        .map(|item| item.source.system_index().expect("system"))
        .collect();
    systems.sort_unstable();
    assert_eq!(systems, vec![0, 1, 2]);
}
