// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test d'intégration de la barre finale après un
// `\alternative` lu depuis LilyPond, dans les trois sorties (modèle, MEI,
// MusicXML).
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

//! Une musique qui s'achève sur le second `\alternative` d'un `\repeat volta`
//! se termine chez LilyPond par la barre finale `|.`, même sans `\bar "|."`
//! explicite. Le lecteur ne la portait pas sur la dernière mesure : MEI écrivait
//! `<measure n="26">` sans `right="end"` et MusicXML pas de `light-heavy`,
//! alors que le graveur de scoretk synthétisait la barre épaisse. Ce test
//! vérifie la barre finale dans le modèle et dans les deux exports, sans
//! toucher à la fin de reprise `:|` de la première alternative.

#![cfg(all(
    feature = "lilypond-import",
    feature = "mei-export",
    feature = "musicxml-export"
))]

use scoretk::model::{BarLineType, SegmentItem, Track};
use scoretk::{read, write, Format, Options};

/// `\repeat volta 2` suivi de deux alternatives, puis éventuellement une barre
/// explicite. La musique s'arrête à la fin de la seconde alternative.
fn source(tail: &str) -> String {
    format!(
        r#"\version "2.24.0"
\score {{ \fixed c' {{ \time 4/4
    \repeat volta 2 {{ c'4 d' e' f' }}
    \alternative {{ {{ g'4 a' b' c'' }} {{ g'4 a' b' c'' }} }}
    {tail}
}} }}
"#
    )
}

fn mei_of(score: &scoretk::model::Score) -> String {
    String::from_utf8(write(score, Format::Mei, &Options::default()).expect("MEI")).expect("UTF-8")
}

fn xml_of(score: &scoretk::model::Score) -> String {
    String::from_utf8(write(score, Format::MusicXml, &Options::default()).expect("MusicXML"))
        .expect("UTF-8")
}

/// La première alternative garde sa fin de reprise `:|` et la dernière porte
/// le type de barre attendu, sur la mesure et sur son segment final.
fn assert_bars(source: &str, final_kind: BarLineType) -> (String, String) {
    let score = read(source.as_bytes(), Format::Ly).expect("lecture .ly");
    assert_eq!(score.measures.len(), 3);
    assert_eq!(score.measures[0].start_bar_line, BarLineType::StartRepeat);
    assert_eq!(score.measures[1].end_bar_line, BarLineType::EndRepeat);
    assert_eq!(score.measures[1].repeat_count, 2);
    let last = score.measures.last().expect("dernière mesure");
    assert_eq!(last.end_bar_line, final_kind);
    assert!(
        last.segments.iter().any(|segment| {
            segment.tick == last.end_tick()
                && matches!(
                    segment.element(Track::from_raw(0)),
                    Some(SegmentItem::BarLine(bar)) if bar.kind == final_kind
                )
        }),
        "le segment final synchronisé porte la même barre : {last:?}"
    );
    (mei_of(&score), xml_of(&score))
}

#[test]
fn alternative_sans_barre_explicite_finit_par_une_barre_finale() {
    // Le cas de `Encantada.ly --ly-score 2` : la mélodie se termine par son
    // `\alternative` sans `\bar "|."` écrit.
    let (mei, xml) = assert_bars(&source(""), BarLineType::End);
    assert!(
        mei.contains("right=\"end\""),
        "la dernière mesure MEI doit porter @right=\"end\" : {mei}"
    );
    assert!(
        mei.contains("type=\"mscore-repeat-2\"") && mei.contains("<barLine form=\"rptend\"/>"),
        "la première alternative garde sa barre de fin de reprise : {mei}"
    );
    assert!(
        xml.contains("<bar-style>light-heavy</bar-style>")
            && xml.contains(r#"<ending number="2" type="discontinue"/>"#),
        "la dernière mesure MusicXML finit par light-heavy : {xml}"
    );
    assert!(
        xml.contains(r#"<repeat direction="backward"/>"#)
            && xml.contains(r#"<ending number="1" type="stop"/>"#),
        "la première alternative reste une fin de reprise : {xml}"
    );
}

#[test]
fn barre_finale_explicite_apres_alternative_preserve_les_points_de_la_premiere() {
    let (mei, xml) = assert_bars(&source(r#"\bar "|.""#), BarLineType::End);
    assert!(mei.contains("right=\"end\""), "{mei}");
    assert!(mei.contains("<barLine form=\"rptend\"/>"), "{mei}");
    assert!(
        xml.contains("<bar-style>light-heavy</bar-style>")
            && xml.contains(r#"<ending number="1" type="stop"/>"#),
        "{xml}"
    );
}

#[test]
fn double_barre_apres_alternative_reste_une_double_barre() {
    // Un `\bar "||"` explicite en fin de partition remplace la barre finale
    // chez LilyPond : ni MEI ni MusicXML ne doivent inventer un `|.` ici.
    let (mei, xml) = assert_bars(&source(r#"\bar "||""#), BarLineType::Double);
    assert!(mei.contains("right=\"dbl\""), "{mei}");
    assert!(mei.contains("<barLine form=\"rptend\"/>"), "{mei}");
    assert!(xml.contains("<bar-style>light-light</bar-style>"), "{xml}");
    assert!(xml.contains(r#"<repeat direction="backward"/>"#), "{xml}");
}
