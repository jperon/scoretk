// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `importexport/mei/internal/meiexporter.cpp` et
// `meiconverter.cpp` de MuseScore Studio 4.7.4, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Écriture du MEI 5.1 complet (`mei-all`) depuis le modèle pivot.

mod beams;
mod capabilities;
mod header;
mod nabc;
mod neumes;
mod writer;

pub use capabilities::CAPABILITIES;
pub use scoretk_mei_common::Error;

use scoretk_core::model::Score;

/// Options d'écriture MEI, calquées sur `MeiConfiguration`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeiOptions {
    /// Écrit les ruptures de page et de système (`layout`).
    pub layout: bool,
    /// Date d'encodage écrite dans le `<date isodate>`, constante par défaut
    /// pour la reproductibilité.
    pub encoding_date: String,
    /// Émet les porteurs source-privés `gabc:` / `layout:` (`@label`,
    /// `@type="gabc-*"`, jetons NABC) pour les faits que MEI 5.1 ne porte pas.
    /// Le défaut reste `true` pour que les octets MEI des sources
    /// grégoriennes ne changent pas.
    pub gabc_private: bool,
    /// Émet les `<annot type="gabc-*">` qui dupliquent les jetons atomiques
    /// du `.gabc` (orthographe des glyphes, signes, barres, clés, en-têtes).
    /// Extension scoretk, **désactivée par défaut** : le module NEUMES 5.1
    /// standard suffit à un lecteur conforme aux *Guidelines* ch. 6.
    pub gabc_tokens: bool,
    /// Écrit le module NEUMES 5.1 au lieu de la projection CMN dérivée pour un
    /// `.gabc`. Le défaut est `false` : Cantus grave le MEI avec Verovio, qui
    /// n'y rend ni `<syl>` ni mesure pour le module NEUMES, alors que la
    /// projection CMN donne la même gravure que le MusicXML du `.gabc`.
    pub gabc_neume_view: bool,
    /// Même effet que l'option `gabcModernClef` de l'export MusicXML : portée
    /// à cinq lignes et clé de sol (avec `8vb` pour un registre grave).
    pub gabc_modern_clef: bool,
}

impl Default for MeiOptions {
    fn default() -> Self {
        Self {
            layout: true,
            encoding_date: "2026-01-01T00:00:00".to_owned(),
            gabc_private: true,
            gabc_tokens: false,
            gabc_neume_view: false,
            gabc_modern_clef: false,
        }
    }
}

/// Écrit une partition au format MEI 5.1.
pub fn write_mei(score: &Score) -> Result<String, Error> {
    write_mei_with(score, &MeiOptions::default())
}

/// Écrit une partition avec des options explicites.
pub fn write_mei_with(score: &Score, options: &MeiOptions) -> Result<String, Error> {
    // MuseScore engraves only explicit accidentals, but MusicXML, MEI and
    // LilyPond often omit the sign and rely on the notation rule. Use the
    // shared `apply_accidentals` (key signature + per-measure state on the
    // same step/octave, ties included) on a copy so the pivot stays untouched.
    let mut resolved = score.clone();
    scoretk_core::model::apply_accidentals(&mut resolved);
    writer::write(&resolved, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_write_the_complete_carriers() {
        let options = MeiOptions::default();
        assert!(options.layout);
        assert!(options.gabc_private);
        assert!(!options.gabc_tokens);
        assert!(!options.gabc_neume_view);
        assert!(!options.gabc_modern_clef);
        assert_eq!(options.encoding_date, "2026-01-01T00:00:00");
    }
}
