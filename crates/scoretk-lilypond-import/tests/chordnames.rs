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

//! Grilles `ChordNames` : symboles d'accord sur la portée de la mélodie.
//!
//! Reproduction réduite de `LaMouetteGrise_EtBerceDansLaBrise.ly` : une grille
//! `\chordmode` portée par `\context ChordNames` avec `chordChanges = ##t`,
//! une seule portée chantée et des paroles `\addlyrics`.

use scoretk_core::model::{Annotation, Fraction, Harmony};
use scoretk_lilypond_import::read_lilypond;
use scoretk_musicxml_export::export_musicxml;

/// Harmonies du modèle, avec leur tick absolu.
fn harmonies(score: &scoretk_core::model::Score) -> Vec<(Fraction, Harmony)> {
    let mut result = Vec::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            for entry in &segment.annotations {
                if let Annotation::Harmony(harmony) = &entry.annotation {
                    result.push((segment.tick, harmony.clone()));
                }
            }
        }
    }
    result.sort_by_key(|(tick, _)| *tick);
    result
}

const SOURCE: &str = r#"\version "2.24.0"
\language "english"
global = { \time 3/4 }
accords = \chordmode { s4 a4:m d4:m e4:m a4:m }
\score {
  <<
    \context ChordNames \with { chordChanges = ##t } \unfoldRepeats \accords
    \new Staff { \global \fixed c' { c'4 d' e' f' g' a' } }
    \addlyrics { Do -- re mi fa sol la }
  >>
}
"#;

#[test]
fn context_chordnames_donne_des_harmonies_sur_la_seule_portee() {
    let score = read_lilypond(SOURCE).expect("lecture");
    assert_eq!(
        score.staves.len(),
        1,
        "une seule portée, pas de grille en notes"
    );
    assert_eq!(score.parts.len(), 1, "une seule partie");
    assert_eq!(score.notes.len(), 6, "seules les notes de la mélodie");

    let found = harmonies(&score);
    assert_eq!(
        found
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Am", "Dm", "Em", "Am"],
        "noms d'accords LilyPond"
    );
    assert_eq!(
        found.iter().map(|(tick, _)| *tick).collect::<Vec<_>>(),
        vec![
            Fraction::new(1, 4),
            Fraction::new(1, 2),
            Fraction::new(3, 4),
            Fraction::ONE,
        ],
        "accords attachés aux temps de la mélodie"
    );
    for (_, harmony) in &found {
        assert!(!harmony.name.is_empty(), "suffixe MusicXML");
        assert!(harmony.root_tpc != scoretk_core::model::tpc::INVALID);
    }
    // Les paroles sont portées par la voix de la mélodie, pas par une grille.
    let lyrics: Vec<String> = score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.elements().iter().filter_map(|item| item.as_ref()))
        .filter_map(|item| item.as_chord_rest())
        .flat_map(|rest| rest.lyrics.iter().map(|lyric| lyric.text.clone()))
        .collect();
    assert_eq!(lyrics, vec!["Do", "re", "mi", "fa", "sol", "la"]);
}

#[test]
fn chord_changes_supprime_les_symboles_inchanges() {
    let source = SOURCE.replace("a4:m d4:m e4:m a4:m", "a4:m a4:m d4:m d4:m e4:m a4:m");
    let score = read_lilypond(&source).expect("lecture");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Am", "Dm", "Em", "Am"],
        "chordChanges = ##t : un symbole seulement au changement"
    );

    let without = source.replace("chordChanges = ##t", "");
    let score = read_lilypond(&without).expect("lecture sans chordChanges");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Am", "Am", "Dm", "Dm", "Em", "Am"],
        "sans chordChanges, tous les symboles sont écrits"
    );
}

