// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! `merge_matching_rests` n'est vrai que si la source charge
//! `Merge_rests_engraver` (`scm/scheme-engravers.scm:385-461`) : ce graveur
//! n'est pas dans `ly/engraver-init.ly` (2.27), MuseScore le laisse à `false`.

use scoretk_lilypond_import::{read_lilypond, read_lilypond_with_options, LyReadOptions};

fn lit(source: &str) -> scoretk_core::model::Score {
    read_lilypond(source).unwrap_or_else(|error| panic!("lecture : {error}"))
}

#[test]
fn consists_in_choir_staff_is_not_staff() {
    let source = r#"\version "2.24.0"
\score { \new Staff { c'4 r4 } }
\layout {
  \context { \Staff }
  \context { \ChoirStaff \consists Merge_rests_engraver }
}
"#;
    assert!(!lit(source).staves[0].merge_matching_rests);
}

#[test]
fn with_on_another_context_is_ignored() {
    let voice = r#"\version "2.24.0"
\score { \new Staff { \new Voice \with { \consists Merge_rests_engraver } { c'4 r4 } } }
"#;
    assert!(!lit(voice).staves[0].merge_matching_rests);
    let choir = r#"\version "2.24.0"
\score {
  \new ChoirStaff \with { \consists Merge_rests_engraver } << \new Staff { c'4 r4 } >>
}
"#;
    assert!(!lit(choir).staves[0].merge_matching_rests);
}

#[test]
fn a_score_layout_does_not_leak_into_the_other_scores() {
    let source = r#"\version "2.24.0"
\score { \new Staff { c'4 r4 } }
\score {
  \new Staff { d'4 r4 }
  \layout { \context { \Staff \consists Merge_rests_engraver } }
}
\score { \new Staff { e'4 r4 } }
"#;
    for (index, expected) in [(0, false), (1, true), (2, false)] {
        let options = LyReadOptions {
            score: Some(index),
            ..LyReadOptions::default()
        };
        let (score, _) = read_lilypond_with_options(source, &options).expect("lecture");
        assert_eq!(
            score.staves[0].merge_matching_rests, expected,
            "score {index}"
        );
    }
}

#[test]
fn defaut_false() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } }\n";
    let score = lit(source);
    assert!(!score.staves[0].merge_matching_rests);
}

#[test]
fn layout_staff_consists_true() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } }\n\
        \\layout { \\context { \\Staff \\consists Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
}

#[test]
fn layout_score_consists_true() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } \\layout { \\context { \\Staff \\consists \"Merge_rests_engraver\" } } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
}

#[test]
fn layout_score_context_true() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } }\n\
        \\layout { \\context { \\Score \\consists #Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
}

#[test]
fn with_consists_true() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff \\with { \\consists \"Merge_rests_engraver\" } { \\fixed c' { c'4 r4 } } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
}

#[test]
fn noms_avec_ou_sans_guillemets_et_diese() {
    for name in [
        "Merge_rests_engraver",
        "\"Merge_rests_engraver\"",
        "#Merge_rests_engraver",
    ] {
        let source = format!(
            "\\version \"2.24.0\"\n\
             \\score {{ \\new Staff {{ \\fixed c' {{ c'4 r4 }} }} }}\n\
             \\layout {{ \\context {{ \\Staff \\consists {name} }} }}\n"
        );
        let score = lit(&source);
        assert!(
            score.staves[0].merge_matching_rests,
            "variante non reconnue : {name}"
        );
    }
}

#[test]
fn remove_annule_dans_le_meme_bloc() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } }\n\
        \\layout { \\context { \\Staff \\consists Merge_rests_engraver \\remove Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(!score.staves[0].merge_matching_rests);
}

#[test]
fn with_l_emporte_sur_layout() {
    // layout active, with retire.
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff \\with { \\remove Merge_rests_engraver } { \\fixed c' { c'4 r4 } } }\n\
        \\layout { \\context { \\Staff \\consists Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(!score.staves[0].merge_matching_rests);

    // layout inactif, with active.
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff \\with { \\consists Merge_rests_engraver } { \\fixed c' { c'4 r4 } } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
}

#[test]
fn voice_context_sans_effet() {
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff { \\fixed c' { c'4 r4 } } }\n\
        \\layout { \\context { \\Voice \\consists Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(!score.staves[0].merge_matching_rests);
}

#[test]
fn plusieurs_portees_toutes_concernees() {
    let source = "\\version \"2.24.0\"\n\
        \\score { << \\new Staff { \\fixed c' { c'4 r4 } } \\new Staff { \\fixed c { \\clef bass c4 r4 } } >> }\n\
        \\layout { \\context { \\Staff \\consists Merge_rests_engraver } }\n";
    let score = lit(source);
    assert!(score.staves[0].merge_matching_rests);
    assert!(score.staves[1].merge_matching_rests);
}
