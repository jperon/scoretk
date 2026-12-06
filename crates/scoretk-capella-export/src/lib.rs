// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : façade d'écriture CapXML, d'après le schéma
// `CapXML-2.0.0.xsd` publié par capella-software AG.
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

//! Écriture de CapXML 2.0 dans une archive ZIP contenant `score.xml`.

mod capabilities;
mod writer;

pub use capabilities::CAPABILITIES;
pub use scoretk_capella_common::Error;

use scoretk_core::model::Score;

/// Options d'écriture CapXML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapellaOptions {
    /// Nombre de mesures par système. CapXML n'a pas de notion de mesure
    /// indépendante du système : ce découpage est purement visuel.
    pub measures_per_system: usize,
    /// Nom écrit dans `<info><encodingSoftware>`.
    pub software: String,
}

impl Default for CapellaOptions {
    fn default() -> Self {
        Self {
            measures_per_system: 4,
            software: "scoretk".to_owned(),
        }
    }
}

/// Écrit une partition au format `.capx` (ZIP + `score.xml`).
pub fn write_capx(score: &Score) -> Result<Vec<u8>, Error> {
    write_capx_with(score, &CapellaOptions::default())
}

/// Écrit une partition avec des options explicites.
pub fn write_capx_with(score: &Score, options: &CapellaOptions) -> Result<Vec<u8>, Error> {
    let xml = writer::score_xml(score, options)?;
    writer::zip_capx(&xml)
}
