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

//! When cantus gives `lyricSize` (Verovio MEI units), **every** engraved
//! indication drawn in a text font follows the same em as the lyrics, keeping
//! its MuseScore style ratio to `lyricsOddFontSize` (10 pt). This covers
//! directions, markers/jumps, measure numbers, volta labels, instrument names
//! and stanza labels. Tempo texts and rehearsal marks are the deliberate
//! exception: they are drawn at the lyric em itself (e-reader readability,
//! see `docs/agents/engraving.md` § 59). Titles and composers are page
//! credits and stay at their own style size.
//!
//! The two assertions are deliberately separate: the *ink* of the SVG text runs
//! must double from 4.5 to 9, and the drawn em of each class must equal
//! `lyric_em * style_size / 10` (the style values cited in `style.rs`).

#![cfg(feature = "engrave")]

use scoretk::{read, EngraveOptions, Engraver, Format, Score, VEROVIO_LYRIC_SIZE};
use scoretk_engrave::Geometry;
use scoretk_smufl::{text_glyph, UPEM};

/// Reduced case: all the text families of the rule on one page. Measure 2
/// starts a new system so its measure number is drawn on page 0.
const ALL_TEXTS: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Violon</part-name></score-part>
    <score-part id="P2"><part-name>Alto</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><key><fifths>0</fifths></key>
      <time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <direction placement="above"><direction-type><words>A</words></direction-type></direction>
    <direction placement="above"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>80</per-minute></metronome></direction-type></direction>
    <direction placement="above"><direction-type><rehearsal>A</rehearsal></direction-type></direction>
    <direction placement="above"><direction-type><words>A</words></direction-type><sound fine="yes"/></direction>
    <direction placement="above"><direction-type><words>A</words></direction-type><sound dalsegno="fin"/></direction>
    <barline location="right"><ending number="1" type="start">1.</ending></barline>
    <note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type>
      <lyric number="1"><syllabic>single</syllabic><text>A</text></lyric></note>
  </measure>
  <measure number="2">
    <print new-system="yes"/>
    <barline location="right"><ending number="1" type="stop"/></barline>
    <note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type></note>
  </measure></part>
  <part id="P2">
    <measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
      <note><pitch><step>E</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure>
    <measure number="2"><note><pitch><step>E</step><octave>3</octave></pitch><duration>4</duration><voice>1</voice><type>whole</type></note></measure>
  </part>
</score-partwise>"#;

/// `(display-list class, SVG class, style point size)`. The point sizes are
/// the 4.7.4 defaults: `staffTextFontSize` 10 (styledef.cpp:1311),
/// `repeatLeftFontSize` 10 (:1401), `measureNumberFontSize` 8 (:1210),
/// `voltaFontSize` 11 (:620) and `longInstrumentFontSize` 10 (:1065). Tempo
/// (`tempoFontSize` 12, :1149) and rehearsal marks (`rehearsalMarkFontSize`
/// 14, :1363) are listed at 10 because they are drawn at the lyric em itself,
/// a deliberate departure for e-reader readability (engraving.md § 59).
const TEXT_CLASSES: &[(&str, &str, f64)] = &[
    ("StaffText", "StaffText", 10.0),
    ("Tempo", "Tempo", 10.0),
    ("RehearsalMark", "RehearsalMark", 10.0),
    ("Marker", "Marker", 10.0),
    ("Jump", "Jump", 10.0),
    ("Text", "Text", 8.0),
    ("Volta", "Volta", 11.0),
    ("InstrumentName", "InstrumentName", 10.0),
];

fn score() -> Score {
    read(ALL_TEXTS, Format::MusicXml).expect("reduced text case")
}

fn options(lyric_size: f64) -> EngraveOptions {
    let mut options = EngraveOptions::from_verovio(3000, 2000, 40, lyric_size, false, false, 0, 0);
    // Keep the encoded system break so measure number 2 is on page 0.
    options.ignore_encoded_breaks = false;
    options
}

fn engrave(score: &Score, options: &EngraveOptions) -> Engraver {
    scoretk::engrave(score.clone(), options).expect("engrave")
}

/// Font em of the drawn text items of one display-list class.
fn text_sizes(engraver: &Engraver, kind: &str) -> Vec<i32> {
    let page = engraver.page(0);
    let mut sizes: Vec<i32> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == kind)
        .filter_map(|item| match item.geometry {
            Geometry::Text { size, .. } => Some(size),
            _ => None,
        })
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

