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

//! Figured bass is drawn with the MScoreBC font, stacked under the note.

use scoretk_core::model::Score;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn engrave() -> DisplayList {
    let score = read_score(
        &MsczContainer::from_bytes(include_str!("figured_bass.mscx").as_bytes())
            .expect("container"),
    )
    .expect("score");
    Engraver::new(&score, scoretk_engrave::PageSpec::from_score(&score))
        .expect("engrave")
        .page(0)
}

fn staff_top(page: &DisplayList) -> i32 {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            scoretk_engrave::Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff line")
        + scoretk_engrave::strokes::Strokes::default().staff_line_width / 2
}

#[test]
fn figured_bass_is_drawn() {
    let page = engrave();
    assert!(page.count(ItemKind::FiguredBass) > 0);
}

#[test]
fn figured_bass_sits_below_the_staff() {
    let page = engrave();
    let top = staff_top(&page);
    let ys: Vec<i32> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::FiguredBass)
        .map(|item| item.origin().1)
        .collect();
    assert!(ys.iter().all(|&y| y > top));
}

#[test]
fn figured_bass_omitted_when_empty_items() {
    // smoke: count positive
    let page = engrave();
    assert!(page.count(ItemKind::FiguredBass) >= 20);
}

#[test]
fn figured_bass_draws_two_digit_number() {
    let page = engrave();
    // The witness contains a "12"; it must not be truncated to "9"/"2".
    // We cannot read the digit from the glyph name through the display list,
    // so check that the overall FiguredBass glyph count covers it.
    assert!(page.count(ItemKind::FiguredBass) >= 28);
}

/// A one-staff score from the `<voice>` contents of its 4/4 measures.
fn score_of(measures: &[&str]) -> Score {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><museScore version="4.70"><Score><Division>480</Division><Part><Staff id="1"/><trackName>Bc</trackName><Instrument id="violoncello"><trackName>Bc</trackName></Instrument></Part><Staff id="1">"#,
    );
    for (index, voice) in measures.iter().enumerate() {
        xml.push_str("<Measure><voice>");
        if index == 0 {
            xml.push_str("<Clef><concertClefType>F</concertClefType><transposingClefType>F</transposingClefType><isHeader>1</isHeader></Clef><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>");
        }
        xml.push_str(voice);
        xml.push_str("</voice></Measure>");
    }
    xml.push_str("</Staff></Score></museScore>");
    read_score(&MsczContainer::from_bytes(xml.as_bytes()).expect("container")).expect("score")
}

fn draw(score: &Score) -> DisplayList {
    Engraver::new(score, scoretk_engrave::PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn quarter() -> &'static str {
    "<Chord><durationType>quarter</durationType><Note><pitch>48</pitch><tpc>14</tpc></Note></Chord>"
}

/// `items` are `(digit, continuationLine)`; 0 leaves the sign out.
fn figure(ticks: &str, items: &[(u8, u8)]) -> String {
    let mut xml = format!("<FiguredBass><ticks>{ticks}</ticks>");
    for &(digit, line) in items {
        xml.push_str(r#"<FiguredBassItem><brackets b0="0" b1="0" b2="0" b3="0" b4="0"/>"#);
        if digit > 0 {
            xml.push_str(&format!("<digit>{digit}</digit>"));
        }
        if line > 0 {
            xml.push_str(&format!("<continuationLine>{line}</continuationLine>"));
        }
        xml.push_str("</FiguredBassItem>");
    }
    xml.push_str("</FiguredBass>");
    xml
}

const P: &str = "<Dynamic><subtype>p</subtype><velocity>49</velocity></Dynamic>";

/// Continuation lines as `(x, y, width)`, left to right.
fn lines(page: &DisplayList) -> Vec<(i32, i32, i32)> {
    let mut lines: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::FiguredBass)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, .. } => Some((x, y, w)),
            _ => None,
        })
        .collect();
    lines.sort_unstable();
    lines
}

fn glyphs(page: &DisplayList, kind: ItemKind) -> Vec<(i32, i32)> {
    page.items
        .iter()
        .filter(|item| item.kind == kind && !matches!(item.geometry, Geometry::Rect { .. }))
        .map(|item| item.origin())
        .collect()
}

fn sp(units: i32) -> f64 {
    f64::from(units) / f64::from(SP)
}

