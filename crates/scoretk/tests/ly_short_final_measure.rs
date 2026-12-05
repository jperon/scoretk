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

//! A `\bar "|."` at the end of a short final measure must be that measure's
//! *end* bar line, not a mid-measure bar line followed by a padded one: the
//! ly → MusicXML → SVG path used by Cantus drew two final bar lines side by
//! side (a `light-heavy` middle bar line after the half note, then the padded
//! measure's own end bar line).
//!
//! LilyPond ends the score just after the half note: the last bar is simply
//! incomplete. MuseScore's `Measure::len` holds that actual length and its
//! computed `isIrregular()` is `m_timesig != m_len`
//! (`engraving/dom/measure.h:203`). The separate `IRREGULAR` property only
//! drives numbering (`implicit="yes"`, from `<irregular>`/`<len>`/an implicit
//! MusicXML measure: `rw/read400/measurerw.cpp:89-99`,
//! `import/importmusicxmlpass2.cpp:2734-2737`) and is absent from the `.ly`.
//! MusicXML export pads only up to `m->endTick()`
//! (`export/exportmusicxml.cpp:8703`, `MeasureNumberStateHandler` at
//! :8259-8280): with a short `len` there is no `<forward>`. The reader must
//! therefore keep the written length of the last measure instead of forcing
//! the metre.

#![cfg(all(
    feature = "engrave",
    feature = "lilypond-import",
    feature = "musicxml-import",
    feature = "musicxml-export"
))]

use scoretk::model::{BarLineType, Fraction, SegmentItem, SegmentType, Track};
use scoretk::{engrave, read, write, EngraveOptions, Format, Options};
use scoretk_engrave::{style, DisplayList, Geometry, ItemKind, SP};

/// Reduced case: a 3/4 upbeat score whose last measure holds a single half
/// note closed by `\bar "|."`.
const SHORT: &str = r#"\version "2.24.0"
\language "english"
\score {
  \new Staff {
    \fixed c' {
      \time 3/4
      \partial 4
      c'4 | d'2. | e'2 \bar "|."
    }
  }
}
"#;

/// Same score, but the `\bar "|."` falls *inside* the second measure: it must
/// stay a mid-measure bar line there, and only the final one closes the score.
const MID: &str = r#"\version "2.24.0"
\language "english"
\score {
  \new Staff {
    \fixed c' {
      \time 3/4
      c'2 \bar "|." d'4 | e'2. | f'2. \bar "|."
    }
  }
}
"#;

/// A final bar line draws one thin and one thick stroke (`BarCode(3)` in
/// `scoretk-engrave/src/layout.rs::place_barline`). Count the thick ones: two
/// thick strokes means the score was engraved with two final bar lines.
fn final_bar_count(list: &DisplayList) -> usize {
    list.items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::BarLine
                && matches!(
                    item.geometry,
                    Geometry::Rect { w, h, .. } if w == style::THICK_BARLINE_WIDTH && h >= 3 * SP
                )
        })
        .count()
}

fn xml_of(score: &scoretk::model::Score) -> String {
    String::from_utf8(write(score, Format::MusicXml, &Options::default()).expect("MusicXML"))
        .expect("UTF-8")
}

#[test]
fn short_final_measure_keeps_its_written_length() {
    let score = read(SHORT.as_bytes(), Format::Ly).expect("lecture .ly");
    assert_eq!(score.measures.len(), 3);

    // The upbeat is unchanged: 1/4 of actual music under a 3/4 time sig.
    assert_eq!(score.measures[0].len, Fraction::new(1, 4));
    assert_eq!(score.measures[0].nominal_len, Fraction::new(3, 4));

    let last = score.measures.last().expect("dernière mesure");
    assert_eq!(
        last.len,
        Fraction::new(1, 2),
        "the last measure must keep the half note's written length"
    );
    assert_eq!(last.nominal_len, Fraction::new(3, 4));
    assert!(last.is_irregular());
    assert_eq!(last.end_bar_line, BarLineType::End);
    assert!(
        !last.segments.iter().any(|segment| {
            segment.kind == SegmentType::BarLine && segment.tick == last.end_tick()
        }),
        "the final \\bar must be the measure's end bar line, not a mid segment"
    );

    let direct = engrave(score.clone(), &EngraveOptions::default()).expect("gravure directe");
    assert_eq!(
        final_bar_count(&direct.page(0)),
        1,
        "the direct engraving must show a single final bar line"
    );
}

#[test]
fn short_final_measure_round_trips_with_one_final_barline() {
    let score = read(SHORT.as_bytes(), Format::Ly).expect("lecture .ly");
    let xml = xml_of(&score);
    assert!(
        !xml.contains("<forward>"),
        "no padding may be added to the short last measure: {xml}"
    );
    assert_eq!(
        xml.matches("<barline location=\"right\">").count(),
        1,
        "only the score's end bar line may be written: {xml}"
    );
    assert!(
        xml.contains("<barline location=\"right\">\n        <bar-style>light-heavy</bar-style>")
    );
    assert!(
        !xml.contains("<barline location=\"middle\">"),
        "there must be no mid-measure bar line: {xml}"
    );

    let reread = read(xml.as_bytes(), Format::MusicXml).expect("relecture MusicXML");
    assert_eq!(
        reread.measures.last().expect("dernière mesure").len,
        Fraction::new(1, 2)
    );
    let round = engrave(reread, &EngraveOptions::default()).expect("gravure MusicXML");
    assert_eq!(
        final_bar_count(&round.page(0)),
        1,
        "the MusicXML round trip must show a single final bar line"
    );
}

#[test]
fn bar_end_inside_a_measure_stays_a_middle_barline() {
    let score = read(MID.as_bytes(), Format::Ly).expect("lecture .ly");
    assert_eq!(score.measures.len(), 3);
    assert_eq!(score.measures[0].len, Fraction::new(3, 4));
    let mid = score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::BarLine && segment.tick == Fraction::new(1, 2))
        .expect("a mid-measure bar line at the half note's tick");
    assert!(
        matches!(mid.element(Track::from_raw(0)), Some(SegmentItem::BarLine(bar)) if bar.kind == BarLineType::End)
    );
    assert_eq!(
        score.measures.last().expect("dernière mesure").end_bar_line,
        BarLineType::End
    );

    let xml = xml_of(&score);
    assert!(
        xml.contains("<barline location=\"middle\">\n        <bar-style>light-heavy</bar-style>"),
        "the in-measure \\bar must remain a middle bar line: {xml}"
    );
    assert_eq!(xml.matches("<barline location=\"right\">").count(), 1);

    let reread = read(xml.as_bytes(), Format::MusicXml).expect("relecture MusicXML");
    assert_eq!(reread.measures.len(), 3);
    assert_eq!(reread.measures[0].len, Fraction::new(3, 4));
    let mid = reread.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::BarLine && segment.tick == Fraction::new(1, 2))
        .expect("the middle bar line must survive the MusicXML round trip");
    assert!(
        matches!(mid.element(Track::from_raw(0)), Some(SegmentItem::BarLine(bar)) if bar.kind == BarLineType::End)
    );
    // A mid-score `light-heavy` bar line is still a thick stroke: two thick
    // strokes are expected here, one for it and one for the score's end.
    let round = engrave(reread, &EngraveOptions::default()).expect("gravure MusicXML");
    assert_eq!(final_bar_count(&round.page(0)), 2);
}
