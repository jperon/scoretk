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

//! Crédits d'en-tête LilyPond : `title`/`composer`/`piece` coexistent.

use scoretk_core::model::CreditStyle;
use scoretk_lilypond_import::read_lilypond;

#[test]
fn header_title_composer_piece_donnent_trois_credits_ordres() {
    let src = "\\version \"2.24.0\"\n\\header { title = \"Titre\" composer = \"Compositeur\" piece = \"510\" }\n\\score { { c'4 } }\n";
    let score = read_lilypond(src).expect("lecture");
    assert_eq!(score.engraving.credits.len(), 3);
    assert_eq!(score.engraving.credits[0].style, CreditStyle::Title);
    assert_eq!(score.engraving.credits[0].text.plain(), "Titre");
    assert_eq!(score.engraving.credits[1].style, CreditStyle::Composer);
    assert_eq!(score.engraving.credits[1].text.plain(), "Compositeur");
    // `piece` : à gauche et en taille normale (scoreTitleMarkup, titling-init.ly),
    // donc pas un grand titre centré.
    assert_eq!(
        score.engraving.credits[2].style,
        CreditStyle::Other("piece".to_owned())
    );
    assert_eq!(score.engraving.credits[2].text.plain(), "510");
    assert_eq!(
        score.engraving.credits[2].justify,
        scoretk_core::model::CreditJustify::Left
    );
}

#[test]
fn header_avec_poet_et_subtitle() {
    let src = "\\version \"2.24.0\"\n\\header { title = \"Titre\" subtitle = \"Sous-titre\" composer = \"Compositeur\" poet = \"Parolier\" piece = \"510\" }\n\\score { { c'4 } }\n";
    let score = read_lilypond(src).expect("lecture");
    assert_eq!(score.engraving.credits.len(), 5);
}

#[test]
fn aller_retour_ecrivain_ne_duplique_pas_les_credits() {
    // Fichier écrit par l'écrivain : champs privés scoretkCredit* présents.
    // Reproduit la forme minimale que l'écrivain émet.
    let src = "\\version \"2.24.0\"\n\\header {\n  title = \"Titre\"\n  composer = \"Compositeur\"\n  piece = \"510\"\n  scoretkCreditA = \"Titre\"\n  scoretkCreditB = \"Compositeur\"\n  scoretkCreditC = \"510\"\n}\n\\score { { c'4 } }\n";
    let score = read_lilypond(src).expect("lecture");
    // Les champs privés portent la liste complète : pas de duplication avec
    // les champs standards.
    assert_eq!(score.engraving.credits.len(), 3);
    assert_eq!(score.engraving.credits[0].text.plain(), "Titre");
    assert_eq!(score.engraving.credits[1].text.plain(), "Compositeur");
    assert_eq!(score.engraving.credits[2].text.plain(), "510");
}
