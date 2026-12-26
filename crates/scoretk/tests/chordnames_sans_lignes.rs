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
// The first system now descends below the chord names (topmark,
// `pagelayout.cpp:196-201`), which lowers the staff in the witness SVG.
// A bar line's width is now part of its measure (`tlayout.cpp:979-1020`).
// The header spacing moved everything after the clef right (x and widths only).
// A frameless page's first system now clears staffUpperBorder, which descends the first staff.
// The first whole note is centred in its segment (`centreChords`,
// `chordlayout.cpp:1817-1881`): its ink starts 98 units left, the measure widens by as much.
const WITNESS_SVG_FNV1A: u64 = 0xaaac_6327_17e5_4a5d;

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

/// (x, y, text) of every `<text class="Harmony">` run of one SVG page.
fn harmony_runs(rendered: &str) -> Vec<(i32, i32, &str)> {
    let attribute = |piece: &str, name: &str| -> i32 {
        let needle = format!(" {name}=\"");
        let start = piece.find(&needle).expect(name) + needle.len();
        let tail = &piece[start..];
        tail[..tail.find('"').expect(name)].parse().expect(name)
    };
    rendered
        .split("<text class=\"Harmony\"")
        .skip(1)
        .map(|piece| {
            let split = piece.find('>').expect("end of Harmony attributes");
            let attributes = &piece[..split];
            let text = piece[split + 1..].split("</text>").next().expect("text");
            (attribute(attributes, "x"), attribute(attributes, "y"), text)
        })
        .collect()
}

fn systems(rendered: &str) -> Vec<&str> {
    rendered
        .split("<g class=\"system\" data-system=")
        .skip(1)
        .collect()
}

fn read_grid(chords: &str) -> scoretk::Score {
    let source = format!(
        r#"\version "2.24.0"
\score {{
  \transpose a g <<
    \new ChordNames {{ \set chordChanges = ##t \chordmode {{ {chords} }} }}
    \new Staff {{ \fixed c' {{ {} }} }}
  >>
}}"#,
        "a'4 ".repeat(chords.split_whitespace().count())
    );
    read_ly(&source)
}

/// A `ChordNames` grid is a single horizontal line: successive labels must
/// not be pushed away vertically by the generic direction autoplacement.
#[test]
fn chord_grid_labels_share_one_baseline_per_system() {
    let rendered = svg(&read_grid(&"a4:m d:m ".repeat(16)));
    let all_systems = systems(&rendered);
    assert!(all_systems.len() >= 2, "{rendered}");
    for system in &all_systems {
        let runs = harmony_runs(system);
        assert!(runs.len() >= 4, "several labels per system: {runs:?}");
        let ys: std::collections::BTreeSet<_> = runs.iter().map(|run| run.1).collect();
        assert_eq!(ys.len(), 1, "labels stacked vertically: {runs:?}");
    }
}

/// With `chordChanges`, an unchanged chord is printed once per system, at the
/// first chord event of that system, and the `\transpose` reaches the name.
#[test]
fn chord_changes_repeats_transposed_name_at_each_system() {
    let score = read_grid(&"a4:m ".repeat(40));
    let names: Vec<_> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.annotations.iter())
        .filter_map(|entry| match &entry.annotation {
            scoretk::model::Annotation::Harmony(harmony) => Some(harmony.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["Gm"], "transposed, deduplicated symbol");

    let rendered = svg(&score);
    let all_systems = systems(&rendered);
    assert!(all_systems.len() >= 2, "{rendered}");
    for system in &all_systems {
        let runs = harmony_runs(system);
        let roots: Vec<_> = runs.iter().filter(|run| run.2 == "G").collect();
        assert_eq!(roots.len(), 1, "one Gm label per system: {runs:?}");
    }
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
