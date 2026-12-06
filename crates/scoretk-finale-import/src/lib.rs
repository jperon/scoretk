// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. Le décodage de `score.dat` porte sur l'algorithme
// publié par Robert Patterson (denigma, MIT, Copyright (C) 2024 Robert
// Patterson, <https://github.com/rpatters1/denigma>), réécrit en Rust en 2026.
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

//! Lecture des partitions Finale `.musx` (Finale 25+) vers le modèle pivot.
//!
//! Un `.musx` est une archive ZIP contenant `score.dat` : un flux EnigmaXML
//! gzipé puis obfusqué par un XOR déterministe. Le lecteur travaille uniquement
//! en mémoire, comme les autres crates de direction.

use scoretk_core::model::Score;

pub mod articulations;
pub mod container;
pub mod document;
pub mod mus;
pub mod reader;
pub mod slurs;
pub mod staff_attributes;
pub mod tables;
pub mod voices;

pub use container::{decode_score_dat, read_enigma_xml, recode_buffer};
pub use mus::{read_mus, recognize_mus, MusRecognition};
pub use reader::read_musx;

/// Erreurs de lecture Finale.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// L'archive ZIP est invalide ou ne contient pas `score.dat`.
    #[error("conteneur .musx invalide : {0}")]
    Container(String),
    /// Le flux gzip obtenu après déobfuscation est illisible.
    #[error("score.dat illisible : {0}")]
    Decode(String),
    /// Le document EnigmaXML est mal formé.
    #[error("EnigmaXML invalide : {0}")]
    Xml(#[from] scoretk_xml_common::Error),
    /// Le document n'a pas la structure attendue.
    #[error("document EnigmaXML inattendu : {0}")]
    InvalidDocument(String),
    /// Version de Finale hors du sous-ensemble porté.
    #[error("version Finale non prise en charge : {0}")]
    UnsupportedVersion(String),
}

/// Résultat de la lecture Finale.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Vrai pour une entrée volontairement hors périmètre (exit code 3 de la CLI).
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::UnsupportedVersion(_))
    }
}

/// Décode un `.musx` et construit une partition.
///
/// Les métadonnées, parties, portées, mesures, clefs/armures/métriques, notes,
/// silences, accords, n-olets, voix, liaisons, paroles, barres, reprises,
/// nuances et textes sont convertis dans la mesure du possible ; les pertes
/// sont décrites dans `docs/agents/finale.md`.
pub fn read(bytes: &[u8]) -> Result<Score> {
    read_musx(bytes)
}
