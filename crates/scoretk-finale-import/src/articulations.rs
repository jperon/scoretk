// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. La table des caractères d'articulation suit
// musxdom (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et musx2mxl 0.2.9 (MIT,
// <https://pypi.org/project/musx2mxl/>), réécrits en Rust en 2026.
//
// Preuves :
// - musxdom `src/musx/dom/Details.h:106-119` : `ArticulationAssign` est une
//   `EntryDetailsBase` et référence `others::ArticulationDef` par `articDef` ;
// - musxdom `src/musx/dom/Others.h:276,291` : `charMain`/`charAlt` de
//   `ArticulationDef` sont les caractères UTF-32 des symboles principal et
//   alternatif ;
// - musx2mxl `musx2mxl/helper.py:32-50` : `ENGRAVER_CHAR_MAP_ARTICUALTIONS`
//   associe ces caractères aux noms MusicXML ;
// - musx2mxl `musx2mxl/converter.py:789-800,1107-1115` : `articAssign` →
//   `articDef` → `<articulations>` de la note.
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

//! Articulations attachées aux accords Finale.

use std::collections::BTreeMap;

use scoretk_core::model::{Articulation, ArticulationType};
use scoretk_xml_common::Element;

use crate::document::Document;

/// Convertit un code Finale (éventuellement encodé sur 16 bits non signés)
/// en entier signé : les valeurs négatives de la table de musx2mxl peuvent
/// apparaître soit directement, soit sous forme 16-bit (65535 = −1).
fn signed_char(value: i64) -> i32 {
    if value > i16::MAX as i64 && value <= u16::MAX as i64 {
        (value - 0x1_0000) as i32
    } else {
        value as i32
    }
}

/// Type d'articulation pour un `charMain` Finale.
pub fn articulation_type(char_main: i64) -> ArticulationType {
    use ArticulationType as T;
    match signed_char(char_main) {
        62 => T::Accent,
        94 => T::Marcato,
        118 => T::Marcato,
        46 => T::Staccato,
        95 => T::Tenuto,
        248 => T::Portato,
        224 => T::Staccatissimo,
        -1 => T::Spiccato,
        -2 => T::Other("scoop".to_owned()),
        103 => T::Other("plop".to_owned()),
        -5 => T::Other("doit".to_owned()),
        -4 => T::Other("falloff".to_owned()),
        44 => T::BreathMark,
        34 => T::Caesura,
        -8 => T::Stress,
        -9 => T::Unstress,
        -10 => T::SoftAccent,
        other => T::Other(format!("artic-{other}")),
    }
}

/// Vrai quand le caractère place une articulation forte au-dessus.
fn up(char_main: i64) -> bool {
    signed_char(char_main) != 118
}

/// Lit les `details/articAssign` d'une entrée.
pub fn read_articulations(
    document: &Document,
    entnum: i64,
    definitions: &BTreeMap<i64, &Element>,
) -> Vec<Articulation> {
    let mut result = Vec::new();
    for assignment in document
        .elements("details", "articAssign")
        .into_iter()
        .filter(|element| element.attribute("entnum") == Some(entnum.to_string().as_str()))
    {
        let Some(definition_id) = assignment.child_int("articDef") else {
            continue;
        };
        let Some(definition) = definitions.get(&definition_id) else {
            continue;
        };
        let Some(char_main) = definition.child_int("charMain") else {
            continue;
        };
        let mut articulation = Articulation::new(articulation_type(char_main));
        articulation.up = up(char_main);
        result.push(articulation);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_encoding_of_negative_characters() {
        assert_eq!(signed_char(65535), -1);
        assert_eq!(articulation_type(65535), ArticulationType::Spiccato);
    }

    #[test]
    fn strong_accent_direction() {
        assert!(up(94));
        assert!(!up(118));
    }
}
