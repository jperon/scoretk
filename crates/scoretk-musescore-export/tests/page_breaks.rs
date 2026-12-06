// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'écriture des sauts de page MuseScore.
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

//! `TWrite::write(const LayoutBreak*)` distingue `LayoutBreakType::PAGE` de
//! `LINE` (`engraving/dom/layoutbreak.h:66-67`) : l'écrivain doit conserver le
//! sous-type lu, sans doubler le saut.

use scoretk_core::model::Score;
use scoretk_musescore_import::MsczContainer;

fn lire(subtype: &str) -> Score {
    let mscx = format!(
        r#"<museScore version="4.70"><Score>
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

fn relire(mscx: &str) -> Score {
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("relecture")
}

#[test]
fn page_break_est_ecrit_et_relu() {
    let ecrit = scoretk_musescore_export::write_mscx(&lire("page")).expect("écriture");
    assert!(ecrit.contains("<subtype>page</subtype>"), "{ecrit}");
    assert!(
        ecrit.matches("<LayoutBreak>").count() == 1,
        "un seul saut par mesure : {ecrit}"
    );
    let relu = relire(&ecrit);
    assert!(relu.measures[0].page_break);
    assert!(relu.measures[0].line_break);
}

#[test]
fn line_break_reste_line() {
    let ecrit = scoretk_musescore_export::write_mscx(&lire("line")).expect("écriture");
    assert!(ecrit.contains("<subtype>line</subtype>"), "{ecrit}");
    assert!(!ecrit.contains("<subtype>page</subtype>"), "{ecrit}");
    let relu = relire(&ecrit);
    assert!(relu.measures[0].line_break);
    assert!(!relu.measures[0].page_break);
}
