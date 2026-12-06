// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. Les clefs et les armures indépendantes par portée
// suivent les modèles documentés par musxdom (MIT, Copyright (C) Robert
// Patterson, <https://rpatters1.github.io/musxdom>) et l'export de denigma
// (MIT, Copyright (C) 2024 Robert Patterson,
// <https://github.com/rpatters1/denigma>), réécrits en Rust en 2026.
//
// Preuves :
// - musxdom `src/musx/dom/Options.h:285-311` : `ClefDef` porte `clefChar`,
//   `clefYDisp`, `adjust`, et `calcInfo` classe le clef par son glyphe ;
// - musx2mxl 0.2.9 `musx2mxl/helper.py:73-99` :
//   `ENGRAVER_CHAR_MAP_CLEFS` associe `clefChar` au signe et à l'octave, et
//   `translate_clef_sign` de `musx2mxl/converter.py:579-593` fixe la ligne
//   depuis `clefYDisp` ;
// - musxdom `src/musx/dom/Details.h:1279-1282,1306-1308` : un `<floats>`
//   porte `hasKey` et un `keySig` indépendant pour `(staff, measure)` ;
// - musx2mxl `musx2mxl/helper.py:276-298` : `calculate_mode_and_key_fifths`
//   ajoute l'ajustement de transposition de la portée et ramène le résultat
//   dans `−7..=7`.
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

//! Clefs et armures propres à chaque portée.

use std::collections::BTreeMap;

use scoretk_core::model::{ClefType, StaffId};
use scoretk_xml_common::Element;

use crate::document::Document;
use crate::tables::{clef_from_def, fifths_from_key};

/// Valeur signée d'un champ Finale codé sur 16 bits.
fn signed_byte(value: i64) -> i8 {
    if value > i16::MAX as i64 && value <= u16::MAX as i64 {
        (value - 0x1_0000) as i8
    } else {
        value as i8
    }
}

/// Clef déduite d'un `clefDef` : le glyphe donne le signe, `clefYDisp` la ligne.
pub fn clef_from_definition(definition: &Element) -> Option<ClefType> {
    let y = definition.child_int("clefYDisp").unwrap_or(0);
    let adjust = definition.child_int("adjust").unwrap_or(0);
    let line = 5 + y.div_euclid(2);
    let Some(character) = definition.child_int("clefChar") else {
        return clef_from_def(y, adjust);
    };
    let clef = match character {
        139 | 214 | 57449 => ClefType::Perc,
        86 | 57426 | 57429 => ClefType::G8Vb,
        160 | 57427 => ClefType::G8Va,
        57425 => ClefType::G15Mb,
        57428 => ClefType::G15Ma,
        116 | 57444 => ClefType::F8Vb,
        230 | 57445 => ClefType::F8Va,
        57443 => ClefType::F15Mb,
        57446 => ClefType::F15Ma,
        63 | 57442 | 57447 | 57448 => ClefType::F,
        38 | 57424 | 57430..=57435 => {
            if line == 1 {
                ClefType::G1
            } else {
                ClefType::G
            }
        }
        66 | 57436..=57441 => match line {
            1 => ClefType::C1,
            2 => ClefType::C2,
            4 => ClefType::C4,
            5 => ClefType::C5,
            _ => ClefType::C3,
        },
        _ => return clef_from_def(y, adjust),
    };
    Some(clef)
}

/// Ajustement de transposition d'une portée (`staffSpec/transposition/keysig/adjust`).
fn transposition_adjust(staff_spec: Option<&Element>) -> i8 {
    staff_spec
        .and_then(|spec| spec.child("transposition"))
        .and_then(|transposition| transposition.child("keysig"))
        .and_then(|keysig| keysig.child_int("adjust"))
        .map(signed_byte)
        .unwrap_or(0)
}

/// Dernière armure globale déclarée avant une mesure.
fn global_key(specs: &BTreeMap<i64, &Element>, measure: i64) -> i8 {
    let mut key = 0;
    for number in 1..=measure {
        if let Some(value) = specs
            .get(&number)
            .and_then(|spec| spec.child("keySig"))
            .and_then(|signature| signature.child_int("key"))
        {
            key = fifths_from_key(value);
        }
    }
    key
}

/// Ramène un nombre de quintes dans `−7..=7` (musx2mxl, `helper.py`).
fn wrap_fifths(value: i16) -> i8 {
    let mut value = value;
    while value > 7 {
        value -= 12;
    }
    while value < -7 {
        value += 12;
    }
    value as i8
}

/// Armures effectives, indexées par `(portée Finale, numéro de mesure)`.
pub fn staff_keys(
    document: &Document,
    specs: &BTreeMap<i64, &Element>,
    staff_specs: &BTreeMap<i64, &Element>,
    parts: &BTreeMap<i64, StaffId>,
    count: i64,
) -> BTreeMap<(i64, i64), i8> {
    let mut floating: BTreeMap<(i64, i64), i64> = BTreeMap::new();
    for element in document.elements("details", "floats") {
        if element.children_named("hasKey").next().is_none() {
            continue;
        }
        let (Some(staff), Some(measure), Some(key)) = (
            element.attribute("cmper1").and_then(|v| v.parse().ok()),
            element.attribute("cmper2").and_then(|v| v.parse().ok()),
            element
                .child("keySig")
                .and_then(|signature| signature.child_int("key")),
        ) else {
            continue;
        };
        floating.insert((staff, measure), key);
    }
    let mut result = BTreeMap::new();
    for &finale_staff in parts.keys() {
        let adjust = i16::from(transposition_adjust(
            staff_specs.get(&finale_staff).copied(),
        ));
        for measure in 1..=count {
            let base = floating
                .get(&(finale_staff, measure))
                .copied()
                .map(fifths_from_key)
                .unwrap_or_else(|| global_key(specs, measure));
            result.insert(
                (finale_staff, measure),
                wrap_fifths(i16::from(base) + adjust),
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percussion_glyph_is_recognized_at_any_position() {
        let root = scoretk_xml_common::parse(
            br#"<clefDef><clefYDisp>0</clefYDisp><adjust>-4</adjust><clefChar>139</clefChar></clefDef>"#,
        )
        .unwrap();
        assert_eq!(clef_from_definition(&root), Some(ClefType::Perc));
    }

    #[test]
    fn fifths_are_wrapped_after_transposition() {
        assert_eq!(wrap_fifths(9), -3);
        assert_eq!(wrap_fifths(-9), 3);
        assert_eq!(signed_byte(65534), -2);
    }
}
