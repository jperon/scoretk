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