/// `\set chordChanges = ##t` **dans le corps** du contexte porte aussi sur
/// une grille fournie par une variable (Encantada : `\new ChordNames {
/// \set chordChanges = ##t \accords }`), pas seulement `\with { … }`.
#[test]
fn set_chord_changes_dans_le_corps_de_la_grille() {
    let source = r#"\version "2.24.0"
\language "english"
accords = \chordmode { a4:m a:m d:m d:m e:m a:m }
\score {
  <<
    \new ChordNames { \set chordChanges = ##t \accords }
    \new Staff { \fixed c' { c'4 d' e' f' g' a' } }
  >>
}
"#;
    let score = read_lilypond(source).expect("lecture");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Am", "Dm", "Em", "Am"],
        r"le \set du corps de la grille supprime les symboles inchangés"
    );

    let sans_set = source.replace("\\set chordChanges = ##t ", "");
    let score = read_lilypond(&sans_set).expect("lecture sans \\set");
    assert_eq!(
        harmonies(&score).len(),
        6,
        "sans la propriété, toutes les noires portent leur nom"
    );
}

/// `\transpose a g` enveloppe la grille comme la portée : les noms
/// d'accords sont transposés, racine et basse comprises (candidat 2
/// d'`Encantada.ly`, où l'on lit `Am` au lieu de `Gm`).
#[test]
fn transpose_sapplique_aux_noms_daccords() {
    let source = r#"\version "2.24.0"
\language "english"
accords = \chordmode { a4:m a:m c4 c a4:m/g a:m/g }
\score {
  \transpose a g <<
    \new ChordNames { \set chordChanges = ##t \accords }
    \new Staff { \fixed c' { c'4 d' e' f' g' a' } }
  >>
}
"#;
    let score = read_lilypond(source).expect("lecture transposée");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Gm", "Bb", "Gm/F"],
        "la racine et la basse suivent le \\transpose"
    );
    let xml = export_musicxml(&score).expect("MusicXML");
    assert!(xml.contains("<root-step>G</root-step>"), "{xml}");
    assert!(xml.contains("<root-step>B</root-step>"), "{xml}");
    assert!(xml.contains("<bass-step>F</bass-step>"), "{xml}");
}

#[test]
fn new_chordnames_et_chords_sont_aussi_des_harmonies() {
    let new = read_lilypond(
        "grille = \\chordmode { c2 c:m7 }\n\
         \\score { << \\new ChordNames \\with { chordChanges = ##t } \\grille \
         \\new Staff { c'2 d'2 } >> }",
    )
    .expect("grille \\new ChordNames");
    assert_eq!(new.staves.len(), 1);
    assert_eq!(
        harmonies(&new)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "Cm7"]
    );
    assert_eq!(new.notes.len(), 2, "mélodie seule");

    let chords = read_lilypond("\\score { << \\chords { c2 c:m7 } \\new Staff { c'2 d'2 } >> }")
        .expect("grille \\chords");
    assert_eq!(chords.staves.len(), 1);
    assert_eq!(
        harmonies(&chords)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "Cm7"]
    );
}

#[test]
fn chemin_musicxml_transporte_les_harmonies() {
    let score = read_lilypond(SOURCE).expect("lecture");
    let xml = export_musicxml(&score).expect("MusicXML");
    assert_eq!(xml.matches("<harmony").count(), 4, "quatre symboles");
    assert!(xml.contains("<root-step>A</root-step>"), "{xml}");
    assert!(xml.contains("<kind text=\"m\">minor</kind>"), "{xml}");
    let major = read_lilypond("\\score { << \\chords { c4 c:m7 } \\new Staff { c'4 d'4 } >> }")
        .expect("lecture");
    let xml = export_musicxml(&major).expect("MusicXML");
    assert!(xml.contains("<kind>major</kind>"), "{xml}");
    assert!(
        xml.contains("<kind text=\"m7\">minor-seventh</kind>"),
        "{xml}"
    );
}

