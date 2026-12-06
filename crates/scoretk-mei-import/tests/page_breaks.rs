// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tests de lecture des ruptures MEI.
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

//! `<pb type="mscore-manual"/>` porte une rupture de page,
//! `<sb type="mscore-manual"/>` une rupture de système (`meiexporter.cpp:281-309`).

use scoretk_mei_import::read_mei;

fn mei(break_element: &str) -> String {
    format!(
        r#"<mei xmlns="http://www.music-encoding.org/ns/mei" meiversion="5.1">
  <music><body><mdiv><score>
    <scoreDef><staffGrp><staffDef n="1" lines="5" meter.count="4" meter.unit="4">
      <clef shape="G" line="2"/>
    </staffDef></staffGrp></scoreDef>
    <section>
      <measure n="1"><staff n="1"><layer n="1">
        <note dur="1" pname="c" oct="4"/>
      </layer></staff></measure>
      {break_element}
      <measure n="2"><staff n="1"><layer n="1">
        <note dur="1" pname="d" oct="4"/>
      </layer></staff></measure>
    </section>
  </score></mdiv></body></music>
</mei>"#
    )
}

#[test]
fn page_break_est_lu() {
    let score = read_mei(mei(r#"<pb type="mscore-manual"/>"#).as_bytes()).expect("lecture MEI");
    assert_eq!(score.measures.len(), 2);
    assert!(score.measures[0].page_break);
    assert!(score.measures[0].line_break);
    assert!(!score.measures[1].page_break);
}

#[test]
fn system_break_est_lu_sans_page() {
    let score = read_mei(mei(r#"<sb type="mscore-manual"/>"#).as_bytes()).expect("lecture MEI");
    assert!(score.measures[0].line_break);
    assert!(!score.measures[0].page_break);
}
