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

//! Liste des `\score` d'un fichier à deux `\book`, recommandation et
//! sélection explicite. Fixture réduite de la structure d'`Encantada.ly`
//! (deux livres, une gravure puis un `\score` MIDI `\transpose` +
//! `\unfoldRepeats` dans chacun), sans copier la partition de l'utilisateur.

use scoretk_lilypond_import::{
    list_lilypond_scores, read_lilypond_reporting, read_lilypond_with_options, LyReadOptions,
};

const SOURCE: &str = r#"
\version "2.22.2"
\header { title = "Choix" }
upper = \relative c' { \time 4/4 c4 d e f }
lower = \relative c { \time 4/4 c4 d e f }
\book {
    \header { bookOutputSuffix = "piano" }
    \score {
        << \new Staff { \upper } \new Staff { \lower } >>
        \header { piece = "Deux portées" }
        \layout { }
    }
    \score {
        \transpose c d \unfoldRepeats
        << \new Staff { \upper } \new Staff { \lower } >>
        \midi { }
    }
}
\book {
    \header { bookOutputSuffix = "voice" title = "Second livre" }
    \score {
        \new Staff { \upper }
        \header { piece = "Une portée" }
        \layout { }
    }
    \score { \new Staff { \upper } \midi { } }
}
"#;

#[test]
fn lists_every_score_with_its_book_and_features() {
    let list = list_lilypond_scores(SOURCE).expect("liste");
    assert_eq!(list.scores.len(), 4);
    assert_eq!(list.recommended, Some(0));

    let piano = &list.scores[0];
    assert_eq!(piano.book, Some(0));
    assert_eq!(piano.book_output_suffix.as_deref(), Some("piano"));
    assert_eq!(piano.title.as_deref(), Some("Choix"));
    assert_eq!(piano.piece.as_deref(), Some("Deux portées"));
    assert_eq!(piano.staves, 2);
    assert_eq!(piano.group_types, ["Staff", "Staff"]);
    assert!(piano.has_layout);
    assert!(!piano.midi_only);
    assert!(!piano.unfold_repeats);
    assert!(!piano.transpose);
    assert!(piano.explicit);
    assert!(piano.recommended);

    let midi = &list.scores[1];
    assert_eq!(midi.book, Some(0));
    assert!(!midi.has_layout);
    assert!(midi.midi_only);
    assert!(midi.unfold_repeats);
    assert!(midi.transpose);
    assert!(!midi.recommended);

    let voice = &list.scores[2];
    assert_eq!(voice.book, Some(1));
    assert_eq!(voice.book_output_suffix.as_deref(), Some("voice"));
    assert_eq!(voice.title.as_deref(), Some("Second livre"));
    assert_eq!(voice.piece.as_deref(), Some("Une portée"));
    assert_eq!(voice.staves, 1);
    assert!(!voice.recommended);

    assert!(list.scores[3].midi_only);
    let lines = list.to_lines();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].starts_with(" 0 * "));
    assert!(lines[1].contains("midi-only"));
    assert!(lines[1].contains("unfold-repeats"));
    assert!(lines[2].contains("title=\"Second livre\""));
}

#[test]
fn default_read_uses_the_recommended_score() {
    let (score, warnings) = read_lilypond_reporting(SOURCE).expect("lecture par défaut");
    assert_eq!(score.staves.len(), 2);
    assert_eq!(
        warnings
            .iter()
            .filter(|warning| warning.message.contains("partition supplémentaire ignorée"))
            .count(),
        3,
    );
}

#[test]
fn explicit_index_reads_the_other_score() {
    let (score, _) = read_lilypond_with_options(
        SOURCE,
        &LyReadOptions {
            score: Some(2),
            ..LyReadOptions::default()
        },
    )
    .expect("lecture du second livre");
    assert_eq!(score.staves.len(), 1, "l'index 2 ne porte qu'une portée");

    // Le `\score` MIDI transposé est aussi sélectionnable : c'est une vue de
    // lecture, pas la gravure recommandée.
    let (score, _) = read_lilypond_with_options(
        SOURCE,
        &LyReadOptions {
            score: Some(1),
            ..LyReadOptions::default()
        },
    )
    .expect("lecture du score MIDI");
    assert_eq!(score.staves.len(), 2);
}

#[test]
fn an_unknown_index_is_an_explicit_error() {
    let error = read_lilypond_with_options(
        SOURCE,
        &LyReadOptions {
            score: Some(9),
            ..LyReadOptions::default()
        },
    )
    .expect_err("index hors limites");
    assert!(error.to_string().contains("hors limites"), "{error}");
}
