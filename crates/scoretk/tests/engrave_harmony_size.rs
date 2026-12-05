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

//! Cantus' `lyricSize` (MEI units) must also scale chord symbols above the
//! staff: `Annotation::Harmony` is text, and its font em keeps the MuseScore
//! `harmonyFontSize / lyricsOddFontSize` (12/10) ratio to the effective lyric
//! em when the option is given. Without it the print path keeps the 12 pt
//! chord-symbol style; the atom widths used for spacing must use the drawn em.

#![cfg(feature = "engrave")]

use scoretk::{read, EngraveOptions, Engraver, Format, Score, VEROVIO_LYRIC_SIZE};
use scoretk_engrave::{DisplayList, Geometry, ItemKind};

const CHORD_SYMBOL: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><key><fifths>0</fifths></key>
      <time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <harmony placement="above"><root><root-step>C</root-step></root><kind>major</kind></harmony>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type></note>
  </measure></part>
</score-partwise>"#;

/// Same chord symbol, with a lyric syllable using the *same* Edwin glyph
/// `C`: the two drawn ink spans then differ only by their text ems, which is
/// what the MuseScore style ratio is about (not a glyph's own x-height).
const CHORD_SYMBOL_AND_C_LYRIC: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><key><fifths>0</fifths></key>
      <time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <harmony placement="above"><root><root-step>C</root-step></root><kind>major</kind></harmony>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type>
      <lyric number="1"><syllabic>single</syllabic><text>C</text></lyric></note>
  </measure></part>
</score-partwise>"#;

fn score() -> Score {
    read(CHORD_SYMBOL, Format::MusicXml).expect("MusicXML with a chord symbol")
}

fn options(lyric_size: f64) -> EngraveOptions {
    EngraveOptions::from_verovio(3000, 2000, 40, lyric_size, false, false, 0, 0)
}

fn engrave(score: &Score, options: &EngraveOptions) -> Engraver {
    scoretk::engrave(score.clone(), options).expect("engrave")
}

/// Font em of the drawn chord symbol, in 1/1024 staff space. This is the size
/// the SVG backend uses to scale the Edwin outline of each `class="Harmony"`
/// path, and the size the atom pass must reserve.
fn harmony_em(engraver: &Engraver) -> i32 {
    let page = engraver.page(0);
    let mut sizes = page.items.iter().filter_map(|item| {
        if item.kind == ItemKind::Harmony {
            match item.geometry {
                Geometry::Text { size, .. } => Some(size),
                _ => None,
            }
        } else {
            None
        }
    });
    let size = sizes.next().expect("a chord symbol in the display list");
    assert!(sizes.next().is_none(), "one chord symbol per note");
    size
}

/// The unchanged 12 pt chord-symbol style, with the caller's text multiplier.
fn style_em(spec: &scoretk_engrave::PageSpec) -> i32 {
    let em = (12.0 * 25.4 / 72.0) / spec.spatium_mm * 1024.0;
    (em * spec.user_text_scale.max(0.1)) as i32
}

#[test]
fn chord_symbol_font_follows_lyric_size_mei_units() {
    let score = score();
    let normal = engrave(&score, &options(VEROVIO_LYRIC_SIZE));
    let bigger = engrave(&score, &options(9.0));
    assert_eq!(
        harmony_em(&bigger),
        2 * harmony_em(&normal),
        "lyricSize 9 must draw chord symbols twice as large as 4.5"
    );
}

#[test]
fn default_lyric_size_keeps_the_style_ratio_and_print_keeps_12pt() {
    let score = score();
    let normal = engrave(&score, &options(VEROVIO_LYRIC_SIZE));
    // The old 4.5 rule used the 12 pt style em converted at the Verovio
    // page's spatium (4740); the effective lyric em is 2304, so the style
    // ratio now draws the chord symbol at 2765 fixed units.
    let ratio = scoretk_engrave::style::HARMONY_FONT_SIZE / scoretk_engrave::style::LYRIC_FONT_SIZE;
    let expected =
        (f64::from(scoretk_engrave::layout::lyric_em(normal.spec())) * ratio).round() as i32;
    assert_eq!(
        harmony_em(&normal),
        expected,
        "lyricSize 4.5: chord em = lyric em × 12/10"
    );
    let print = engrave(&score, &EngraveOptions::default());
    assert_eq!(
        harmony_em(&print),
        style_em(print.spec()),
        "without `lyricSize` the print path keeps the 12 pt style"
    );
}

