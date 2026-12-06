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
//! `layer * 2 + v1v2`, tronquée à la quatrième voix du pivot : au-delà, le
//! modèle ne peut pas représenter le huitième flux et le document est signalé
//! dans `docs/agents/finale.md`.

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
}
