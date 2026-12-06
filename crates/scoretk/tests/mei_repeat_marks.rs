// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit des marqueurs de reprise dupliqués par
// voix dans un LilyPond. Rédigé en Rust en 2026, sans code C++ distribué.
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

//! `morandi-courons.ly` porte le même `\repeat segno` (et son `\fine`) dans
//! chacune de ses quatre voix. Le lecteur LilyPond créait donc quatre marqueurs
//! identiques par fact, dont deux sur la même portée ; le writer MEI les
//! écrivait tous, contre un seul dans l'export MusicXML (partie du haut).
//! Verovio gravait quatre « segno » et huit « Fine » au lieu d'un.

use scoretk::{read, write, Format, Options};

const FOUR_VOICES: &str = r#"\version "2.24.0"
musique = {
  <<
    \new Staff <<
      \new Voice { \repeat segno 2 { c'4 d' e' f' \fine } }
      \new Voice { \repeat segno 2 { c'4 d' e' f' \fine } }
    >>
    \new Staff <<
      \new Voice { \repeat segno 2 { c'4 d' e' f' \fine } }
      \new Voice { \repeat segno 2 { c'4 d' e' f' \fine } }
    >>
  >>
}
\score { \musique \layout { } }
"#;

#[test]
fn one_repeat_mark_per_fact_reaches_the_mei() {
    let source = read(FOUR_VOICES.as_bytes(), Format::Ly).expect("lecture LilyPond");
    let marks: Vec<_> = source
        .measures
        .iter()
        .flat_map(|measure| measure.repeat_marks.iter())
        .collect();
    assert_eq!(marks.len(), 3, "segno + Fine + D.S. al Fine: {marks:?}");

    let mei = write(&source, Format::Mei, &Options::default()).expect("écriture MEI");
    let text = String::from_utf8(mei.clone()).expect("UTF-8 MEI");
    assert_eq!(text.matches("<repeatMark ").count(), 3, "{text}");
    assert!(!text.contains("staff=\"2\""), "top staff only: {text}");
    assert!(
        text.contains("<repeatMark type=\"mscore-marker-segno\" func=\"segno\""),
        "{text}"
    );
    assert!(text.contains(">Fine</repeatMark>"), "{text}");
    assert!(text.contains(">D.S. al Fine</repeatMark>"), "{text}");
    let segno = text
        .split("<repeatMark type=\"mscore-marker-segno\"")
        .nth(1)
        .expect("segno")
        .split("</repeatMark>")
        .next()
        .expect("segno element");
    assert!(
        !segno.contains(">segno<"),
        "the SMuFL glyph replaces the printed text: {text}"
    );
    assert!(segno.contains("func=\"segno\""), "{text}");

    let again = read(&mei, Format::Mei).expect("relecture MEI");
    assert_eq!(
        again
            .measures
            .iter()
            .flat_map(|m| m.repeat_marks.iter())
            .count(),
        3
    );
}