/// Vertical ink extent of the `class="Harmony"` SVG outlines, in display-list
/// units. The SVG emits text as paths, so their coordinates carry the em.
fn svg_harmony_span(svg: &str) -> f64 {
    let mut span: f64 = 0.0;
    for path in svg.split("<path class=\"Harmony\"").skip(1) {
        // The marker already consumed `<path class="Harmony"`: the next
        // quoted fields are the transform and then the path data.
        let data = path.split('"').nth(3).unwrap_or("");
        let numbers = data
            .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
            .filter(|value| !value.is_empty())
            .filter_map(|value| value.parse::<i32>().ok())
            .collect::<Vec<_>>();
        let ys = numbers
            .iter()
            .skip(1)
            .step_by(2)
            .copied()
            .collect::<Vec<_>>();
        if let (Some(min), Some(max)) = (ys.iter().min(), ys.iter().max()) {
            span = span.max(f64::from(*max - *min));
        }
    }
    assert!(span > 0.0, "the SVG must contain a Harmony outline: {svg}");
    span
}

/// Two consecutive chord symbols must not run into each other when they grow:
/// the atom pass reserves the *drawn* width, not the 4.5 default width.
const TWO_CHORD_SYMBOLS: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <harmony><root><root-step>D</root-step></root><kind>major</kind></harmony>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type></note>
    <harmony><root><root-step>E</root-step></root><kind>major</kind></harmony>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration>
      <voice>1</voice><type>quarter</type></note>
    <note><rest/><duration>2</duration><voice>1</voice><type>half</type></note>
  </measure></part>
</score-partwise>"#;

#[test]
fn consecutive_chord_symbols_keep_harmony_harmony_distance() {
    let score = read(TWO_CHORD_SYMBOLS, Format::MusicXml).expect("two chord symbols");
    // `minHarmonyDistance` / `harmonyHarmonyDistance` are 0.5 sp in 4.7.4
    // (`styledef.cpp:357-358`); the (Harmony, Harmony) padding uses it
    // (`paddingtable.cpp:184`). It must hold at the default and at 7, not
    // merely "no overlap".
    let minimum = |size: f64| {
        (scoretk_engrave::style::HARMONY_HARMONY_DISTANCE as f64 * size / VEROVIO_LYRIC_SIZE)
            .round() as i32
    };
    for lyric_size in [VEROVIO_LYRIC_SIZE, 7.0] {
        let engraver = engrave(&score, &options(lyric_size));
        let page = engraver.page(0);
        let mut boxes = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::Harmony)
            .filter_map(|item| item.bbox(&page))
            .map(|(left, _, right, _)| (left, right))
            .collect::<Vec<_>>();
        assert_eq!(boxes.len(), 2, "two single-letter chord symbols");
        boxes.sort_unstable();
        let gap = boxes[1].0 - boxes[0].1;
        let minimum = minimum(lyric_size);
        assert!(
            gap >= minimum,
            "lyricSize {lyric_size}: chord symbol gap {gap} < {minimum}"
        );
    }
}

/// Same fixture with two two-letter labels, as in the Mouette score's
/// `Dm`/`Em`. Adjacent glyphs of one label are grouped by a gap smaller than
/// half a staff space; the gap between labels must be the *scaled* minimum.
const TWO_MINOR_CHORDS: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>8</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <harmony><root><root-step>D</root-step></root><kind>minor</kind></harmony>
    <note><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration>
      <voice>1</voice><type>eighth</type></note>
    <harmony><root><root-step>E</root-step></root><kind>minor</kind></harmony>
    <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration>
      <voice>1</voice><type>eighth</type></note>
    <note><rest/><duration>16</duration><voice>1</voice><type>half</type></note>
  </measure></part>
