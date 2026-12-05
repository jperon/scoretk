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
// this program. If not, see the LICENSE file at the root of the repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Gravure : les glyphes de texte Edwin couvrent les caractères latins
//! étendus courants (œ, Œ, æ, Æ, ligatures, guillemets).

#![cfg(all(feature = "engrave", feature = "musicxml-import"))]

use scoretk::{read, Format};
use scoretk_engrave::{Geometry, ItemKind};

const SCORE: &str = r#"<score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>V</part-name></score-part></part-list>
<part id="P1"><measure number="1">
<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type>
<lyric><syllabic>single</syllabic><text>cœurs «ÆæŒ» ﬁﬂ</text></lyric>
</note>
</measure></part>
</score-partwise>"#;

fn codepoints_present() -> Vec<u16> {
    vec![
        'c' as u16,
        'œ' as u16,
        'u' as u16,
        'r' as u16,
        's' as u16,
        '«' as u16,
        'Æ' as u16,
        'æ' as u16,
        'Œ' as u16,
        '»' as u16,
        'ﬁ' as u16,
        'ﬂ' as u16,
    ]
}

#[test]
fn lyric_text_glyphs_are_emitted() {
    let score = read(SCORE.as_bytes(), Format::MusicXml).expect("lecture MusicXML");
    let engraver = scoretk::engrave(score, &scoretk::EngraveOptions::default()).expect("gravure");
    let list = engraver.page(0);
    let emitted: std::collections::BTreeSet<u16> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Lyrics)
        .filter_map(|item| match item.geometry {
            Geometry::Text { codepoint, .. } => Some(codepoint),
            _ => None,
        })
        .collect();
    for cp in codepoints_present() {
        assert!(
            emitted.contains(&cp),
            "glyphe U+{:04X} absent du rendu des paroles",
            cp
        );
    }
}
