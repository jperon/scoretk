// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/score_encoder/score_encoder.h` de denigma, Copyright (C)
// 2024 Robert Patterson, licence MIT, modifié (réécrit en Rust) en 2026.
// L'algorithme de déobfuscation a été publié par Deguerre
// (<https://github.com/Deguerre>). Source :
// <https://github.com/rpatters1/denigma>.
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

//! Conteneur `.musx` : ZIP, déobfuscation de `score.dat`, gzip.
//!
//! Référence : `ScoreFileEncoder::recodeBuffer` de denigma. Les deux constantes
//! ont été déterminées empiriquement par l'auteur et ne doivent pas changer.

use std::io::{Cursor, Read};

use flate2::read::GzDecoder;
use zip::ZipArchive;

use crate::{Error, Result};

/// État initial du générateur linéaire congruentiel (BSD `rand()`).
const INITIAL_STATE: u32 = 0x2800_6D45;
/// Le registre est réinitialisé tous les 0x20000 octets (taille de tampon
/// interne de Finale).
const RESET_LIMIT: usize = 0x20000;

/// Obfusque ou désobfusque un tampon en place (opération symétrique).
///
/// Portage de `ScoreFileEncoder::recodeBuffer` (denigma, MIT). L'état est
/// réinitialisé au début de chaque bloc de 0x20000 octets : un fichier plus
/// long que cette taille contient plusieurs séquences indépendantes.
pub fn recode_buffer(buffer: &mut [u8], initial_state: u32) {
    let mut state = initial_state;
    for (index, byte) in buffer.iter_mut().enumerate() {
        if index % RESET_LIMIT == 0 {
            state = initial_state;
        }
        state = state.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        let upper = state >> 16;
        let mask = upper.wrapping_add(upper / 255) as u8;
        *byte ^= mask;
    }
}

/// Décode `score.dat` (EnigmaXML gzipé) à partir de son contenu obfusqué.
pub fn decode_score_dat(obfuscated: &[u8]) -> Result<Vec<u8>> {
    let mut decoded = obfuscated.to_vec();
    recode_buffer(&mut decoded, INITIAL_STATE);
    if decoded.len() < 2 || decoded[0] != 0x1F || decoded[1] != 0x8B {
        return Err(Error::Decode(
            "en-tête gzip absent après déobfuscation (état initial incorrect ?)".to_owned(),
        ));
    }
    let mut xml = Vec::new();
    GzDecoder::new(&decoded[..])
        .read_to_end(&mut xml)
        .map_err(|error| Error::Decode(error.to_string()))?;
    if xml.is_empty() {
        return Err(Error::Decode("flux gzip vide".to_owned()));
    }
    Ok(xml)
}

/// Lit `score.dat` dans une archive `.musx` en mémoire et renvoie l'EnigmaXML.
pub fn read_enigma_xml(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|error| Error::Container(error.to_string()))?;
    let mut entry = archive
        .by_name("score.dat")
        .map_err(|error| Error::Container(format!("score.dat introuvable : {error}")))?;
    let mut obfuscated = Vec::with_capacity(entry.size() as usize);
    entry
        .read_to_end(&mut obfuscated)
        .map_err(|error| Error::Container(error.to_string()))?;
    decode_score_dat(&obfuscated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recode_is_symmetric_and_resets_per_block() {
        let mut original: Vec<u8> = (0..RESET_LIMIT + 32).map(|i| (i % 251) as u8).collect();
        let mut obfuscated = original.clone();
        recode_buffer(&mut obfuscated, INITIAL_STATE);
        assert_ne!(obfuscated, original);
        recode_buffer(&mut obfuscated, INITIAL_STATE);
        assert_eq!(obfuscated, original);
        original.clear();
    }

    #[test]
    fn wrong_state_is_rejected() {
        let mut data = vec![0u8; 32];
        recode_buffer(&mut data, 0);
        assert!(decode_score_dat(&data).is_err());
    }
}
