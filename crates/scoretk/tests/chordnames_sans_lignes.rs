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

//! A `ChordNames` grid with no `Staff` is engraved as a single line of chord
//! symbols: no staff lines, clef, key, time signature or bar lines, but the
//! symbols keep their horizontal grid. A grid beside a `Staff` is unchanged.

#![cfg(feature = "engrave")]

use scoretk::{Format, Options};

const GRID_ONLY: &str = r#"\version "2.24.0"
\language "english"
\score {
  \new ChordNames \chordmode { c1 d:m7 }
}
"#;

const WITH_STAFF: &str = r#"\version "2.24.0"
\language "english"
\score {
  <<
    \new ChordNames \chordmode { c1 d:m7 }
    \new Staff { \fixed c' { c'1 d'1 } }
  >>
}
"#;

fn read_ly(source: &str) -> scoretk::Score {
    scoretk::read(source.as_bytes(), Format::Ly).expect("LilyPond read")
}

fn svg(score: &scoretk::Score) -> String {
    let bytes = scoretk::write_svg(score, &Default::default(), 0).expect("SVG");
    String::from_utf8(bytes).expect("UTF-8 SVG")
}

fn count_class(svg: &str, class: &str) -> usize {
    let needle = format!("class=\"{class}\"");
    svg.match_indices(&needle).count()
}

fn harmonies(score: &scoretk::Score) -> usize {
    score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.annotations.iter())
        .filter(|entry| matches!(entry.annotation, scoretk::model::Annotation::Harmony(_)))
        .count()
}

/// FNV-1a of the witness SVG, byte for byte, captured before the carrier staff
/// stopped drawing its staff lines. Any change to the witness is a regression.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

// The chord labels are now real <text> runs in Edwin (the browser rasterises
// the same font the layout measured), so the witness changes while the
// staff/clef/bar geometry stays byte-identical.
const WITNESS_SVG_FNV1A: u64 = 0x980ffcb3_71a06368;

#[test]
fn carrier_staff_has_zero_lines() {
    let score = read_ly(GRID_ONLY);
    assert_eq!(score.staves.len(), 1, "one silent carrier staff");
    assert_eq!(
        score.staves[0].lines, 0,
        "the chord-name carrier has no lines"
    );
    assert_eq!(harmonies(&score), 2, "the two chord names survive");
}

#[test]
fn grid_without_staff_draws_no_lines_clef_or_bars() {
    let rendered = svg(&read_ly(GRID_ONLY));
    let classes = ["StaffLines", "Clef", "BarLine", "Harmony"];
    let counts: Vec<_> = classes
        .iter()
        .map(|class| format!("{class}={}", count_class(&rendered, class)))
        .collect();
    eprintln!(
        "grid-only SVG: {} bytes, {}",
        rendered.len(),
        counts.join(", ")
    );
    assert_eq!(count_class(&rendered, "StaffLines"), 0, "{rendered}");
    assert_eq!(count_class(&rendered, "Clef"), 0, "{rendered}");
    assert_eq!(count_class(&rendered, "BarLine"), 0, "{rendered}");
    assert!(count_class(&rendered, "Harmony") >= 2, "{rendered}");
}

#[test]
fn grid_with_staff_keeps_its_svg() {
    let rendered = svg(&read_ly(WITH_STAFF));
    let hash = fnv1a(rendered.as_bytes());
    let classes = ["StaffLines", "Clef", "BarLine", "Harmony"];
    let counts: Vec<_> = classes
        .iter()
        .map(|class| format!("{class}={}", count_class(&rendered, class)))
        .collect();
    eprintln!(
        "witness SVG: {} bytes, fnv1a {hash:016x}, {}",
        rendered.len(),
        counts.join(", ")
    );
    assert_eq!(hash, WITNESS_SVG_FNV1A, "witness SVG changed");
    assert!(count_class(&rendered, "StaffLines") > 0);
    assert!(count_class(&rendered, "Clef") > 0);
    assert!(count_class(&rendered, "BarLine") > 0);
    assert!(count_class(&rendered, "Harmony") >= 2);
}

#[test]
fn zero_lines_crosses_musicxml_and_mei() {
    let score = read_ly(GRID_ONLY);
    let xml = String::from_utf8(
        scoretk::write(&score, Format::MusicXml, &Options::default()).expect("MusicXML write"),
    )
    .expect("UTF-8 MusicXML");
    assert!(xml.contains("<staff-lines>0</staff-lines>"), "{xml}");
    let reread = scoretk::read(xml.as_bytes(), Format::MusicXml).expect("MusicXML read");
    assert_eq!(reread.staves[0].lines, 0);
    assert_eq!(harmonies(&reread), 2);

    let mei = String::from_utf8(
        scoretk::write(&score, Format::Mei, &Options::default()).expect("MEI write"),
    )
    .expect("UTF-8 MEI");
    assert!(mei.contains("lines=\"0\""), "{mei}");
    let reread = scoretk::read(mei.as_bytes(), Format::Mei).expect("MEI read");
    assert_eq!(reread.staves[0].lines, 0);
    assert_eq!(harmonies(&reread), 2);
}
