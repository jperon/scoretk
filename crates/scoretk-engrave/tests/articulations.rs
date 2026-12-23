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

//! Chord articulations reach the page, keep clear of slurs and push the
//! dynamics; a score without them is engraved as before.

use scoretk_core::model::{Articulation, ArticulationType, ChordRestKind, Track};
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

fn engrave(source: &str) -> DisplayList {
    let score = scoretk_lilypond_import::read_lilypond(source).expect("read");
    Engraver::from_score(&score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

#[test]
fn every_articulation_is_one_item_under_or_over_its_note() {
    // Stems up: staccato below the head, accent below the staff.
    let page = engrave(r#"\fixed c' { g4-. f4-> }"#);
    let signs = bounds(&page, ItemKind::Articulation);
    let heads = bounds(&page, ItemKind::Notehead);
    assert_eq!(signs.len(), 2);
    for (sign, head) in signs.iter().zip(&heads) {
        assert!(sign.1 >= head.3, "sign {sign:?} below head {head:?}");
    }
}

#[test]
fn without_articulation_nothing_changes() {
    // Ties and slurs are drawn in two passes around the articulations; a
    // hidden one must leave every item where it was.
    let source = r#"\fixed c' { g4( a b~ b) c'2( d'2) }"#;
    let plain = engrave(source);
    let mut score = scoretk_lilypond_import::read_lilypond(source).expect("read");
    for measure in &mut score.measures {
        for segment in &mut measure.segments {
            let Some(cr) = segment.chord_rest_mut(Track::from_raw(0)) else {
                continue;
            };
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                let mut hidden = Articulation::new(ArticulationType::Staccato);
                hidden.visible = false;
                chord.articulations.push(hidden);
            }
        }
    }
    let hidden = Engraver::from_score(&score).expect("engrave").page(0);
    assert_eq!(plain.items, hidden.items);
}

#[test]
fn a_slur_starts_beyond_the_staccato() {
    // All stems up, so the slur shares the staccato's side: with the former
    // `b c'` (stems down) `isDirectionMixture` puts it above
    // (`slurtielayout.cpp:2626-2629`).
    let page = engrave(r#"\fixed c' { g4-.( a a g) }"#);
    let sign = bounds(&page, ItemKind::Articulation)[0];
    let slur = bounds(&page, ItemKind::Slur)[0];
    assert!(
        slur.0 >= sign.0 && slur.3 > sign.3,
        "slur {slur:?}, sign {sign:?}"
    );
}

#[test]
fn a_dynamic_is_pushed_below_the_accent() {
    let page = engrave(r#"\fixed c' { c4->\f d e f }"#);
    let sign = bounds(&page, ItemKind::Articulation)[0];
    let dynamic = bounds(&page, ItemKind::Dynamic)[0];
    assert!(dynamic.1 >= sign.3, "dynamic {dynamic:?}, sign {sign:?}");
}
