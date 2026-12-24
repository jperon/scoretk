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

//! Nested n-olets: manual `<p1>`/`<p2>` offsets and automatic placement.

use scoretk_core::model::Score;
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn corpus(name: &str) -> Score {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("corpus")
            .join("v3")
            .join(name),
    )
    .expect("corpus");
    let container = MsczContainer::from_bytes(&bytes).expect("container");
    read_score(&container).expect("score")
}

fn render(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

/// `testTuplets8` measure 1: the outer triplet has `<autoplace>0</autoplace>`
/// and `<p1 y="-3.49515"/>`; `TupletLayout::layoutBracket`
/// (`tupletlayout.cpp:533-534`) adds the user offsets before `l2l`/`l2r`, so
/// the outer bracket rises above the nested quintuplet number.
#[test]
fn manual_offsets_raise_the_outer_bracket_above_the_nested_number() {
    let score = corpus("testTuplets8.mscx");
    let page = render(&score);
    let measure_item = |item: &&DisplayItem| {
        item.kind == ItemKind::Tuplet && item.source.measure_ordinal() == Some(0)
    };
    let bracket: Vec<&DisplayItem> = page
        .items
        .iter()
        .filter(measure_item)
        .filter(|item| !matches!(item.geometry, Geometry::Text { .. }))
        .collect();
    assert!(!bracket.is_empty(), "the outer triplet has a bracket");
    let bracket_bottom = bracket
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|bbox| bbox.3)
        .max()
        .expect("bracket ink");
    let five = page
        .items
        .iter()
        .filter(measure_item)
        .find(|item| {
            matches!(
                item.geometry,
                Geometry::Text { codepoint, .. } if codepoint == u16::from(b'5')
            )
        })
        .expect("nested quintuplet number");
    let five_top = five.bbox(&page).expect("number ink").1;
    assert!(
        bracket_bottom < five_top,
        "outer bracket bottom {bracket_bottom} must clear the nested 5 at {five_top}"
    );

    // Without the offsets the left hook sits lower by `user_p1.y`.
    let mut plain = score.clone();
    for tuplet in &mut plain.tuplets {
        tuplet.user_p1 = Default::default();
        tuplet.user_p2 = Default::default();
    }
    let base_page = render(&plain);
    let left_hook_top = |list: &DisplayList| {
        // Relative to the staff top: a taller bracket shifts the whole system
        // down in the page layout.
        let staff_top = list
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| item.bbox(list))
            .map(|bbox| bbox.1)
            .min()
            .expect("staff lines");
        let hook = list
            .items
            .iter()
            .filter(|item| {
                item.kind == ItemKind::Tuplet
                    && item.source.measure_ordinal() == Some(0)
                    && matches!(item.geometry, Geometry::Rect { .. })
            })
            .filter_map(|item| item.bbox(list))
            .min_by_key(|bbox| bbox.0)
            .expect("left hook")
            .1;
        hook - staff_top
    };
    let expected = (-(3.49515_f64) * 1024.0).round() as i32;
    let moved = left_hook_top(&page) - left_hook_top(&base_page);
    assert!(
        (moved - expected).abs() <= 2,
        "left hook moved by {moved}, expected {expected}"
    );
}
