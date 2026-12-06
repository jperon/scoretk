// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests d'écriture des sauts LilyPond.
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

//! `\pageBreak` et `\break` sont deux commandes distinctes du lecteur LilyPond
//! (`lily/parser.yy`) : l'écrivain doit rendre le sous-type du saut.

use scoretk_musescore_import::MsczContainer;

fn score() -> scoretk_core::model::Score {
    let mscx = r#"<museScore version="4.70"><Score>
  <Division>480</Division>
  <Part id="1"><Instrument><Channel><program value="0"/></Channel></Instrument><Staff id="1"/></Part>
  <Staff id="1">
    <Measure><voice><Chord><durationType>whole</durationType>
      <Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure>
    <Measure><voice><Chord><durationType>whole</durationType>
      <Note><pitch>62</pitch><tpc>16</tpc></Note></Chord></voice></Measure>
    </Staff>
  </Score></museScore>"#;
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

#[test]
fn saut_de_page_ecrit_pagebreak() {
    let mut score = score();
    score.measures[0].set_page_break();
    let ly = scoretk_lilypond_export::write_lilypond(&score).expect("écriture");
    assert!(ly.contains(r"\pageBreak"), "{ly}");
    assert!(!ly.contains(r"\break"), "{ly}");
}

#[test]
fn saut_de_systeme_ecrit_break() {
    let mut score = score();
    score.measures[0].line_break = true;
    let ly = scoretk_lilypond_export::write_lilypond(&score).expect("écriture");
    assert!(ly.contains(r"\break"), "{ly}");
    assert!(!ly.contains(r"\pageBreak"), "{ly}");
}
