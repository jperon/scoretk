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

//! A trailing `<forward>` in an incomplete measure fills the voice's gap with
//! an *invisible* rest in MuseScore (`MusicXmlParserPass2::fillGap` calls
//! `rest->setVisible(false)`), not with a printed rest. The ly → MusicXML →
//! SVG path used by Cantus drew an extra `r4` after the final `c2` (and at the
//! Fine) because the engraver ignored that flag (and the `isGap` flag that
//! `TDraw::drawRest` also skips).
//!
//! Reduced scene: a 3/4 measure with a single half note and a one-quarter
//! `<forward>` at the end of the measure.

#![cfg(all(feature = "engrave", feature = "musicxml-import"))]

use scoretk::model::{ChordRestKind, Fraction, SegmentType, Track};
use scoretk::{engrave, read, EngraveOptions, Format};
use scoretk_engrave::ItemKind;

const SCORE: &str = r#"<score-partwise version="4.0">
<part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
<part id="P1"><measure number="1">
<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
<note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><voice>1</voice><type>half</type></note>
<forward><duration>1</duration></forward>
</measure></part>
</score-partwise>"#;

#[test]
fn trailing_forward_does_not_engrave_a_rest() {
    let score = read(SCORE.as_bytes(), Format::MusicXml).expect("lecture MusicXML");
    let fill = score.measures[0]
        .segments
        .iter()
        .find(|segment| {
            segment.kind == SegmentType::ChordRest && segment.tick == Fraction::new(1, 2)
        })
        .expect("segment du trou")
        .chord_rest(Track::from_raw(0))
        .expect("silence de comblement");
    let ChordRestKind::Rest(rest) = &fill.kind else {
        panic!("le trou doit être comblé par un silence : {fill:?}");
    };
    // `fillGapsInFirstVoices` (pass2.rs) porte `fillGap` : le silence de
    // comblement est invisible, sans être un silence « gap » du `check.cpp`.
    assert!(
        !rest.visible,
        "MuseScore's fillGap creates an invisible rest: {rest:?}"
    );

    let engraver = engrave(score, &EngraveOptions::default()).expect("gravure");
    let page = engraver.page(0);
    let rests: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Rest)
        .collect();
    assert!(
        rests.is_empty(),
        "a trailing <forward> must not draw a rest: {rests:?}"
    );
}
