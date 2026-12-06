// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. La numérotation des voix suit le modèle documenté
// de musxdom (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et la conversion de denigma (MIT,
// Copyright (C) 2024 Robert Patterson, <https://github.com/rpatters1/denigma>),
// réécrits en Rust en 2026.
//
// Preuves :
// - musxdom `src/musx/dom/Entries.h:407-408` : `v2Launch` (`<controller>`) et
//   `voice2` (`<v2>`) sont deux champs distincts ;
// - musxdom `src/musx/dom/Entries.cpp:2694-2718` : `GFrameHoldContext::calcVoices`
//   renvoie `(layer, nombre d'entrées V2)` ;
// - denigma `src/formats/musicxml/musicxml_notes.cpp:870-888` : une frame est
//   parcourue une fois par voix V1/V2 avec `getFirstInterpretedIterator(voiceNumber)` ;
// - denigma `src/formats/musicxml/musicxml.h:84-90` :
//   `musicXmlVoiceNumber = staffIndex * 8 + layer * 2 + v1v2`, quatre layers
//   et deux flux V1/V2 par layer.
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

//! Attribution des voix du pivot aux layers et aux flux V1/V2 de Finale.
//!
//! Le pivot n'a que `VOICES = 4` voix par portée (`scoretk-core`, `model/ids.rs`),
//! alors que denigma en numérote huit par portée. Quand le fichier n'utilise
//! pas la V2, les layers 1 à 4 occupent les voix 0 à 3. Quand il utilise la
//! V2, chaque flux `(layer, V1/V2)` reçoit une voix distincte selon
//! `layer * 2 + v1v2`. Si cette voix est déjà occupée à un tick par un autre
//! flux, [`allocate_voice`] choisit une voix libre ; quand les quatre voix
//! sont prises, le flux surnuméraire est fusionné dans l'accord de la voix
//! préférée (aucune note perdue).

/// Voix du pivot pour une entrée Finale.
///
/// `layer` est l'index de layer 0-based, `v2` vient du nœud `<v2>` de l'entrée.
pub fn finale_voice(layer: usize, v2: bool, has_v2: bool) -> u8 {
    if !has_v2 {
        return layer.min(3) as u8;
    }
    layer
        .saturating_mul(2)
        .saturating_add(usize::from(v2))
        .min(3) as u8
}

/// Voix à utiliser quand la voix de prédilection est déjà occupée à un tick.
///
/// Renvoie la voix libre la plus proche, ou la voix de prédilection si les
/// quatre voix sont prises : dans ce cas l'appelant fusionne les notes dans
/// l'accord existant plutôt que de les écraser.
pub fn allocate_voice(preferred: u8, occupied: &std::collections::BTreeSet<u8>) -> u8 {
    if !occupied.contains(&preferred) {
        return preferred;
    }
    let mut candidates: Vec<u8> = (0..scoretk_core::model::VOICES as u8).collect();
    candidates.sort_by_key(|voice| ((i16::from(*voice) - i16::from(preferred)).abs(), *voice));
    candidates
        .into_iter()
        .find(|voice| !occupied.contains(voice))
        .unwrap_or(preferred)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_without_v2_use_the_four_slots() {
        assert_eq!(finale_voice(0, false, false), 0);
        assert_eq!(finale_voice(1, false, false), 1);
        assert_eq!(finale_voice(2, false, false), 2);
        assert_eq!(finale_voice(3, false, false), 3);
    }

    #[test]
    fn v2_of_layer_1_takes_the_second_slot() {
        assert_eq!(finale_voice(0, false, true), 0);
        assert_eq!(finale_voice(0, true, true), 1);
        assert_eq!(finale_voice(1, false, true), 2);
        assert_eq!(finale_voice(1, true, true), 3);
    }

    #[test]
    fn occupied_preferred_voice_falls_back_to_the_nearest_free_one() {
        let occupied = std::collections::BTreeSet::from([0, 3]);
        assert_eq!(allocate_voice(0, &occupied), 1);
        assert_eq!(allocate_voice(3, &occupied), 2);
        let full = std::collections::BTreeSet::from([0, 1, 2, 3]);
        assert_eq!(allocate_voice(3, &full), 3);
    }
}
