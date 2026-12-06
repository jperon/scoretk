// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests de lecture des sauts de page MuseScore.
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

//! `<LayoutBreak><subtype>page</subtype>` est lu comme un saut de page, pas
//! comme un simple saut de système (`LayoutBreak::isPageBreak`,
//! `engraving/dom/layoutbreak.h:66-69`).

use scoretk_musescore_import::MsczContainer;

fn partition(version: &str, subtype: &str) -> scoretk_core::model::Score {
    let mscx = format!(
        r#"<museScore version="{version}"><Score>
  <Division>480</Division>
  <Part id="1"><Instrument><Channel><program value="0"/></Channel></Instrument><Staff id="1"/></Part>
  <Staff id="1">
    <Measure><voice><Chord><durationType>whole</durationType>
      <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice>
      <LayoutBreak><subtype>{subtype}</subtype></LayoutBreak></Measure>
    <Measure><voice><Chord><durationType>whole</durationType>
      <Note><pitch>62</pitch><tpc>16</tpc></Note></Chord></voice></Measure>
    </Staff>
  </Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

#[test]
fn page_break_est_lu_en_4x() {
    let score = partition("4.70", "page");
    assert_eq!(score.measures.len(), 2);
    assert!(score.measures[0].page_break);
    assert!(score.measures[0].line_break);
    assert!(!score.measures[1].page_break);
}

#[test]
fn page_break_est_lu_en_3x() {
    let score = partition("3.01", "page");
    assert_eq!(score.measures.len(), 2);
    assert!(score.measures[0].page_break);
    assert!(score.measures[0].line_break);
}

#[test]
fn line_break_reste_un_saut_de_systeme() {
    for version in ["3.01", "4.70"] {
        let score = partition(version, "line");
        assert!(score.measures[0].line_break, "{version}");
        assert!(!score.measures[0].page_break, "{version}");
    }
}
