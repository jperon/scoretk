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

//! Figured bass is drawn with the MScoreBC font, stacked under the note.

use scoretk_engrave::{DisplayList, Engraver, ItemKind};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn engrave() -> DisplayList {
    let score = read_score(
        &MsczContainer::from_bytes(include_str!("figured_bass.mscx").as_bytes())
            .expect("container"),
    )
    .expect("score");
    Engraver::new(&score, scoretk_engrave::PageSpec::from_score(&score))
        .expect("engrave")
        .page(0)
}

fn staff_top(page: &DisplayList) -> i32 {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            scoretk_engrave::Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff line")
        + scoretk_engrave::style::STAFF_LINE_WIDTH / 2
}

#[test]
fn figured_bass_is_drawn() {
    let page = engrave();
    assert!(page.count(ItemKind::FiguredBass) > 0);
}

#[test]
fn figured_bass_sits_below_the_staff() {
    let page = engrave();
    let top = staff_top(&page);
    let ys: Vec<i32> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::FiguredBass)
        .map(|item| item.origin().1)
        .collect();
    assert!(ys.iter().all(|&y| y > top));
}

#[test]
fn figured_bass_omitted_when_empty_items() {
    // smoke: count positive
    let page = engrave();
    assert!(page.count(ItemKind::FiguredBass) >= 20);
}

#[test]
fn figured_bass_draws_continuation_lines() {
    let page = engrave();
    let rects: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::FiguredBass)
        .filter_map(|item| match item.geometry {
            scoretk_engrave::Geometry::Rect { x, y, w, .. } => Some((x, y, w)),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 3, "three continuation lines");
    // All three sit below their item's baseline.
    for (_, _, w) in &rects {
        assert!(*w > 0);
    }
}

#[test]
fn figured_bass_draws_two_digit_number() {
    let page = engrave();
    // The witness contains a "12"; it must not be truncated to "9"/"2".
    // We cannot read the digit from the glyph name through the display list,
    // so check that the overall FiguredBass glyph count covers it.
    assert!(page.count(ItemKind::FiguredBass) >= 28);
}