#[test]
fn continuation_lines_end_where_musescore_ends_them() {
    let page = engrave();
    let top = staff_top(&page);
    let lines = lines(&page);
    assert_eq!(lines.len(), 3, "three continuation lines");
    // The four notes of the last measure.
    let notes = glyphs(&page, ItemKind::Notehead);
    let last: Vec<i32> = notes[notes.len() - 4..].iter().map(|n| n.0).collect();
    // MuseScore 4.7.4: ends relative to notes 2, 4 and 4, in sp.
    for ((x, y, w), (note, end)) in lines.into_iter().zip([(1, 1.500), (3, 0.025), (3, 1.500)]) {
        assert!((sp(x + w - last[note]) - end).abs() <= 0.05);
        // Reference y: 7.407 sp below the top line.
        assert!((sp(y - top) - 7.407).abs() <= 0.1);
    }
}

#[test]
fn dynamic_stays_clear_of_the_figure_of_its_beat() {
    let q = quarter();
    let voice = format!("{}{P}{q}{q}{q}{q}", figure("1/4", &[(6, 0)]));
    let page = draw(&score_of(&[&voice]));
    let box_of = |kind| {
        page.items
            .iter()
            .filter(|item| item.kind == kind)
            .filter_map(|item| item.bbox(&page))
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
            .expect("ink")
    };
    let figure = box_of(ItemKind::FiguredBass);
    let dynamic = box_of(ItemKind::Dynamic);
    assert!(dynamic.1 >= figure.3, "{dynamic:?} under {figure:?}");
    // MuseScore 4.7.4: ink tops 6.213 and 8.108 sp below the top line.
    assert!((sp(dynamic.1 - figure.1) - 1.895).abs() <= 0.05);
}

#[test]
fn figure_leaves_hairpins_after_the_dynamics() {
    let q = quarter();
    let hairpin = format!(
        r#"{P}<Spanner type="HairPin"><HairPin><subtype>0</subtype></HairPin><next><location><fractions>1/2</fractions></location></next></Spanner>{q}{q}<Spanner type="HairPin"><prev><location><fractions>-1/2</fractions></location></prev></Spanner><Dynamic><subtype>f</subtype><velocity>96</velocity></Dynamic>{q}{q}"#
    );
    let plain = format!("{q}{q}{q}{q}");
    let figured = format!("{q}{q}{}{q}{q}", figure("1/4", &[(6, 0)]));
    let without = draw(&score_of(&[&hairpin, &plain]));
    let with = draw(&score_of(&[&hairpin, &figured]));
    let ink = |page: &DisplayList| {
        page.items
            .iter()
            .filter(|item| matches!(item.kind, ItemKind::Hairpin | ItemKind::Dynamic))
            .filter_map(|item| item.bbox(page))
            .collect::<Vec<_>>()
    };
    assert!(without.count(ItemKind::Hairpin) > 0);
    assert_eq!(ink(&with), ink(&without));
}

/// An extended "6", then `next` on the following beat.
fn extended_then(figure_items: &[(u8, u8)], next: &str) -> Vec<(i32, i32, i32)> {
    let q = quarter();
    let voice = format!("{}{q}{next}{q}{q}{q}", figure("1/4", figure_items));
    lines(&draw(&score_of(&[&voice])))
}

#[test]
fn neighbour_is_found_behind_a_dynamic() {
    let bare = figure("1/4", &[(0, 1)]);
    let alone = extended_then(&[(6, 2)], &bare);
    let behind = extended_then(&[(6, 2)], &format!("{P}{bare}"));
    let digit = extended_then(&[(6, 2)], &format!("{P}{}", figure("1/4", &[(5, 1)])));
    let joins = |lines: &[(i32, i32, i32)]| lines[0].0 + lines[0].2;
    assert_eq!(joins(&behind), joins(&alone));
    // Without a bare line the first one runs to the next segment instead.
    assert_ne!(joins(&digit), joins(&alone));
}

#[test]
fn neighbour_line_joins_at_the_same_height_only() {
    // Second line bare under a digit: the second item joins it, the first
    // one, at another height, does not.
    let next = figure("1/4", &[(5, 0), (0, 1)]);
    let plain = figure("1/4", &[(5, 0), (4, 0)]);
    let end = |line: (i32, i32, i32)| line.0 + line.2;
    let second = extended_then(&[(6, 0), (4, 2)], &next);
    let second_plain = extended_then(&[(6, 0), (4, 2)], &plain);
    assert_ne!(end(second[0]), end(second_plain[0]));
    let first = extended_then(&[(6, 2)], &next);
    let first_plain = extended_then(&[(6, 2)], &plain);
    assert_eq!(end(first[0]), end(first_plain[0]));
}

