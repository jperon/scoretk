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
// this program. See <https://www.gnu.org/licenses/gpl-3.0.html>.

//! A single Lyrics line must sit just below a low melody, even when that
//! line carries several `\set stanza` labels (LilyPond prints each label in
//! front of its words without opening a new verse). MuseScore's
//! `LyricsLayout::setDefaultPositions` (`lyricslayout.cpp:581-614`) places
//! verse 0 at `staffHeight + lyricsPosBelow` (3 sp, `styledef.cpp:75`); each
//! further verse adds `lyricsLineHeight * lineSpacing` (about 1.8 sp here).
//! Reading the last `\set stanza` label as the verse number pushed the only
//! line down by three verses and into the next system.

use scoretk_engrave::{EngraveOptions, Engraver, Geometry, ItemKind, SP};

const SOURCE: &str = r#"\version "2.24.0"
\score {
  <<
    \new Voice = "v" { \fixed c' { a,4 a, a, a, a, a, a, a,
                                    a, a, a, a, a, a, a, a, } }
    \new Lyrics \lyricsto "v" {
      \set stanza = "1." Et ber -- ce dans
      \set stanza = "2." É tends au vent
      \set stanza = "3." Tiens bon la barre
      \set stanza = "4." Et dan -- se ra
    }
  >>
}"#;

#[test]
fn stanza_labels_do_not_push_the_only_lyric_line_below_the_staff() {
    let score = scoretk_lilypond_import::read_lilypond(SOURCE).expect("lecture");
    let engraver =
        Engraver::from_score_with_options(&score, &EngraveOptions::default()).expect("gravure");
    let list = engraver.page(0);

    let staff_bottom = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, _, bottom)| bottom)
        .max()
        .expect("staff lines");
    let lowest_note = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, _, bottom)| bottom)
        .max()
        .expect("low notes");
    assert!(
        lowest_note > staff_bottom + SP,
        "the regression needs notes below the staff: {lowest_note} vs {staff_bottom}"
    );

    let mut baselines = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Lyrics {
            continue;
        }
        if let Geometry::Text { y, .. } = item.geometry {
            baselines.push(y);
        }
    }
    assert!(!baselines.is_empty(), "lyrics are drawn");
    let gap = baselines[0] - staff_bottom;
    // MuseScore's first lyric line: staff height (4 sp) + lyricsPosBelow
    // (3 sp) + the lyric cap height (~1.5 sp) plus the skyline clearance of
    // a note one space below the staff (~1 sp), i.e. about 5.5 sp. Allow
    // one line height of slack, but not the ~11 sp of a three-verse offset.
    assert!(
        (3 * SP..=7 * SP).contains(&gap),
        "the first lyric line is {gap} fixed units ({:.2} sp) below the staff bottom, expected 3..7 sp; baselines {baselines:?}",
        gap as f64 / SP as f64
    );
    assert!(
        baselines.iter().all(|y| *y == baselines[0]),
        "the four stanza labels must stay on one lyric line: {baselines:?}"
    );
}
