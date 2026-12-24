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
// this program. See <https://www.gnu.org/licenses/gpl-3.0.html>.

//! First-system indentation on screen pages, and overfull systems whose
//! fixed parts leave no room.

use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const SP: i32 = 1024;

/// A score of `parts` flutes holding one 4/4 measure of `notes` (identical in
/// every part), preceded by `frame` in the first staff.
fn score(parts: usize, frame: &str, key: i8, notes: &str) -> scoretk_core::model::Score {
    let mut declarations = String::new();
    let mut staves = String::new();
    for id in 1..=parts {
        declarations.push_str(&format!(
            r#"<Part id="{id}"><Staff id="{id}"><StaffType group="pitched"><name>stdNormal</name></StaffType></Staff>
<trackName>Flute</trackName><Instrument id="flute"><longName>Flute</longName></Instrument></Part>"#
        ));
        let frame = if id == 1 { frame } else { "" };
        staves.push_str(&format!(
            r#"<Staff id="{id}">{frame}<Measure><voice><KeySig><concertKey>{key}</concertKey></KeySig>
<TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>{notes}</voice></Measure></Staff>"#
        ));
    }
    let mscx = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><museScore version="4.60"><Score>
<Division>480</Division>{declarations}{staves}</Score></museScore>"#
    );
    read_score(&MsczContainer::from_bytes(mscx.as_bytes()).expect("container")).expect("score")
}

fn chords(duration: &str, count: usize) -> String {
    format!(
        "<Chord><durationType>{duration}</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>"
    )
    .repeat(count)
}

fn page(score: &scoretk_core::model::Score, spec: PageSpec) -> (DisplayList, PageSpec) {
    let engraver = Engraver::new(score, spec).expect("engrave");
    (engraver.page(0), engraver.spec().clone())
}

/// Room left of the first staff line, from the left margin.
fn indent((list, spec): &(DisplayList, PageSpec)) -> i32 {
    let left = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, .. } => Some(x),
            _ => None,
        })
        .min()
        .expect("a staff line");
    left - spec.margin_left
}

const HBOX: &str = "<HBox><width>5</width></HBox>";

#[test]
fn a_screen_page_without_instrument_names_has_no_first_system_indent() {
    for frame in ["", HBOX] {
        let score = score(1, frame, 0, &chords("quarter", 4));
        let screen = page(&score, PageSpec::for_screen_with_score(600, 800, &score));
        assert_eq!(indent(&screen), 0, "frame {frame:?}");
    }
}

#[test]
fn a_printed_page_keeps_its_first_system_indent() {
    let plain = score(1, "", 0, &chords("quarter", 4));
    let paper = page(&plain, PageSpec::from_score(&plain));
    assert_eq!(indent(&paper), 5 * SP);
    // The leading horizontal frame comes on top of the style's indentation.
    let framed = score(1, HBOX, 0, &chords("quarter", 4));
    let paper = page(&framed, PageSpec::from_score(&framed));
    assert_eq!(indent(&paper), 10 * SP);
}

#[test]
fn a_screen_page_keeps_the_room_of_instrument_names() {
    let score = score(2, "", 0, &chords("quarter", 4));
    let screen = page(&score, PageSpec::for_screen_with_score(600, 800, &score));
    assert!(indent(&screen) > 0);
}

/// Right edge of the rightmost note head and right edge of the screen.
fn last_head(width: u32, scale: f64, frame: &str, key: i8) -> (i32, i32) {
    let score = score(1, frame, key, &chords("16th", 16));
    let spec = PageSpec::for_screen_with_score_at(width, 800, &score, scale, 1.0);
    let (list, spec) = page(&score, spec);
    let head = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { x, .. } | Geometry::Path { x, .. } => Some(x),
            _ => None,
        })
        .max()
        .expect("a note head");
    (head, spec.printable_width + 2 * spec.margin_left)
}

/// The clef, four sharps and time signature already fill a 360 px screen at
/// scale 2: no room is left for the notes, which are squeezed to the maximum
/// instead of running at their natural width far beyond the screen.
#[test]
fn a_measure_with_no_room_left_keeps_its_heads_on_the_screen() {
    let (head, edge) = last_head(360, 2.0, "", 4);
    // A black note head is under 1.5 sp wide.
    assert!(
        head + 3 * SP / 2 < edge,
        "last head at {head}, screen edge {edge}"
    );
}
