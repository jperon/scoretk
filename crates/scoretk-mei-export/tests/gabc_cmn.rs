// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit de la vue CMN du chant grégorien en
// MEI, telle que Cantus la grave avec Verovio (paroles comprises).
// Rédigé en Rust en 2026, sans code C++ distribué.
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

//! Le module NEUMES est conforme à MEI 5.1, mais Verovio 4.5.1 n'y grave pas
//! `<syl>` et n'y construit ni mesure ni tête de note moderne. Pour Cantus, la
//! sortie MEI d'un `.gabc` doit suivre le même modèle que sa sortie MusicXML :
//! la projection moderne dérivée (L0/L1), avec ses paroles et ses mesures.

use scoretk_gabc_import::read_gabc;
use scoretk_mei_export::{write_mei, write_mei_with, MeiOptions};

const CHANT: &str = "name: Test;\n%%\n(c4)Ky(f)ri(e)ie(g h)\n";

#[test]
fn gabc_defaults_to_a_modern_cmn_score_with_lyrics() {
    let score = read_gabc(CHANT).expect("GABC import");
    let mei = write_mei(&score).expect("CMN MEI export");
    assert!(mei.contains("<measure "), "no measure: {mei}");
    assert!(mei.contains("<syl"), "no sung syllable: {mei}");
    assert!(!mei.contains("<syllable"), "neume module used: {mei}");
    assert!(!mei.contains("<neume"), "neume module used: {mei}");
}

#[test]
fn gabc_modern_clef_has_the_same_effect_as_in_musicxml() {
    let score = read_gabc(CHANT).expect("GABC import");
    let plain = write_mei(&score).expect("default CMN MEI");
    assert!(plain.contains("lines=\"4\""), "{plain}");
    assert!(plain.contains("shape=\"C\""), "{plain}");

    let modern = write_mei_with(
        &score,
        &MeiOptions {
            gabc_modern_clef: true,
            ..MeiOptions::default()
        },
    )
    .expect("modern clef CMN MEI");
    assert!(modern.contains("lines=\"5\""), "{modern}");
    assert!(modern.contains("shape=\"G\" line=\"2\""), "{modern}");
}

#[test]
fn the_neume_module_is_still_available_as_an_option() {
    let score = read_gabc(CHANT).expect("GABC import");
    let mei = write_mei_with(
        &score,
        &MeiOptions {
            gabc_neume_view: true,
            ..MeiOptions::default()
        },
    )
    .expect("NEUMES MEI export");
    assert!(mei.contains("<syllable"), "{mei}");
    assert!(mei.contains("<neume"), "{mei}");
    assert!(!mei.contains("<measure "), "{mei}");
}