/// Vertical ink extent of one `<text class="…">` run, in the SVG's fixed
/// staff-space coordinates: the Edwin bbox scaled by the run's font em.
/// The SMuFL metronome note stays a `<path>` and is not measured here.
fn svg_ink_spans(svg: &str, class: &str) -> Vec<i32> {
    let marker = format!("<text class=\"{class}\" ");
    let attribute = |head: &str, name: &str| {
        let needle = format!(" {name}=\"");
        head.split(&needle)
            .nth(1)?
            .split('"')
            .next()?
            .parse::<i32>()
            .ok()
    };
    svg.split(&marker)
        .skip(1)
        .filter_map(|piece| {
            let head = piece.split('>').next()?;
            let character = piece.split('>').nth(1)?.split('<').next()?.chars().next()?;
            let size = attribute(head, "font-size")?;
            let bold = head.contains(" font-weight=\"700\"");
            let italic = head.contains(" font-style=\"italic\"");
            let glyph = text_glyph(u32::from(character).try_into().ok()?, bold, italic)?;
            let scale = f64::from(size) / f64::from(UPEM);
            Some(((f64::from(glyph.bbox[3]) - f64::from(glyph.bbox[1])) * scale).round() as i32)
        })
        .collect()
}

#[test]
fn every_engraved_text_follows_lyric_size_mei_units() {
    let score = score();
    let normal = engrave(&score, &options(VEROVIO_LYRIC_SIZE));
    let bigger = engrave(&score, &options(9.0));
    let lyric_normal = text_sizes(&normal, "Lyrics");
    let lyric_bigger = text_sizes(&bigger, "Lyrics");
    assert_eq!(lyric_normal.len(), 1, "one lyric em: {lyric_normal:?}");
    assert_eq!(lyric_bigger, vec![lyric_normal[0] * 2]);

    for &(kind, _svg_class, style_size) in TEXT_CLASSES {
        let sizes = text_sizes(&normal, kind);
        assert!(
            !sizes.is_empty(),
            "lyricSize 4.5: the reduced case must draw a {kind} item"
        );
        let expected = (f64::from(lyric_normal[0]) * style_size / 10.0).round() as i32;
        assert_eq!(
            sizes,
            vec![expected],
            "lyricSize 4.5: {kind} em must be lyric em × {style_size}/10"
        );
        // 11/10 rounds differently at 4.5 and 9: compare to the style ratio
        // at each size, not to twice a rounded integer.
        let expected_bigger = (f64::from(lyric_bigger[0]) * style_size / 10.0).round() as i32;
        assert_eq!(
            text_sizes(&bigger, kind),
            vec![expected_bigger],
            "lyricSize 9: {kind} em must be lyric em × {style_size}/10"
        );
    }

    let svg_normal = String::from_utf8(scoretk::engrave_page_svg(&normal, 0)).unwrap();
    let svg_bigger = String::from_utf8(scoretk::engrave_page_svg(&bigger, 0)).unwrap();
    let mut checked = 0;
    for &(_kind, svg_class, _) in TEXT_CLASSES {
        let a = svg_ink_spans(&svg_normal, svg_class);
        let b = svg_ink_spans(&svg_bigger, svg_class);
        assert!(!a.is_empty(), "SVG must contain a {svg_class} outline");
        assert_eq!(b.len(), a.len(), "same glyphs at both text sizes");
        for (small, large) in a.iter().zip(&b) {
            let ratio = f64::from(*large) / f64::from((*small).max(1));
            assert!(
                (ratio - 2.0).abs() <= 0.01,
                "SVG {svg_class} ink at 9/4.5: {large}/{small} = {ratio}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "drawn ink checked for every text class");
}

#[test]
fn without_lyric_size_option_the_print_sizes_are_kept() {
    let score = score();
    let print = engrave(&score, &EngraveOptions::default());
    let spec = print.spec();
    // Both options paths keep the 8 pt measure-number style and the 10 pt
    // staff-text style; only the explicit MEI option moves the other classes.
    let pt = |size: f64| ((size * 25.4 / 72.0) / spec.spatium_mm * 1024.0) as i32;
    assert_eq!(text_sizes(&print, "StaffText"), vec![pt(10.0)]);
    assert_eq!(text_sizes(&print, "Text"), vec![pt(8.0)]);
}