/// Une grille sans portée : LilyPond grave les noms seuls, sans musique jouée
/// (`lily/parser.yy:2697-2708`, `ly/engraver-init.ly:705-721`). Le modèle doit
/// garder les harmonies sur un porteur silencieux.
const GRID_ONLY: &str = r#"\version "2.24.0"
\language "english"
\score {
  \new ChordNames \chordmode { c4 d:m7 g:7 c }
}
"#;

/// Tous les éléments du porteur sont des silences invisibles : la grille est
/// gravée comme texte, aucun silence ne doit apparaître dans la gravure.
fn invisible_rests(score: &scoretk_core::model::Score) -> (usize, usize) {
    let mut total = 0;
    let mut invisible = 0;
    for measure in &score.measures {
        for segment in &measure.segments {
            for item in segment.elements().iter().flatten() {
                if let Some(chord_rest) = item.as_chord_rest() {
                    total += 1;
                    if let scoretk_core::model::ChordRestKind::Rest(rest) = &chord_rest.kind {
                        if !rest.visible {
                            invisible += 1;
                        }
                    }
                }
            }
        }
    }
    (total, invisible)
}

#[test]
fn grille_chordnames_seule_porte_ses_harmonies_sur_des_silences_invisibles() {
    let score = read_lilypond(GRID_ONLY).expect("lecture de la grille seule");
    assert_eq!(score.staves.len(), 1, "un porteur pour les symboles");
    assert_eq!(score.parts.len(), 1, "une partie pour le porteur");
    assert_eq!(score.notes.len(), 0, "aucune note jouée");
    assert!(!score.measures.is_empty(), "une mesure pour les symboles");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "Dm7", "G7", "C"]
    );
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(tick, _)| *tick)
            .collect::<Vec<_>>(),
        vec![
            Fraction::ZERO,
            Fraction::new(1, 4),
            Fraction::new(1, 2),
            Fraction::new(3, 4),
        ]
    );
    let (total, invisible) = invisible_rests(&score);
    assert!(total > 0, "le porteur doit porter des silences");
    assert_eq!(total, invisible, "tous les silences sont invisibles");

    let xml = export_musicxml(&score).expect("MusicXML de la grille seule");
    assert_eq!(xml.matches("<harmony").count(), 4, "quatre symboles");
    assert!(xml.contains("<root-step>D</root-step>"), "{xml}");
    assert!(
        xml.contains("<kind text=\"m7\">minor-seventh</kind>"),
        "{xml}"
    );
}

#[test]
fn grille_context_chordnames_seule_porte_ses_harmonies() {
    let source = GRID_ONLY.replace(
        "\\new ChordNames \\chordmode { c4 d:m7 g:7 c }",
        "<< \\context ChordNames \\chordmode { c4 d:m7 g:7 c } >>",
    );
    let score = read_lilypond(&source).expect("lecture du context seul");
    assert_eq!(score.staves.len(), 1);
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.notes.len(), 0);
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "Dm7", "G7", "C"]
    );
}

/// Témoin : avec une portée, la grille ne crée pas de porteur supplémentaire
/// et ses harmonies restent attachées à la mélodie.
#[test]
fn grille_avec_staff_ne_change_pas_de_porteur() {
    let source = GRID_ONLY.replace(
        "  \\new ChordNames \\chordmode { c4 d:m7 g:7 c }",
        "  << \\new ChordNames \\chordmode { c4 d:m7 g:7 c }\n     \\new Staff { \\fixed c' { c'4 d'4 e'4 f'4 } } >>",
    );
    let score = read_lilypond(&source).expect("lecture du témoin");
    assert_eq!(score.staves.len(), 1, "la mélodie reste l'unique portée");
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.notes.len(), 4, "seules les notes de la mélodie");
    assert_eq!(
        harmonies(&score)
            .iter()
            .map(|(_, h)| h.text.as_str())
            .collect::<Vec<_>>(),
        vec!["C", "Dm7", "G7", "C"]
    );
    let (total, invisible) = invisible_rests(&score);
    assert_eq!(invisible, 0, "les notes du témoin ne sont pas des silences");
    assert!(total >= 4);
}
