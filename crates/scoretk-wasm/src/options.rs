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

//! Lecture des options JavaScript (`ConvertOptions`) vers une forme Rust.

use std::collections::BTreeMap;

use wasm_bindgen::{JsCast, JsValue};

/// Options lues depuis l'objet `ConvertOptions` (propriétés absentes, nulles ou
/// vides ignorées).
pub(crate) struct ApiOptions {
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
    pub(crate) encoding_date: Option<String>,
    pub(crate) software: Option<String>,
    pub(crate) concert_pitch: Option<bool>,
    pub(crate) expand_repeats: Option<bool>,
    /// Vue moderne du chant grégorien (clé de sol, 5 lignes).
    pub(crate) gabc_modern_clef: Option<bool>,
    /// Porteurs SMuFL des neumes grégoriens dans le MusicXML.
    pub(crate) gabc_neume_smufl: Option<bool>,
    /// Porteurs XSD 4.0 du MusicXML au-delà de l'exporteur 4.7.4.
    pub(crate) xml_full_support: Option<bool>,
    /// Préservation des valeurs du modèle dans l'export MusicXML.
    pub(crate) xml_lossless_round_trip: Option<bool>,
    pub(crate) midi_exact_ticks: Option<bool>,
    pub(crate) midi_text: Option<bool>,
    /// Porteurs SMF standard (aucun préfixe privé), lecture et écriture.
    pub(crate) midi_full_support: Option<bool>,
    /// LilyPond : index du `\score` à lire, ou `None` pour la recommandation.
    pub(crate) ly_score: Option<usize>,
    /// Fichiers d'un dossier, indexés par leur chemin relatif à sa racine.
    /// Utilisés uniquement pour résoudre les `\include` LilyPond.
    pub(crate) includes: Option<BTreeMap<String, Vec<u8>>>,
}

impl ApiOptions {
    pub(crate) fn from_js(options: Option<&super::api::ConvertOptions>) -> Self {
        let value: JsValue = match options {
            Some(options) => {
                <super::api::ConvertOptions as AsRef<JsValue>>::as_ref(options).clone()
            }
            None => JsValue::UNDEFINED,
        };
        Self::from_value(&value)
    }

    /// Same reading from a raw JavaScript object, shared with `engrave`.
    pub(crate) fn from_value(value: &JsValue) -> Self {
        Self {
            from: string(value, "from"),
            to: string(value, "to"),
            encoding_date: string(value, "encodingDate"),
            software: string(value, "software"),
            concert_pitch: boolean(value, "concertPitch"),
            expand_repeats: boolean(value, "expandRepeats"),
            gabc_modern_clef: boolean(value, "gabcModernClef"),
            gabc_neume_smufl: boolean(value, "gabcNeumeSmufl"),
            xml_full_support: boolean(value, "xmlFullSupport"),
            xml_lossless_round_trip: boolean(value, "xmlLosslessRoundTrip"),
            midi_exact_ticks: boolean(value, "midiExactTicks"),
            midi_text: boolean(value, "midiText"),
            midi_full_support: boolean(value, "midiFullSupport"),
            ly_score: usize_value(value, "lyScore"),
            includes: includes(value),
        }
    }
}

/// Lit `includes` comme une table chemin relatif → octets.
///
/// Seules les valeurs `Uint8Array` sont retenues : les autres entrées sont
/// ignorées, comme le sont les `\include` introuvables côté lecteur.
fn includes(value: &JsValue) -> Option<BTreeMap<String, Vec<u8>>> {
    let object = property(value, "includes")?
        .dyn_into::<js_sys::Object>()
        .ok()?;
    let mut files = BTreeMap::new();
    for key in js_sys::Object::keys(&object).iter() {
        let Some(path) = key.as_string() else {
            continue;
        };
        if let Ok(bytes) = js_sys::Reflect::get(&object, &key) {
            if let Ok(bytes) = bytes.dyn_into::<js_sys::Uint8Array>() {
                files.insert(path, bytes.to_vec());
            }
        }
    }
    Some(files)
}

pub(crate) fn property(value: &JsValue, name: &str) -> Option<JsValue> {
    let property = js_sys::Reflect::get(value, &JsValue::from_str(name)).ok()?;
    (!property.is_undefined() && !property.is_null()).then_some(property)
}

pub(crate) fn string(value: &JsValue, name: &str) -> Option<String> {
    let text = property(value, name)?.as_string()?;
    (!text.is_empty()).then_some(text)
}

pub(crate) fn boolean(value: &JsValue, name: &str) -> Option<bool> {
    property(value, name)?.as_bool()
}

/// Lit un entier non négatif (`lyScore`). Les nombres nuls, négatifs,
/// non entiers ou trop grands sont ignorés, comme les autres options
/// invalides : la lecture suit alors la recommandation.
pub(crate) fn usize_value(value: &JsValue, name: &str) -> Option<usize> {
    let number = property(value, name)?.as_f64()?;
    (number.is_finite() && number >= 0.0 && number.fract() == 0.0 && number <= usize::MAX as f64)
        .then_some(number as usize)
}

/// Lit un tableau d'indices entiers non négatifs (`excludeParts`). Les entrées
/// invalides sont ignorées, comme le sont les clés inconnues de `partSizes`.
#[cfg(feature = "engrave")]
pub(crate) fn usize_array(value: &JsValue, name: &str) -> Option<Vec<usize>> {
    let array = property(value, name)?.dyn_into::<js_sys::Array>().ok()?;
    Some(
        array
            .iter()
            .filter_map(|entry| {
                let number = entry.as_f64()?;
                (number.is_finite() && number >= 0.0 && number <= usize::MAX as f64)
                    .then(|| number.round() as usize)
            })
            .collect(),
    )
}

/// Lit un nombre fini (`NaN` et les infinis sont ignorés).
#[cfg(feature = "engrave")]
pub(crate) fn number(value: &JsValue, name: &str) -> Option<f64> {
    let number = property(value, name)?.as_f64()?;
    number.is_finite().then_some(number)
}