</score-partwise>"#;

fn harmony_labels(page: &DisplayList) -> Vec<(i32, i32)> {
    let mut boxes = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Harmony)
        .filter_map(|item| item.bbox(page))
        .map(|(left, _, right, _)| (left, right))
        .collect::<Vec<_>>();
    boxes.sort_unstable();
    let mut labels: Vec<(i32, i32)> = Vec::new();
    for (left, right) in boxes {
        if let Some(last) = labels.last_mut() {
            if left - last.1 < 700 {
                last.1 = last.1.max(right);
                continue;
            }
        }
        labels.push((left, right));
    }
    labels
}

#[test]
fn dm_em_keep_the_scaled_minimum_at_lyric_size_seven() {
    let score = read(TWO_MINOR_CHORDS, Format::MusicXml).expect("Dm and Em");
    let engraver = engrave(&score, &options(7.0));
    let labels = harmony_labels(&engraver.page(0));
    assert_eq!(labels.len(), 2, "the two chord symbols must be drawn");
    let minimum = (scoretk_engrave::style::HARMONY_HARMONY_DISTANCE as f64 * 7.0
        / VEROVIO_LYRIC_SIZE)
        .round() as i32;
    let gap = labels[1].0 - labels[0].1;
    assert!(
        gap >= minimum,
        "lyricSize 7: 'Dm' to 'Em' ink gap {gap} < scaled minimum {minimum}"
    );
}

/// Reduced LilyPond case reproducing La Mouette's `Dm`/`Em` on tight 32nd
/// notes: all consecutive chord *pairs* in the SVG must clear the scaled
/// minimum. This reads the drawn glyph boxes, not an estimated width.
const TIGHT_CHORD_GRID: &[u8] = br#"\version "2.23.9"
\score {
  <<
    \context ChordNames \with { chordChanges = ##t } {
      \chordmode {
        d32:m e:m d:m e:m d:m e:m d:m e:m
        d:m e:m d:m e:m d:m e:m d:m e:m
      }
    }
    \new Staff \fixed c' {
      d'32 e' d' e' d' e' d' e'
      d' e' d' e' d' e' d' e'
    }
  >>
}
"#;

/// Ink boxes of the `<path class="Harmony">` glyphs, keyed by SVG baseline.
/// Each tuple is `(pen x, ink left, ink right)`; labels are pairs of glyphs
/// (`Dm`, `Em`, `Am`) in drawing order.
fn svg_harmony_glyphs(svg: &str) -> std::collections::BTreeMap<i32, Vec<(i32, i32, i32)>> {
    let mut rows = std::collections::BTreeMap::new();
    for piece in svg
        .split("<path class=\"Harmony\" transform=\"translate(")
        .skip(1)
    {
        let transform = piece.split(')').next().unwrap_or("");
        let mut coords = transform
            .split(',')
            .filter_map(|value| value.parse::<i32>().ok());
        let (pen, baseline) = match (coords.next(), coords.next()) {
            (Some(x), Some(y)) => (x, y),
            _ => continue,
        };
        let data = piece
            .split("d=\"")
            .nth(1)
            .and_then(|tail| tail.split('"').next())
            .unwrap_or("");
        let numbers = data
            .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
            .filter(|value| !value.is_empty())
            .filter_map(|value| value.parse::<i32>().ok())
            .collect::<Vec<_>>();
        let xs = numbers.iter().step_by(2).copied().collect::<Vec<_>>();
        if let (Some(left), Some(right)) = (xs.iter().min(), xs.iter().max()) {
            rows.entry(baseline)
                .or_insert_with(Vec::new)
                .push((pen, pen + left, pen + right));
        }
    }
    for glyphs in rows.values_mut() {
        glyphs.sort_unstable();
    }
    rows
}

