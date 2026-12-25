// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: rendering faces of expression texts read from
// MuseScore and MusicXML sources.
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

//! Italic faces of `<Expression>` annotations: the style default
//! (`expressionFontStyle`, `styledef.cpp:1132`), its `<italic>` override
//! (`TextBase::fontStyle`, `dom/textbase.cpp:1908`) and MusicXML
//! `font-style` attributes must reach each fragment.

use scoretk_core::model::Score;
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::Engraver;
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn mscx(voice: &str) -> Score {
    mscx_version("4.60", voice)
}

fn mscx_version(version: &str, voice: &str) -> Score {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="{version}"><Score><Division>480</Division>
<Part><Staff id="1"/><trackName>Flute</trackName></Part>
<Staff id="1"><Measure><voice>
  <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
  {voice}
  <Chord><durationType>whole</durationType><Note><pitch>74</pitch><tpc>16</tpc></Note></Chord>
</voice></Measure></Staff></Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(xml.as_bytes()).expect("container");
    read_score(&container).expect("read")
}

fn staves_italic(score: &Score) -> Vec<(char, bool)> {
    let page = Engraver::from_score(score).expect("engrave").page(0);
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffText)
        .filter_map(|item| match item.geometry {
            Geometry::Text {
                codepoint, italic, ..
            } => char::from_u32(u32::from(codepoint)).map(|c| (c, italic)),
            _ => None,
        })
        .collect()
}

fn musicxml(words: &str) -> Score {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions>
      <key><fifths>0</fifths></key>
      <time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef>
    </attributes>
    <direction placement="below">
      <direction-type>{words}</direction-type>
    </direction>
    <note><pitch><step>D</step><octave>5</octave></pitch>
      <duration>4</duration><voice>1</voice><type>whole</type></note>
  </measure></part>
</score-partwise>"#
    );
    scoretk_musicxml_import::read_musicxml(xml.as_bytes()).expect("MusicXML")
}

#[test]
fn expression_without_style_keeps_the_expression_italic_default() {
    let glyphs = staves_italic(&mscx("<Expression><text>dolce</text></Expression>"));
    assert!(!glyphs.is_empty());
    assert!(glyphs.iter().all(|&(_, italic)| italic), "{glyphs:?}");
}

#[test]
fn expression_with_explicit_upright_is_upright() {
    let glyphs = staves_italic(&mscx(
        "<Expression><italic>0</italic><text>dolce</text></Expression>",
    ));
    assert!(!glyphs.is_empty());
    assert!(glyphs.iter().all(|&(_, italic)| !italic), "{glyphs:?}");
}

#[test]
fn expression_with_italic_zero_uses_each_fragment_face() {
    let glyphs = staves_italic(&mscx(
        "<Expression><italic>0</italic><text><i>ital </i><u>upright</u></text></Expression>",
    ));
    let italic: String = glyphs
        .iter()
        .filter(|&&(_, italic)| italic)
        .map(|&(c, _)| c)
        .collect();
    let upright: String = glyphs
        .iter()
        .filter(|&&(_, italic)| !italic)
        .map(|&(c, _)| c)
        .collect();
    assert_eq!(italic.trim(), "ital");
    assert_eq!(upright, "upright");
}

#[test]
fn converted_old_expression_uses_the_expression_italic_default() {
    // `mapPropertiesFromOldExpressions` does not copy `<italic>0</italic>`;
    // the new Expression starts italic and `</i>` closes the italic run.
    let plain = staves_italic(&mscx_version(
        "4.00",
        "<StaffText><style>expression</style><italic>0</italic><text>plain</text></StaffText>",
    ));
    assert!(!plain.is_empty());
    assert!(plain.iter().all(|&(_, italic)| italic), "{plain:?}");

    let mixed = staves_italic(&mscx_version(
        "4.00",
        "<StaffText><style>expression</style><italic>0</italic>\
         <text><i>expr </i><u>text</u></text></StaffText>",
    ));
    let italic: String = mixed
        .iter()
        .filter(|&&(_, italic)| italic)
        .map(|&(c, _)| c)
        .collect();
    let upright: String = mixed
        .iter()
        .filter(|&&(_, italic)| !italic)
        .map(|&(c, _)| c)
        .collect();
    assert_eq!(italic.trim(), "expr");
    assert_eq!(upright, "text");
}

#[test]
fn musicxml_expression_font_style_present_and_absent() {
    let italic = staves_italic(&musicxml(r#"<words font-style="italic">dolce</words>"#));
    assert!(!italic.is_empty());
    assert!(italic.iter().all(|&(_, is_italic)| is_italic), "{italic:?}");

    let upright = staves_italic(&musicxml("<words>dolce</words>"));
    assert!(!upright.is_empty());
    assert!(
        upright.iter().all(|&(_, is_italic)| !is_italic),
        "{upright:?}"
    );
}
