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

//! Fingerings, placed relative to the chord (`tlayout.cpp:2239-2393`,
//! `chordlayout.cpp:3028-3065`).

use scoretk_core::model::{Fingering, Placement, Score, UserOffset};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

/// Rounding of the fixed-point boxes.
const EPS: i32 = SP / 50;

fn read(source: &str) -> Score {
    scoretk_lilypond_import::read_lilypond(source).expect("read")
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

/// Top and bottom staff line centres, top staff first.
fn lines(page: &DisplayList) -> Vec<i32> {
    let mut lines: Vec<i32> = bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|b| (b.1 + b.3) / 2)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// Gives the `rank`th note of the score a fingering.
fn finger(score: &mut Score, rank: usize, text: &str, placement: Option<Placement>) {
    score.notes[rank].fingerings.push(Fingering {
        text: text.into(),
        placement,
        visible: true,
        offset: None,
        autoplace: true,
    });
}

fn fingered(source: &str, text: &str, placement: Option<Placement>) -> DisplayList {
    let mut score = read(source);
    finger(&mut score, 0, text, placement);
    page(&score)
}

fn one(page: &DisplayList) -> Box4 {
    let boxes = bounds(page, ItemKind::Fingering);
    assert_eq!(boxes.len(), 1, "{boxes:?}");
    boxes[0]
}

fn near(value: i32, expected: i32) {
    assert!((value - expected).abs() <= EPS, "{value} != {expected}");
}

#[test]
fn a_fingering_stays_half_a_space_above_the_staff() {
    // `top = min(0, head top) - fingeringMinDistance` (`tlayout.cpp`,
    // `styledef.cpp:1961`); `signe-ornements` measure 4 in the 4.7.4 SVG has
    // the foot of its digit 0.50 sp above the top line.
    let page = fingered(r"\fixed c' { c'4 r r2 }", "1", None);
    near(one(&page).3, lines(&page)[0] - SP / 2);
}

#[test]
fn a_fingering_keeps_clear_of_a_high_note() {
    // Same formula with the head above the staff.
    let page = fingered(r"\fixed c' { a'4 r r2 }", "1", None);
    let head = bounds(&page, ItemKind::Notehead)[0];
    near(one(&page).3, head.1 - SP / 2);
}

#[test]
fn a_fingering_below_stays_half_a_space_under_the_staff() {
    // `bottom = max(staffHeight, head bottom) + fingeringMinDistance`.
    let page = fingered(r"\fixed c' { c'4 r r2 }", "1", Some(Placement::Below));
    near(one(&page).1, lines(&page)[4] + SP / 2);
}

#[test]
fn the_lower_staff_of_a_piano_part_fingers_below() {
    // `Fingering::calculatePlacement`: the last staff of a part with several.
    let mut score =
        read(r#"\new PianoStaff << \new Staff \fixed c' { c'1 } \new Staff \fixed c' { c'1 } >>"#);
    let last = score.notes.len() - 1;
    finger(&mut score, last, "5", None);
    let page = page(&score);
    assert!(one(&page).1 > lines(&page)[9]);
}

#[test]
fn the_second_voice_fingers_below() {
    // `below = voices ? !chord->up() : …`.
    let mut score = read(r"\new Staff << \fixed c' { c'1 } \\ \fixed c' { e1 } >>");
    finger(&mut score, 1, "2", None);
    let page = page(&score);
    assert!(one(&page).1 > lines(&page)[4]);
}

#[test]
fn a_lone_unbeamed_note_among_voices_is_tight() {
    // `tight`: 1.5 sp from the note, 0.8 sp against the stem
    // (`tlayout.cpp:2239-2393`), without looking at the skyline.
    let mut score = read(r"\new Staff << \fixed c' { c'4 r r2 } \\ \fixed c' { e1 } >>");
    finger(&mut score, 0, "1", None);
    let page = page(&score);
    let digit = one(&page);
    let head = bounds(&page, ItemKind::Notehead)[0];
    near((digit.1 + digit.3) / 2, (head.1 + head.3) / 2 - 3 * SP / 2);
    near((digit.0 + digit.2) / 2, (head.0 + head.2) / 2 - 8 * SP / 10);
}

#[test]
fn the_fingerings_of_a_chord_stack_from_the_bottom_note() {
    // Lowest note first (`chordlayout.cpp:3028-3056`), each above the
    // previous one by a quarter of its height (`yd -= d + height * 0.25`);
    // `signe-ornements` measure 6: 0.29 sp between the digits.
    let mut score = read(r"\fixed c' { <c' e' g'>4 r r2 }");
    for (rank, text) in ["1", "3", "5"].into_iter().enumerate() {
        finger(&mut score, rank, text, None);
    }
    let page = page(&score);
    let digits: Vec<(u16, Box4)> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Fingering)
        .map(|item| match item.geometry {
            scoretk_engrave::display::Geometry::Text { codepoint, .. } => {
                (codepoint, item.bbox(&page).expect("ink"))
            }
            _ => panic!("fingering is text"),
        })
        .collect();
    let codes: Vec<u16> = digits.iter().map(|d| d.0).collect();
    assert_eq!(codes, [u16::from(b'1'), u16::from(b'3'), u16::from(b'5')]);
    for pair in digits.windows(2) {
        let (lower, upper) = (pair[0].1, pair[1].1);
        near(lower.1 - upper.3, (upper.3 - upper.1) / 4);
    }
}

#[test]
fn a_fingering_of_a_beamed_note_clears_the_stem() {
    // `top = stem->y() + stem->bbox().top()` for an up beam, then the half
    // space; the beam, in the skyline, stays further than that.
    let page = fingered(r"\fixed c' { c8 c c c r2 }", "1", Some(Placement::Above));
    let digit = one(&page);
    let stem_top = bounds(&page, ItemKind::Stem)
        .iter()
        .map(|b| b.1)
        .min()
        .expect("stem");
    let beam_top = bounds(&page, ItemKind::Beam)
        .iter()
        .map(|b| b.1)
        .min()
        .expect("beam");
    assert!(digit.3 <= stem_top - SP / 2 + EPS);
    assert!(digit.3 <= beam_top - (digit.3 - digit.1) / 4 + EPS);
}

#[test]
fn a_small_staff_reduces_the_fingering() {
    // The text follows the staff's spatium, `Staff::staffMag`.
    let mut score = read(r"\fixed c' { c'4 r r2 }");
    finger(&mut score, 0, "1", None);
    let full = one(&page(&score));
    score.staves[0].small = true;
    let small_page = page(&score);
    let small = one(&small_page);
    near(small.3 - small.1, (full.3 - full.1) * 7 / 10);
    near(small.3, lines(&small_page)[0] - SP * 7 / 20);
}

#[test]
fn a_user_offset_moves_the_fingering_by_staff_spaces() {
    // `Pid::OFFSET` (`tlayout.cpp:2303-2329`): `EngravingItem::pos()` adds
    // `m_offset` to `ldata()->pos()`, in staff spaces.
    let source = r"\fixed c' { c'4 r r2 }";
    let base = one(&fingered(source, "1", None));
    let mut score = read(source);
    finger(&mut score, 0, "1", None);
    score.notes[0].fingerings[0].offset = Some(UserOffset { x: 1.0, y: -4.0 });
    let shifted = one(&page(&score));
    near(shifted.0 - base.0, SP);
    near(shifted.1 - base.1, -4 * SP);

    // At a reduced staff magnitude the offset follows the staff's spatium.
    let mut small = read(source);
    finger(&mut small, 0, "1", None);
    small.staves[0].small = true;
    let small_base = one(&page(&small));
    let mut small_shifted = read(source);
    finger(&mut small_shifted, 0, "1", None);
    small_shifted.notes[0].fingerings[0].offset = Some(UserOffset { x: 1.0, y: -4.0 });
    small_shifted.staves[0].small = true;
    let small_digit = one(&page(&small_shifted));
    near(small_digit.0 - small_base.0, SP * 7 / 10);
    near(small_digit.1 - small_base.1, -4 * SP * 7 / 10);
}

#[test]
fn without_autoplace_a_fingering_uses_the_note_origin_and_its_offset() {
    // `layoutFingering` (`tlayout.cpp:2392-2394`): without autoplace,
    // `ldata->pos()` stays at the origin; only the user offset moves the item.
    let source = r"\fixed c' { c'4 r r2 }";
    let mut score = read(source);
    finger(&mut score, 0, "2", None);
    let fingering = score.notes[0].fingerings.last_mut().expect("fingering");
    fingering.autoplace = false;
    fingering.offset = Some(UserOffset { x: 1.5, y: 2.0 });
    let page = page(&score);
    let digit = one(&page);
    let head = bounds(&page, ItemKind::Notehead)[0];
    near((digit.0 + digit.2) / 2, head.0 + 3 * SP / 2);
    near((digit.1 + digit.3) / 2, (head.1 + head.3) / 2 + 2 * SP);
}

#[test]
fn an_undrawable_or_invisible_fingering_changes_nothing() {
    let source = r"\fixed c' { c'4( e') <c' e'>2~ q1 }";
    let reference = page(&read(source));
    let mut score = read(source);
    finger(&mut score, 0, "<sym>fingering1</sym>", None);
    finger(&mut score, 1, "", None);
    finger(&mut score, 1, "1", None);
    score.notes[1]
        .fingerings
        .last_mut()
        .expect("pushed")
        .visible = false;
    assert_eq!(page(&score).items, reference.items);
}