#[test]
fn every_chord_pair_in_the_svg_keeps_the_scaled_distance() {
    let score = read(TIGHT_CHORD_GRID, Format::Ly).expect("LilyPond chord grid");
    let options = EngraveOptions::from_verovio(3000, 2000, 40, 7.0, false, false, 0, 0);
    let engraver = engrave(&score, &options);
    let svg = String::from_utf8(scoretk::engrave_page_svg(&engraver, 0)).unwrap();
    let minimum = (scoretk_engrave::style::HARMONY_HARMONY_DISTANCE as f64 * 7.0
        / VEROVIO_LYRIC_SIZE)
        .round() as i32;
    let rows = svg_harmony_glyphs(&svg);
    assert!(!rows.is_empty(), "the SVG must contain chord symbols");
    let mut checked = 0;
    for glyphs in rows.values() {
        assert_eq!(glyphs.len() % 2, 0, "one label is two Edwin glyphs");
        let labels = glyphs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| (pair[0].1, pair[1].2))
            .collect::<Vec<_>>();
        for pair in labels.windows(2) {
            let gap = pair[1].0 - pair[0].1;
            assert!(
                gap >= minimum,
                "SVG chord gap {gap} < {minimum} between {:?} and {:?}",
                pair[0],
                pair[1]
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "at least one consecutive chord pair");
}

/// Reduced LilyPond case with chord symbols, lyrics and noteheads on tight
/// 32nd notes. The SVG must satisfy all three constraints at once.
const TIGHT_CHORDS_AND_LYRICS: &[u8] = br#"\version "2.23.9"
\score {
  <<
    \context ChordNames \with { chordChanges = ##t } {
      \chordmode { \repeat unfold 8 { d32:m e:m d:m e:m } }
    }
    \new Staff <<
      \fixed c' { \repeat unfold 8 { d'32 e' d' e' } }
      \addlyrics { \repeat unfold 16 { du mi } }
    >>
  >>
}
"#;

/// One `<path class="…" transform="translate(x,y)" d="…">` ink box.
fn svg_paths(chunk: &str, class: &str) -> Vec<(i32, i32, i32, i32)> {
    let marker = format!("<path class=\"{class}\" transform=\"translate(");
    let mut boxes = Vec::new();
    for piece in chunk.split(&marker).skip(1) {
        let transform = piece.split(')').next().unwrap_or("");
        let mut coords = transform
            .split(',')
            .filter_map(|value| value.parse::<i32>().ok());
        let (pen, baseline) = match (coords.next(), coords.next()) {
            (Some(x), Some(y)) => (x, y),
            _ => continue,
        };
        let data = piece
            .split("d=\"")
            .nth(1)
            .and_then(|tail| tail.split('"').next())
            .unwrap_or("");
        let numbers = data
            .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
            .filter(|value| !value.is_empty())
            .filter_map(|value| value.parse::<i32>().ok())
            .collect::<Vec<_>>();
        let xs = numbers.iter().step_by(2).copied().collect::<Vec<_>>();
        if let (Some(left), Some(right)) = (xs.iter().min(), xs.iter().max()) {
            boxes.push((baseline, pen, pen + left, pen + right));
        }
    }
    boxes
}

fn svg_glyph_rows(svg: &str, class: &str) -> std::collections::BTreeMap<i32, Vec<(i32, i32, i32)>> {
    let mut rows = std::collections::BTreeMap::new();
    for (baseline, pen, left, right) in svg_paths(svg, class) {
        rows.entry(baseline)
            .or_insert_with(Vec::new)
            .push((pen, left, right));
    }
    for glyphs in rows.values_mut() {
        glyphs.sort_unstable();
    }
    rows
}

#[test]
fn tight_chords_lyrics_and_notes_share_one_reserved_grid() {
    let score = read(TIGHT_CHORDS_AND_LYRICS, Format::Ly).expect("LilyPond grid with lyrics");
    let options = EngraveOptions::from_verovio(3000, 2000, 40, 7.0, false, false, 0, 0);
    let engraver = engrave(&score, &options);
    let svg = String::from_utf8(scoretk::engrave_page_svg(&engraver, 0)).unwrap();
    let size = 7.0 / VEROVIO_LYRIC_SIZE;
    let chord_min = (scoretk_engrave::style::HARMONY_HARMONY_DISTANCE as f64 * size).round() as i32;
    // `lyricsMinDistance` is 0.25 sp in the 4.7.4 style; it is a written
    // distance and follows the text size too.
    let lyric_min = (score.engraving.style.lyrics_min_distance_sp * 1024.0 * size).round() as i32;

    let mut chord_pairs = 0;
    for glyphs in svg_glyph_rows(&svg, "Harmony").values() {
        assert_eq!(glyphs.len() % 2, 0, "a chord label is two glyphs");
        let labels = glyphs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| (p[0].1, p[1].2))
            .collect::<Vec<_>>();
        for pair in labels.windows(2) {
            assert!(
                pair[1].0 - pair[0].1 >= chord_min,
                "chord gap {} < {chord_min}",
                pair[1].0 - pair[0].1
            );
            chord_pairs += 1;
        }
    }
    assert!(chord_pairs > 0, "chord pairs in the SVG");

    // Lyrics are emitted outside the note groups; assign each glyph to its
    // nearest notehead (as scripts/oracle/engrave/compare.py does) so one
    // syllable is one box regardless of its glyph count.
    let note_rows = svg_glyph_rows(&svg, "Note");
    let lyric_rows = svg_glyph_rows(&svg, "Lyrics");
    let mut lyric_pairs = 0;
    for (baseline, glyphs) in &lyric_rows {
        let note_pens = note_rows
            .values()
            .flatten()
            .map(|(pen, _, _)| *pen)
            .collect::<Vec<_>>();
        let mut syllables: std::collections::BTreeMap<usize, (i32, i32, i32)> =
            std::collections::BTreeMap::new();
        for (pen, left, right) in glyphs {
            let index = note_pens
                .iter()
                .enumerate()
                .min_by_key(|(_, note)| (**note - *pen).abs())
                .map(|(index, _)| index)
                .expect("a notehead near each syllable");
            let entry = syllables.entry(index).or_insert((*pen, *left, *right));
            entry.1 = entry.1.min(*left);
            entry.2 = entry.2.max(*right);
        }
        let words = syllables.into_values().collect::<Vec<_>>();
        for pair in words.windows(2) {
            assert!(
                pair[1].1 - pair[0].2 >= lyric_min,
                "lyric gap {} < {lyric_min}: {:?} then {:?}",
                pair[1].1 - pair[0].2,
                pair[0],
                pair[1]
            );
            lyric_pairs += 1;
        }
        let _ = baseline;
    }
    assert!(lyric_pairs > 0, "lyric pairs in the SVG");

    let mut notes = 0;
    for glyphs in note_rows.values() {
        for pair in glyphs.windows(2) {
            assert!(
                pair[1].0 > pair[0].0 && pair[1].0 - pair[0].0 >= 256,
                "noteheads out of order or too close: {:?} then {:?}",
                pair[0],
                pair[1]
            );
            notes += 1;
        }
    }
    assert!(notes > 0, "noteheads in the SVG");
}

