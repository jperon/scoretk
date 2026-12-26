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

//! Doigtés des accords et des notes seules.
//!
//! Un doigté écrit à l'intérieur d'un accord (`<c-1 e-3 g-5>`) appartient à
//! sa note : `chord_body_element` le met dans les `articulations` de son
//! `NoteEvent` (`lily/parser.yy:3164-3177`), que
//! `New_fingering_engraver::acknowledge_rhythmic_head` attache à cette tête
//! (`lily/new-fingering-engraver.cc:99-138`). Un doigté écrit après l'accord
//! (`<c e g>-1-3-5`) ou après la figure d'une note seule (`c4-1`) appartient
//! à l'`EventChord` (`note_chord_element`, `lily/parser.yy:3126-3142`) :
//! `Fingering_engraver` l'empile sans le lier à une note
//! (`lily/fingering-engraver.cc:79-89,102-126`) ; le modèle, lui, exige un
//! parent `Note` (`Fingering(Note*)`, `engraving/dom/fingering.h:43-48`),
//! il va donc sur la première tête, jamais dupliqué.

use scoretk_lilypond_import::read_lilypond;

/// Lit une musique dans une portée unique, en mode `\fixed c'`.
fn lire(music: &str) -> scoretk_core::model::Score {
    let source = format!(
        "\\version \"2.24.0\"\n\
         \\language \"english\"\n\
         \\score {{ \\new Staff {{ \\fixed c' {{ {music} }} }} }}\n"
    );
    read_lilypond(&source).unwrap_or_else(|error| panic!("lecture : {error}"))
}

/// Doigtés de chaque note (hauteur, textes), dans l'ordre d'insertion.
fn doigtes(score: &scoretk_core::model::Score) -> Vec<(u8, Vec<&str>)> {
    score
        .notes
        .iter()
        .map(|note| {
            (
                note.pitch,
                note.fingerings
                    .iter()
                    .map(|doigte| doigte.text.as_str())
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn doigte_interieur_a_l_accord_appartient_a_sa_note() {
    // Le défaut mesuré : `\relative c'' { <c-1 e-3 g-5>4 }` donnait trois
    // notes portant chacune 1, 3 et 5. Attendu : c porte 1, e porte 3,
    // g porte 5.
    let source = "\\version \"2.24.0\"\n\
        \\score { \\new Staff \\relative c'' { <c-1 e-3 g-5>4 } }";
    let score = read_lilypond(source).expect("lecture");
    assert_eq!(
        doigtes(&score),
        vec![(72, vec!["1"]), (76, vec!["3"]), (79, vec!["5"])]
    );
}

#[test]
fn doigtes_apres_l_accord_vont_sur_la_premiere_tete() {
    // `<c e g>-1-3-5` : LilyPond empile les doigtés sur l'accord sans les
    // lier à une note ; le modèle les met sur la première tête, jamais
    // dupliqués sur les autres.
    let score = lire("<c e g>4-1-3-5");
    assert_eq!(
        doigtes(&score),
        vec![(60, vec!["1", "3", "5"]), (64, vec![]), (67, vec![])]
    );
}

#[test]
fn doigtes_interne_et_externe_s_additionnent_sur_la_premiere_tete() {
    // `-1` est écrit dans l'accord, `-2` après : la première tête porte les
    // deux dans l'ordre écrit, l'autre ne porte rien.
    let score = lire("<c-1 e>4-2");
    assert_eq!(doigtes(&score), vec![(60, vec!["1", "2"]), (64, vec![])]);
}

#[test]
fn note_seule_garde_son_doigte() {
    let score = lire("c4-1");
    assert_eq!(doigtes(&score), vec![(60, vec!["1"])]);
}

#[test]
fn note_seule_garde_plusieurs_doigtes_dans_l_ordre() {
    let score = lire("c4-1-3-5");
    assert_eq!(doigtes(&score), vec![(60, vec!["1", "3", "5"])]);
}

#[test]
fn agrements_gardent_leurs_doigtes() {
    // Accord d'agrément : chaque tête garde son doigté interne.
    let score = lire("\\grace { <d-1 f-3> } g4");
    let mut resultat = doigtes(&score);
    resultat.sort_by_key(|(hauteur, _)| *hauteur);
    assert_eq!(
        resultat,
        vec![(62, vec!["1"]), (65, vec!["3"]), (67, vec![])]
    );

    // Doigté écrit après l'agrément entier (`\grace { e8-1 }`) : il va sur
    // sa première tête, la note principale n'en reçoit aucun.
    let score = lire("\\grace { e8-1 } a4");
    let mut resultat = doigtes(&score);
    resultat.sort_by_key(|(hauteur, _)| *hauteur);
    assert_eq!(resultat, vec![(64, vec!["1"]), (69, vec![])]);
}

#[test]
fn repetition_q_ne_duplique_pas_les_doigtes() {
    // `q` ne reprend que les hauteurs (« don't keep anything but the
    // rhythmic events themselves », `ly/chord-repetition-init.ly:22-34`) :
    // ni les doigtés de l'accord modèle, ni les siens au-delà de sa
    // première tête.
    let score = lire("<c-1 e-3>4 q4 q4-5");
    assert_eq!(
        doigtes(&score),
        vec![
            (60, vec!["1"]),
            (64, vec!["3"]),
            (60, vec![]),
            (64, vec![]),
            (60, vec!["5"]),
            (64, vec![]),
        ]
    );
}
