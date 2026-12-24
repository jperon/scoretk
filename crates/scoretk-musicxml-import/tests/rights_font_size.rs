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

//! Taille du crédit `rights` : `exportmusicxml.cpp:1619` l'écrit avec
//! `footerFontSize` ; le lecteur la restaure dans `footer_font_size` et
//! `copyright_font_size` pour que l'aller-retour ne la perde pas.

use scoretk_musicxml_import::read_musicxml;

fn document(credits: &str) -> Vec<u8> {
    format!(
        r#"<score-partwise version="4.0">
  {credits}
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>
  </measure></part>
</score-partwise>"#
    )
    .into_bytes()
}

fn rights(size: Option<&str>) -> String {
    let attribute = size.map_or_else(String::new, |value| format!(" font-size=\"{value}\""));
    format!(
        r#"<credit page="1">
    <credit-type>rights</credit-type>
    <credit-words{attribute}>Copyright</credit-words>
  </credit>"#
    )
}

#[test]
fn taille_rights_est_lue_dans_les_deux_champs() {
    let score = read_musicxml(&document(&rights(Some("8")))).expect("lecture");
    assert_eq!(score.engraving.style.footer_font_size, 8.0);
    assert_eq!(score.engraving.style.copyright_font_size, 8.0);
}

#[test]
fn rights_sans_taille_garde_les_defauts() {
    let score = read_musicxml(&document(&rights(None))).expect("lecture");
    assert_eq!(score.engraving.style.footer_font_size, 9.0);
    assert_eq!(score.engraving.style.copyright_font_size, 9.0);
}

#[test]
fn rights_taille_invalide_est_ignoree() {
    for size in ["0", "-2", "NaN", "inf", "abc"] {
        let score = read_musicxml(&document(&rights(Some(size)))).expect("lecture");
        assert_eq!(score.engraving.style.footer_font_size, 9.0, "taille {size}");
        assert_eq!(
            score.engraving.style.copyright_font_size, 9.0,
            "taille {size}"
        );
    }
}

#[test]
fn premier_rights_portant_une_taille_valide_gagne() {
    let credits = format!(
        "{}{}{}",
        rights(None),
        rights(Some("8")),
        rights(Some("12"))
    );
    let score = read_musicxml(&document(&credits)).expect("lecture");
    assert_eq!(score.engraving.style.footer_font_size, 8.0);
    assert_eq!(score.engraving.style.copyright_font_size, 8.0);
}