/// Vertical ink extent of one `<path class="…" transform="translate(…)"
/// d="…">` text outline, in the SVG's fixed staff-space coordinates. The
/// path data is a sequence of x/y pairs; every text path here is one glyph.
fn svg_text_ink_spans(svg: &str, class: &str) -> Vec<i32> {
    let marker = format!("<path class=\"{class}\" transform=\"translate(");
    svg.split(&marker)
        .skip(1)
        .filter_map(|piece| {
            let data = piece.split("d=\"").nth(1)?.split('"').next()?;
            let numbers = data
                .split(|c: char| !(c.is_ascii_digit() || c == '-'))
                .filter(|value| !value.is_empty())
                .filter_map(|value| value.parse::<i32>().ok())
                .collect::<Vec<_>>();
            let ys = numbers.iter().skip(1).step_by(2).copied();
            let top = ys.clone().max()?;
            let bottom = ys.min()?;
            Some(top - bottom)
        })
        .collect()
}

/// `harmonyFontSize / lyricsOddFontSize` is 12/10 in MuseScore 4.7.4
/// (`style.rs:133,136`: 10 pt for the lyricist style, 12 pt for chord
/// symbols). Cantus' `lyricSize` changes the *effective* lyric em, so the
/// chord symbol must keep that ratio against the drawn syllables at every
/// size, not against the 12 pt style em of the print page.
#[test]
fn harmony_and_lyric_ink_keep_the_style_ratio_at_every_lyric_size() {
    let score = read(CHORD_SYMBOL_AND_C_LYRIC, Format::MusicXml).expect("chord and lyric C");
    let expected =
        scoretk_engrave::style::HARMONY_FONT_SIZE / scoretk_engrave::style::LYRIC_FONT_SIZE;
    for lyric_size in [VEROVIO_LYRIC_SIZE, 7.0] {
        let svg = String::from_utf8(scoretk::engrave_page_svg(
            &engrave(&score, &options(lyric_size)),
            0,
        ))
        .unwrap();
        let harmony = svg_text_ink_spans(&svg, "Harmony");
        let lyric = svg_text_ink_spans(&svg, "Lyrics");
        assert_eq!(harmony.len(), 1, "one chord symbol in the SVG: {svg}");
        assert_eq!(lyric.len(), 1, "one syllable in the SVG: {svg}");
        let ratio = harmony[0] as f64 / lyric[0] as f64;
        assert!(
            (ratio - expected).abs() <= expected * 0.01,
            "lyricSize {lyric_size}: drawn C ink {harmony:?}/{lyric:?} = {ratio}, expected {expected}"
        );
    }
}

