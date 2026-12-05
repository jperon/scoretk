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

//! A `\repeat segno` whose body starts mid-measure: the marker must carry its
//! tick through MusicXML (`<offset sound="yes">`) and be engraved on that
//! segment. The ly → MusicXML → SVG path used by Cantus lost this position and
//! drew the segno on the measure's opening bar line.
//!
//! Reduced scene: a 3/4 measure with a half note, a middle double bar line
//! and a quarter note; the segno belongs to the second note's tick (1/2).

#![cfg(all(
    feature = "engrave",
    feature = "musicxml-export",
    feature = "musicxml-import"
))]

use scoretk::model::{Fraction, Marker, MarkerType, Placement, RepeatMark, Track};
use scoretk::{engrave, read, write, EngraveOptions, Format, Options};
use scoretk_engrave::{ItemKind, SP};

const SCORE: &str = r#"<score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
<part id="P1"><measure number="1">
<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>A</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>half</type></note>
<barline location="middle"><bar-style>light-light</bar-style></barline>
<note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice><type>quarter</type></note>
</measure></part>
</score-partwise>"#;

/// Centre of a drawn glyph of the given kind.
fn glyph_x(list: &scoretk_engrave::DisplayList, kind: ItemKind) -> Vec<i32> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.origin().0)
        .collect()
}

#[test]
fn segno_keeps_its_mid_measure_tick_through_musicxml() {
    let mut score = read(SCORE.as_bytes(), Format::MusicXml).expect("lecture MusicXML");
    let tick = Fraction::new(1, 2);
    score.measures[0]
        .repeat_marks
        .push(RepeatMark::Marker(Marker {
            kind: MarkerType::Segno,
            label: "segno".to_owned(),
            text: String::new(),
            placement: Placement::Above,
            track: Track::from_raw(0),
            tick: Some(tick),
            visible: true,
        }));

    let xml = String::from_utf8(
        write(&score, Format::MusicXml, &Options::default()).expect("écriture MusicXML"),
    )
    .expect("XML UTF-8");
    let direction_start = xml.find("<segno/>").expect("direction du segno");
    let direction_end = xml[direction_start..]
        .find("</direction>")
        .expect("fin de direction");
    let direction = &xml[direction_start..direction_start + direction_end];
    assert!(
        direction.contains("<offset sound=\"yes\">2</offset>"),
        "the segno must carry the tick of the mid-measure body: {direction}"
    );
    assert!(
        direction.find("<offset").unwrap() < direction.find("<sound").unwrap(),
        "XSD 4.0 puts <offset> before <sound> in a <direction>: {direction}"
    );

    let reread = read(xml.as_bytes(), Format::MusicXml).expect("relecture MusicXML");
    let marker = reread.measures[0]
        .repeat_marks
        .iter()
        .find_map(|mark| match mark {
            RepeatMark::Marker(marker) if marker.kind == MarkerType::Segno => Some(marker),
            _ => None,
        })
        .expect("segno après relecture");
    assert_eq!(
        marker.tick,
        Some(tick),
        "the reloaded segno must stay on the second note, not on the opening bar line"
    );

    let engraver = engrave(reread, &EngraveOptions::default()).expect("gravure");
    let list = engraver.page(0);
    let marks = glyph_x(&list, ItemKind::Marker);
    let notes = glyph_x(&list, ItemKind::Notehead);
    assert_eq!(marks.len(), 1, "one segno glyph: {marks:?}");
    assert_eq!(notes.len(), 2, "two noteheads: {notes:?}");
    assert!(
        (marks[0] - notes[1]).abs() <= 2 * SP,
        "the segno must be drawn on the second note's segment, not at the measure start: \
         mark {}, notes {marks:?}",
        marks[0]
    );
}
