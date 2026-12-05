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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Reduced facade-level case for the last syllable of a measure: its ink is
//! centred on the final notehead and must clear the bar line at cantus'
//! `lyricSize` 7. The atom pass reserves the width drawn at the *effective*
//! lyric em, not the 4.5 default of the print style.

#![cfg(feature = "engrave")]

use scoretk::{read, EngraveOptions, Format, Score, VEROVIO_LYRIC_SIZE};
use scoretk_engrave::{Geometry, ItemKind};

/// Four quarter notes; the last one carries a long word, so the final segment
/// must widen enough for the centred ink to stay inside the measure.
const TRAILING_LYRIC: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type></note>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type></note>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type></note>
    <note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type>
      <lyric number="1"><syllabic>single</syllabic><text>mouette grise et la brise</text></lyric></note>
  </measure>
  <measure number="2">
    <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type></note>
  </measure></part>
</score-partwise>"#;

fn engrave(score: &Score, lyric_size: f64) -> scoretk::Engraver {
    let options = EngraveOptions {
        lyric_size,
        lyric_size_mei: Some(lyric_size),
        ..EngraveOptions::default()
    };
    scoretk::engrave(score.clone(), &options).expect("engrave")
}

#[test]
fn last_syllable_clears_the_bar_line_at_cantus_text_sizes() {
    let score = read(TRAILING_LYRIC, Format::MusicXml).expect("a trailing lyric");
    for lyric_size in [VEROVIO_LYRIC_SIZE, 7.0] {
        let engraver = engrave(&score, lyric_size);
        let page = engraver.page(0);
        let right = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Lyrics)
            .filter_map(|item| item.bbox(&page).map(|(_, _, right, _)| right))
            .max()
            .expect("the trailing syllable");
        let bar = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .filter_map(|item| match item.geometry {
                Geometry::Rect { x, .. } => Some(x),
                _ => None,
            })
            .min()
            .expect("the end bar line");
        assert!(
            right <= bar,
            "lyricSize {lyric_size}: the last syllable crosses the bar line: {right} > {bar}"
        );
    }
}
