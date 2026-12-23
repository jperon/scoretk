// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.
//! Grace notes are beamed among themselves, as MuseScore 4.7.4 does.

use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

fn engrave(source: &str) -> DisplayList {
    let score = scoretk_lilypond_import::read_lilypond(source).expect("lecture");
    Engraver::new(&score, PageSpec::default()).unwrap().page(0)
}

/// `(x1, y1, x2, y2, width)` of every beam slab, left to right.
fn beams(list: &DisplayList) -> Vec<(i32, i32, i32, i32, i32)> {
    let mut beams: Vec<_> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } => Some((x1, y1, x2, y2, width)),
            _ => None,
        })
        .collect();
    beams.sort_unstable();
    beams
}

/// x of every notehead, left to right.
fn heads(list: &DisplayList) -> Vec<(i32, i32)> {
    let mut heads: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| match item.geometry {
            Geometry::Path { x, y, .. } => Some((x, y)),
            _ => None,
        })
        .collect();
    heads.sort_unstable();
    heads
}

fn hooks(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Flag)
        .count()
}

/// `value` is within 0.03 sp of `hundredths / 100` sp.
#[track_caller]
fn assert_sp(value: i32, hundredths: i32) {
    let expected = hundredths * SP / 100;
    assert!(
        (value - expected).abs() <= 3 * SP / 100,
        "{value} is not {expected}, {hundredths}/100 sp"
    );
}

#[test]
fn two_grace_eighths_share_a_small_beam() {
    let list = engrave(r"{ \grace { d''16 e''16 } c''1 }");
    let heads = heads(&list);
    // Written order: d then e, a step higher.
    assert!(heads[0].1 > heads[1].1, "{heads:?}");
    let beams = beams(&list);
    assert_eq!(beams.len(), 2, "{beams:?}");
    assert_eq!(hooks(&list), 0);
    for (x1, _, x2, _, width) in beams {
        // 0.5 sp * 0.7, from the first stem to the last.
        assert_sp(width, 35);
        assert_sp(x2 - x1, heads_gap(&heads) + 7);
    }
    // No hook before the main note: 1.36 sp from head to head.
    assert_sp(heads[2].0 - heads[1].0, 136);
}

fn heads_gap(heads: &[(i32, i32)]) -> i32 {
    (heads[1].0 - heads[0].0) * 100 / SP
}

/// Witness measured on 4.7.4 (`changevisibility.mscx`): three equal grace eighths on the second space have a flat beam whose
/// centre is on the second line.
#[test]
fn flat_grace_beam_lies_on_the_second_line() {
    let list = engrave(r"{ \grace { gis'8 gis'8 gis'8 } gis'8 r8 r4 r2 }");
    let grace = beams(&list);
    assert_eq!(grace.len(), 1, "{grace:?}");
    let (_, y1, _, y2, _) = grace[0];
    assert_eq!(y1, y2);
    let note_y = heads(&list)[0].1;
    // gis' sits on line 6 (3 sp), the second line at 1 sp.
    assert_sp(note_y - (y1 + 35 * SP / 200), 200);
}

#[test]
fn main_beam_continues_over_a_grace_note() {
    let graced = beams(&engrave(r"{ c''8 \grace { d''16 e''16 } c''8 r4 r2 }"));
    let single = engrave(r"{ c''8 \grace d''8 c''8 r4 r2 }");
    // The main beam is full width and alone beside the grace beams.
    let main: Vec<_> = graced.iter().filter(|b| b.4 == SP / 2).collect();
    assert_eq!(main.len(), 1, "{graced:?}");
    assert_eq!(graced.len(), 3, "{graced:?}");
    assert_eq!(beams(&single).len(), 1);
    assert_eq!(hooks(&single), 1);
}

#[test]
fn lone_grace_note_keeps_its_hook() {
    let list = engrave(r"{ \grace d''8 c''1 }");
    assert!(beams(&list).is_empty());
    assert_eq!(hooks(&list), 1);
}

#[test]
fn quarter_grace_notes_are_not_beamed() {
    let list = engrave(r"{ \grace { d''4 e''4 } c''1 }");
    assert!(beams(&list).is_empty());
    assert_eq!(hooks(&list), 0);
}

#[test]
fn graces_before_and_after_a_note_have_two_beams() {
    let list = engrave(r"{ \grace { d''8 e''8 } \afterGrace c''1 { f''8 g''8 } }");
    let beams = beams(&list);
    assert_eq!(beams.len(), 2, "{beams:?}");
    assert_eq!(hooks(&list), 0);
}

#[test]
fn a_quarter_grace_note_ends_the_beam() {
    let list = engrave(r"{ \grace { d''8 e''8 f''4 g''8 } c''1 }");
    assert_eq!(beams(&list).len(), 1);
    // The eighth left alone after the quarter keeps its hook.
    assert_eq!(hooks(&list), 1);
}
