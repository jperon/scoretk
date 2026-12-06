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

//! Liste et sélection des `\score` LilyPond à travers la façade.

#![cfg(feature = "lilypond-import")]

use scoretk::{
    lilypond_scores, lilypond_scores_with_includes, read, read_lilypond_with_options, Format,
    LyReadOptions,
};

const SOURCE: &str = r#"\version "2.24.0"
\score { \new Staff { \fixed c' { c4 d e f } } \layout { } }
\score { \new Staff { \fixed c' { g4 a b c' } } \midi { } }
"#;

#[test]
fn facade_lists_and_selects_a_score() {
    let list = lilypond_scores(SOURCE.as_bytes()).expect("liste");
    assert_eq!(list.scores.len(), 2);
    assert_eq!(list.recommended, Some(0));
    assert!(list.scores[0].has_layout);
    assert!(list.scores[1].midi_only);
    assert!(list.to_json().contains("\"midiOnly\":true"));

    let mut resolved = lilypond_scores_with_includes(SOURCE.as_bytes(), &mut |_, _| None)
        .expect("liste avec résolveur");
    assert_eq!(resolved, list);
    resolved.scores[0].recommended = false;
    assert_ne!(resolved, list);

    let default = read(SOURCE.as_bytes(), Format::Ly).expect("lecture par défaut");
    assert_eq!(default.notes[0].pitch, 60);
    let selected = read_lilypond_with_options(
        SOURCE.as_bytes(),
        &LyReadOptions {
            score: Some(1),
            ..LyReadOptions::default()
        },
    )
    .expect("lecture du second score");
    assert_eq!(selected.notes[0].pitch, 67);
}