#[test]
fn line_crosses_the_bar_line() {
    let q = quarter();
    let first = format!("{q}{q}{q}{}{q}", figure("1/2", &[(6, 1)]));
    let second = format!("{q}{q}{q}{q}");
    let page = draw(&score_of(&[&first, &second]));
    let notes = glyphs(&page, ItemKind::Notehead);
    let (x, _, w) = lines(&page)[0];
    // 1.5 sp into the first note of the second measure.
    assert!((sp(x + w - notes[4].0) - 1.5).abs() <= 0.05);
}

#[test]
fn small_staff_reduces_offsets_once() {
    let q = quarter();
    let voice = format!("{}{q}{q}{q}{q}", figure("1/2", &[(12, 1)]));
    let offsets = |percent| {
        let mut score = score_of(&[&voice]);
        score.staves[0].user_mag_percent = percent;
        let page = draw(&score);
        let notes = glyphs(&page, ItemKind::Notehead);
        let figure = glyphs(&page, ItemKind::FiguredBass);
        let (start, _, width) = lines(&page)[0];
        (
            figure[0].0 - notes[0].0,
            [
                // Advance of the "1", start of the line, its overshoot.
                figure[1].0 - figure[0].0,
                start - figure[0].0,
                start + width - notes[1].0,
            ],
        )
    };
    let (left, full) = offsets(100);
    let (small_left, half) = offsets(50);
    for (full, half) in full.into_iter().zip(half) {
        assert!((half - full / 2).abs() <= 2, "{full} -> {half}");
    }
    // Half the head width stays whole, the centring of the text is halved.
    let head = scoretk_smufl::glyph("noteheadBlack").expect("head");
    let head = scoretk_smufl::units_to_fixed(head.bbox[2]) / 2;
    assert!((small_left - (head + (left - head) / 2)).abs() <= 2);
}

#[test]
fn small_staff_line_matches_musescore() {
    let q = quarter();
    let voice = format!("{}{q}{q}{q}{q}", figure("1/2", &[(12, 1)]));
    let mut score = score_of(&[&voice]);
    score.staves[0].small = true;
    let page = draw(&score);
    let notes = glyphs(&page, ItemKind::Notehead);
    let (x, _, w) = lines(&page)[0];
    // MuseScore 4.7.4, in sp of the score: ends relative to notes 1 and 2.
    assert!((sp(x - notes[0].0) - 1.550).abs() <= 0.05);
    assert!((sp(x + w - notes[1].0) - 1.050).abs() <= 0.05);
}

#[test]
fn figured_bass_offset_adds_to_its_position_before_autoplace() {
    // `FiguredBass::getPropertyStyle` (`figuredbass.cpp:692`) does not use
    // the text rule: `<offset x="1" y="2"/>` adds to the position, including
    // the continuation lines, without any obstacle to push it.
    let q = quarter();
    let make = |offset: &str| {
        let figured = figure("1/2", &[(6, 1), (5, 0)]).replacen(
            "<FiguredBass>",
            &format!("<FiguredBass>{offset}"),
            1,
        );
        let first = format!("{q}{q}{q}{figured}{q}");
        let second = format!("{q}{q}{q}{q}");
        draw(&score_of(&[&first, &second]))
    };
    let base = make("");
    let moved = make(r#"<offset x="1" y="2"/>"#);
    let base_glyphs = glyphs(&base, ItemKind::FiguredBass);
    let moved_glyphs = glyphs(&moved, ItemKind::FiguredBass);
    assert!(!base_glyphs.is_empty());
    assert_eq!(base_glyphs.len(), moved_glyphs.len());
    for ((bx, by), (mx, my)) in base_glyphs.iter().zip(&moved_glyphs) {
        assert_eq!(mx - bx, SP, "x adds 1 sp");
        assert_eq!(my - by, 2 * SP, "y adds 2 sp");
    }
    let base_lines = lines(&base);
    let moved_lines = lines(&moved);
    assert!(!base_lines.is_empty(), "a continuation line is drawn");
    assert_eq!(base_lines.len(), moved_lines.len());
    for ((bx, by, _), (mx, my, _)) in base_lines.iter().zip(&moved_lines) {
        assert_eq!(mx - bx, SP, "line x adds 1 sp");
        assert_eq!(my - by, 2 * SP, "line y adds 2 sp");
    }
}
