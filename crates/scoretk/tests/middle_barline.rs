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

//! A `<barline location="middle">` is a mid-measure `BarLine` segment in
//! MuseScore's model (`MusicXmlParserPass2::barline` → `addBarlineToMeasure`),
//! not a property of the measure. It must survive MusicXML import and be
//! engraved, as the LilyPond `\bar "||"` is: the ly → MusicXML → SVG path used
//! by Cantus lost the double bar line before this fix.
//!
//! Regression scene: a 4/4 measure whose first beat is followed by a
//! `light-light` bar line and a dotted half rest.

#![cfg(all(feature = "engrave", feature = "musicxml-import"))]

use scoretk::model::{BarLineType, Fraction, SegmentItem, SegmentType, Track};
use scoretk::{read, write, EngraveOptions, Format, Options};
use scoretk_engrave::{style, Geometry, ItemKind, SP};

const SCORE: &str = r#"<score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
<part id="P1"><measure number="1">
<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>
<barline location="middle"><bar-style>light-light</bar-style></barline>
<note><pitch><step>D</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice><type>half</type><dot/></note>
</measure></part>
</score-partwise>"#;

/// Centre of the last (final) thin bar line stroke.
fn final_bar_x(list: &scoretk_engrave::DisplayList) -> i32 {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, h, .. }
                if item.kind == ItemKind::BarLine
                    && h >= 3 * SP
                    && w == style::THIN_BARLINE_WIDTH =>
            {
                Some(x + w / 2)
            }
            _ => None,
        })
        .max()
        .expect("final bar line")
}

#[test]
fn middle_barline_is_read_engraved_and_kept_on_round_trip() {
    let score = read(SCORE.as_bytes(), Format::MusicXml).expect("lecture MusicXML");

    let mid = score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::BarLine && segment.tick == Fraction::new(1, 4))
        .expect("a mid-measure BarLine segment at the barline's tick");
    assert!(
        matches!(mid.element(Track::from_raw(0)), Some(SegmentItem::BarLine(bar)) if bar.kind == BarLineType::Double),
        "the `light-light` middle barline must be a Double in the model: {mid:?}"
    );

    let engraver = scoretk::engrave(score.clone(), &EngraveOptions::default()).expect("gravure");
    let list = engraver.page(0);
    let final_bar = final_bar_x(&list);
    let thin: Vec<i32> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, h, .. }
                if item.kind == ItemKind::BarLine
                    && h >= 3 * SP
                    && w == style::THIN_BARLINE_WIDTH =>
            {
                Some(x + w / 2)
            }
            _ => None,
        })
        .filter(|x| *x < final_bar - SP / 2)
        .collect();
    assert_eq!(
        thin.len(),
        2,
        "a mid-measure double bar line must draw two thin strokes: {thin:?}"
    );
    // `tdraw.cpp:756-763`: `doubleBarDistance` separates the strokes edge to
    // edge, so their centres are one stroke width further apart.
    assert_eq!(
        thin[1] - thin[0],
        style::THIN_BARLINE_WIDTH + style::BARLINE_SEPARATION
    );

    let svg = String::from_utf8(scoretk::engrave_page_svg(&engraver, 0)).expect("SVG UTF-8");
    assert!(
        svg.matches("class=\"BarLine\"").count() >= 4,
        "the SVG must contain both strokes of the mid bar line and both of the final one"
    );

    let xml = String::from_utf8(
        write(&score, Format::MusicXml, &Options::default()).expect("écriture MusicXML"),
    )
    .expect("XML UTF-8");
    assert!(
        xml.contains("<barline location=\"middle\">\n        <bar-style>light-light</bar-style>"),
        "the round trip must keep the middle barline: {xml}"
    );
}