#[test]
fn svg_chord_symbol_outline_doubles_with_lyric_size() {
    let score = score();
    let normal = String::from_utf8(scoretk::engrave_page_svg(
        &engrave(&score, &options(VEROVIO_LYRIC_SIZE)),
        0,
    ))
    .unwrap();
    let bigger = String::from_utf8(scoretk::engrave_page_svg(
        &engrave(&score, &options(9.0)),
        0,
    ))
    .unwrap();
    let expected = 2.0 * svg_harmony_span(&normal);
    let actual = svg_harmony_span(&bigger);
    assert!(
        (actual - expected).abs() <= expected * 0.01,
        "SVG Harmony outline: lyricSize 9 {actual}, twice 4.5 {expected}"
    );
}

/// One `Am` on the only note of a short measure: the label is left aligned on
/// the segment x, so its ink reaches to the right of the notehead and must be
/// part of the last segment's demand, like the centred last syllable is.
const FINAL_CHORD_SYMBOL: &[u8] = br#"<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list>
  <part id="P1"><measure number="1">
    <attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>
      <clef><sign>G</sign><line>2</line></clef></attributes>
    <harmony><root><root-step>A</root-step></root><kind>minor</kind></harmony>
    <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type></note>
  </measure>
  <measure number="2">
    <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration>
      <voice>1</voice><type>whole</type></note>
  </measure></part>
</score-partwise>"#;

#[test]
fn last_chord_symbol_clears_the_bar_line_at_every_text_size() {
    let score = read(FINAL_CHORD_SYMBOL, Format::MusicXml).expect("a final Am");
    for lyric_size in [VEROVIO_LYRIC_SIZE, 7.0, 9.0] {
        let engraver = engrave(&score, &options(lyric_size));
        let page = engraver.page(0);
        let labels = harmony_labels(&page);
        assert_eq!(labels.len(), 1, "one Am in the display list: {labels:?}");
        let (left, right) = labels[0];
        let bar = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::BarLine)
            .filter_map(|item| match item.geometry {
                Geometry::Rect { x, .. } => Some(x),
                _ => None,
            })
            .filter(|x| *x > left)
            .min()
            .expect("the bar line closing the measure");
        assert!(
            right <= bar,
            "lyricSize {lyric_size}: the last Am crosses the bar line: {right} > {bar}"
        );
    }
}
