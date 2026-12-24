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

//! `<visible>0</visible>` on points d'orgue, key and time signatures and
//! noteheads: the element keeps its musical effect and is not drawn.

use scoretk_core::model::Score;
use scoretk_engrave::{DisplayList, Engraver, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

const HIDDEN: &str = "<visible>0</visible>";

/// One 4/4 staff, one `<voice>` body per measure.
fn score(measures: &[String]) -> Score {
    let measures: String = measures
        .iter()
        .map(|voice| format!("<Measure><voice>{voice}</voice></Measure>"))
        .collect();
    let xml = format!(
        "<?xml version=\"1.0\"?><museScore version=\"4.60\"><Score>\
         <Division>480</Division><Part><Staff id=\"1\"/><Instrument/></Part>\
         <Staff id=\"1\">{measures}</Staff></Score></museScore>"
    );
    let container = MsczContainer::from_bytes(xml.as_bytes()).unwrap();
    read_score(&container).unwrap()
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::default())
        .expect("engrave")
        .page(0)
}

fn count(page: &DisplayList, kind: ItemKind) -> usize {
    page.items.iter().filter(|item| item.kind == kind).count()
}

fn whole_note() -> String {
    "<Chord><durationType>whole</durationType><Note><pitch>67</pitch><tpc>15</tpc></Note></Chord>"
        .to_owned()
}

#[test]
fn a_hidden_fermata_is_not_drawn() {
    let fermata = |extra: &str| {
        format!(
            "<Fermata><subtype>fermataAbove</subtype>{extra}</Fermata>{}",
            whole_note()
        )
    };
    let shown = page(&score(&[fermata(""), fermata("")]));
    assert_eq!(count(&shown, ItemKind::Fermata), 2);
    let hidden = page(&score(&[fermata(""), fermata(HIDDEN)]));
    assert_eq!(count(&hidden, ItemKind::Fermata), 1);
}

fn key(fifths: i8, extra: &str) -> String {
    format!("<KeySig>{extra}<concertKey>{fifths}</concertKey></KeySig>")
}

fn time(n: u8, d: u8, extra: &str) -> String {
    format!("<TimeSig>{extra}<sigN>{n}</sigN><sigD>{d}</sigD></TimeSig>")
}

fn boxes(page: &DisplayList, kind: ItemKind) -> Vec<(i32, i32, i32, i32)> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

/// Two-flat key and 2/2 in the second of three measures, after a 4/4 opening.
fn changing(extra: &str, broken: bool) -> Score {
    let first = format!("{}{}", time(4, 4, ""), whole_note());
    let second = format!("{}{}{}", key(-2, extra), time(2, 2, extra), whole_note());
    let mut score = score(&[first, second, whole_note()]);
    if broken {
        score.measures[0].line_break = true;
    }
    score
}

#[test]
fn hidden_signatures_take_no_room_inside_a_system() {
    let plain = page(&score(&[
        format!("{}{}", time(4, 4, ""), whole_note()),
        whole_note(),
        whole_note(),
    ]));
    let hidden = page(&changing(HIDDEN, false));
    assert_eq!(count(&hidden, ItemKind::Accidental), 0);
    assert_eq!(
        count(&hidden, ItemKind::TimeSig),
        count(&plain, ItemKind::TimeSig)
    );
    assert_eq!(
        boxes(&hidden, ItemKind::Notehead),
        boxes(&plain, ItemKind::Notehead)
    );
    assert_eq!(
        boxes(&hidden, ItemKind::BarLine),
        boxes(&plain, ItemKind::BarLine)
    );
}

/// The courtesy at the end of the previous system is a new, visible element;
/// the header of the next system reuses the hidden one.
#[test]
fn a_hidden_signature_opening_a_system_keeps_its_courtesy_only() {
    let shown = page(&changing("", true));
    let hidden = page(&changing(HIDDEN, true));
    // Courtesy and header each draw two flats and the two digits of 2/2.
    assert_eq!(count(&shown, ItemKind::Accidental), 4);
    assert_eq!(count(&hidden, ItemKind::Accidental), 2);
    assert_eq!(
        count(&shown, ItemKind::TimeSig) - count(&hidden, ItemKind::TimeSig),
        2
    );
}

fn note(pitch: u8, tpc: i8, extra: &str) -> String {
    format!("<Note>{extra}<pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note>")
}

fn quarter(notes: &str) -> String {
    format!("<Chord><durationType>quarter</durationType>{notes}</Chord>")
}

/// A hidden middle C: the stem stays, the head and its ledger line go.
#[test]
fn a_hidden_note_keeps_its_stem_only() {
    let c4 = |extra: &str| quarter(&note(60, 14, extra));
    let shown = page(&score(&[c4("").repeat(4)]));
    let hidden = page(&score(&[c4("").repeat(3) + &c4(HIDDEN)]));
    assert_eq!(count(&hidden, ItemKind::Notehead), 3);
    assert_eq!(count(&hidden, ItemKind::LedgerLine), 3);
    assert_eq!(
        boxes(&hidden, ItemKind::Stem),
        boxes(&shown, ItemKind::Stem)
    );
}

/// The hidden note of a second still sets the stem length, and no head is
/// pushed across the stem for it.
#[test]
fn a_hidden_note_of_a_second_does_not_mirror_the_other() {
    let low = note(67, 15, "");
    let second = |extra: &str| quarter(&format!("{low}{}", note(69, 17, extra)));
    let alone = page(&score(&[quarter(&low)]));
    let shown = page(&score(&[second("")]));
    let hidden = page(&score(&[second(HIDDEN)]));
    assert_eq!(count(&hidden, ItemKind::Notehead), 1);
    assert_eq!(
        boxes(&hidden, ItemKind::Notehead),
        boxes(&alone, ItemKind::Notehead)
    );
    assert_eq!(
        boxes(&hidden, ItemKind::Stem),
        boxes(&shown, ItemKind::Stem)
    );
}
