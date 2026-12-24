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

//! Chord ornaments, placed in the articulations' stack
//! (`chordlayout.cpp:781-1176`) with their accidentals (`tlayout.cpp:4180`).

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRestKind, Ornament, OrnamentAccidental, OrnamentType,
    Placement, Score, Track,
};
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

fn each_chord(score: &mut Score, mut change: impl FnMut(&mut Chord)) {
    for measure in &mut score.measures {
        for segment in &mut measure.segments {
            if let Some(cr) = segment.chord_rest_mut(Track::from_raw(0)) {
                if let ChordRestKind::Chord(chord) = &mut cr.kind {
                    change(chord);
                }
            }
        }
    }
}

fn staff_top(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|b| (b.1 + b.3) / 2)
        .min()
        .expect("staff")
}

#[test]
fn an_ornament_goes_above_the_staff() {
    // `!(track % 2)`: up whatever the stem; `staffTopY` is
    // `-propertyDistanceHead` for a chord inside the staff
    // (`chordlayout.cpp:1056`). The 4.7.4 SVG of `changevisibility` has the
    // foot of its turn 0.41 sp above the top line.
    let page = page(&read(r#"\fixed c' { c4\turn e4\trill }"#));
    let signs = bounds(&page, ItemKind::Ornament);
    assert_eq!(signs.len(), 2);
    let top = staff_top(&page);
    for sign in &signs {
        let gap = top - sign.3;
        assert!(
            (gap - SP * 4 / 10).abs() <= SP / 10,
            "gap {gap}, sign {sign:?}"
        );
    }
}

#[test]
fn an_ornament_keeps_clear_of_a_high_note() {
    // Stem down: `chordTopY` is the head less `propertyDistanceHead` 0.4 sp.
    let page = page(&read(r#"\fixed c'' { c'4\mordent }"#));
    let sign = bounds(&page, ItemKind::Ornament)[0];
    let head = bounds(&page, ItemKind::Notehead)[0];
    let gap = head.1 - sign.3;
    assert!(
        (gap - SP * 4 / 10).abs() <= SP / 10,
        "gap {gap}, {sign:?} {head:?}"
    );
    // Centred on the head (`headSideX` less `opticalCenter`).
    assert!(((sign.0 + sign.2) - (head.0 + head.2)).abs() <= 2 * EPS);
}

#[test]
fn an_explicit_anchor_puts_it_below() {
    let mut score = read(r#"\fixed c' { a4\turn }"#);
    each_chord(&mut score, |chord| {
        chord.ornaments[0].placement = Some(Placement::Below);
    });
    let page = page(&score);
    let sign = bounds(&page, ItemKind::Ornament)[0];
    let head = bounds(&page, ItemKind::Notehead)[0];
    assert!(sign.1 >= head.3, "sign {sign:?}, head {head:?}");
}

#[test]
fn with_voices_an_ornament_follows_the_stem() {
    // `hasVoices` and `ArticulationAnchor::AUTO`: `up = chord->up()`
    // (`chordlayout.cpp:826-827`).
    let page = page(&read(r#"\fixed c' { << { c'2\turn } \\ { e2\turn } >> }"#));
    let signs = bounds(&page, ItemKind::Ornament);
    assert_eq!(signs.len(), 2);
    let top = staff_top(&page);
    assert_eq!(signs.iter().filter(|s| s.3 < top).count(), 1, "{signs:?}");
    assert_eq!(
        signs.iter().filter(|s| s.1 > top + 4 * SP).count(),
        1,
        "{signs:?}"
    );
}

fn with_accidentals(source: &str) -> DisplayList {
    let mut score = read(source);
    each_chord(&mut score, |chord| {
        for ornament in &mut chord.ornaments {
            ornament.accidentals = [Placement::Above, Placement::Below]
                .map(|placement| OrnamentAccidental {
                    accidental: Accidental::new(AccidentalType::Sharp),
                    placement,
                })
                .to_vec();
        }
    });
    page(&score)
}

#[test]
fn the_accidentals_are_small_and_centred_above_and_below() {
    // `tlayout.cpp:4189-4214`: mag 0.6, 0.35 sp from the symbol. The 4.7.4
    // SVG of `changevisibility`: 0.35 sp on each side of its turn, the sharps
    // 0.59 sp wide and centred on it.
    let page = with_accidentals(r#"\fixed c' { e2\turn r2 }"#);
    let sign = bounds(&page, ItemKind::Ornament)[0];
    let sharps = bounds(&page, ItemKind::Accidental);
    assert_eq!(sharps.len(), 2);
    let (above, below) = (sharps[0], sharps[1]);
    assert!(
        (sign.1 - above.3 - SP * 35 / 100).abs() <= EPS,
        "{sharps:?}"
    );
    assert!(
        (below.1 - sign.3 - SP * 35 / 100).abs() <= EPS,
        "{sharps:?}"
    );
    for sharp in sharps {
        assert!(((sharp.0 + sharp.2) - (sign.0 + sign.2)).abs() <= 2 * EPS);
        assert!(sharp.2 - sharp.0 < SP * 7 / 10);
    }
}

#[test]
fn an_ornament_stacks_over_the_staccato() {
    // The staccato stays next to the head, the ornament goes
    // `articulationMinDistance` 0.4 sp further (`chordlayout.cpp:1092-1099`).
    let page = page(&read(r#"\fixed c'' { c'4-.\trill }"#));
    let staccato = bounds(&page, ItemKind::Articulation)[0];
    let sign = bounds(&page, ItemKind::Ornament)[0];
    assert!(
        staccato.1 - sign.3 >= SP * 4 / 10 - EPS,
        "{staccato:?} {sign:?}"
    );
}

#[test]
fn an_ornament_moves_past_the_slur() {
    // `layoutArticulations3` (`chordlayout.cpp:1184-1240`): the ornament of a
    // slur's end chord leaves `articulationMinDistance` to the slur.
    let rise = |source: &str| {
        let page = page(&read(source));
        bounds(&page, ItemKind::Ornament)[0].3 - staff_top(&page)
    };
    let slurred = rise(r#"\fixed c' { c''4\turn( c''4) }"#);
    let plain = rise(r#"\fixed c' { c''4\turn c''4 }"#);
    assert!(slurred <= plain - SP * 4 / 10 + EPS, "{slurred} {plain}");
}

#[test]
fn an_accidental_below_clears_the_staff_line() {
    // The staff lines are in the skyline (`systemlayout.cpp:1617`):
    // `articulationMinDistance` over the top line's ink, as in the SVG of
    // MuseScore for `changevisibility` (0.46 sp over the line's centre).
    let page = with_accidentals(r#"\fixed c' { c4\turn }"#);
    let signs = bounds(&page, ItemKind::Accidental);
    let over = staff_top(&page) - signs.last().unwrap().3;
    assert!((over - SP * 455 / 1000).abs() <= EPS, "{over}");
}

#[test]
fn an_invisible_ornament_changes_nothing() {
    let source = r#"\fixed c' { g4( a b) c' }"#;
    let plain = page(&read(source));
    let mut score = read(source);
    each_chord(&mut score, |chord| {
        let mut hidden = Ornament::new(OrnamentType::Turn);
        hidden.visible = false;
        chord.ornaments.push(hidden);
    });
    assert_eq!(plain.items, page(&score).items);
}

#[test]
fn an_ornament_of_a_grace_note_is_small() {
    // `Articulation::mag`: the chord's magnitude.
    let mut score = read(r#"\fixed c' { \grace g8 e4\turn }"#);
    each_chord(&mut score, |chord| {
        for grace in &mut chord.grace_chords {
            grace
                .chord
                .ornaments
                .push(Ornament::new(OrnamentType::Turn));
        }
    });
    let page = page(&score);
    let signs = bounds(&page, ItemKind::Ornament);
    assert_eq!(signs.len(), 2);
    let width = |b: Box4| b.2 - b.0;
    assert!(width(signs[0]) < width(signs[1]), "{signs:?}");
}
