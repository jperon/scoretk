// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `scm/chord-entry.scm`, `scm/chord-ignatzek-names.scm`,
// `scm/chord-name.scm`, `scm/scheme-engravers.scm`, `ly/engraver-init.ly` et
// `ly/property-init.ly` de LilyPond 2.26.0, Copyright (C) 1998--2026
// Han-Wen Nienhuys et al., GPL-3.0-or-later ; modifié (réécrit en Rust)
// en 2026.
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

//! Nomenclature des symboles d'accord d'un contexte `ChordNames`.
//!
//! LilyPond grave les noms avec `Chord_name_engraver`
//! (`scm/scheme-engravers.scm`), dont le texte vient de
//! `chordNameFunction = #ignatzek-chord-names` (`ly/engraver-init.ly:943`).
//! La racine passe par `chordRootNamer`, posé à `chord-name:markup 'english`
//! par `\englishChords` (`ly/property-init.ly:285-291`) : elle est donc
//! **capitalisée** (`conditional-string-capitalize`, `scm/chord-name.scm:166`)
//! et écrite en anglais, même quand la source utilise une autre langue.
//! Le modificateur mineur vaut `"m"` (`minorChordModifier`,
//! `ly/engraver-init.ly:945`, table `default-chord-modifier-list` de
//! `scm/chord-entry.scm:251-257`) : `a:m` donne `Am`, `c:7` donne `C7`.

use scoretk_core::model::Harmony;

use crate::pitch::{tpc_of, Language};

/// Symbole d'accord pour le modèle, à partir d'un nom écrit en `\chordmode`.
///
/// `None` si la fondamentale ou la basse n'est pas un nom de note connu dans
/// la langue courante : le contexte `ChordNames` ne produit alors aucun
/// symbole, comme un nom d'accord inconnu ne produit pas de `ChordName` chez
/// LilyPond.
pub(crate) fn harmony(language: Language, lily_name: &str) -> Option<Harmony> {
    let (head, bass) = lily_name
        .split_once('/')
        .map_or((lily_name, None), |(head, bass)| (head, Some(bass)));
    // `/+d` est une basse explicite (`scm/chord-entry.scm:46-53`) : le `+`
    // n'est pas une altération du nom.
    let bass = bass.map(|name| name.strip_prefix('+').unwrap_or(name));
    let (root, quality) = head
        .split_once(':')
        .map_or((head, ""), |(root, q)| (root, q));

    let (step, alter) = language.parse(root)?;
    let root_tpc = tpc_of(step, alter);
    let root_name = english_name(step, alter);
    let (suffix, display_suffix) = suffix(quality);
    let mut text = format!("{root_name}{display_suffix}");
    let mut bass_tpc = None;
    if let Some(bass) = bass {
        let (bass_step, bass_alter) = language.parse(bass)?;
        bass_tpc = Some(tpc_of(bass_step, bass_alter));
        // `chordNoteNamer` reçoit `lowercase? = #f` (`scm/chord-name.scm:150`)
        // et `slashChordSeparator` vaut `"/"` (`ly/engraver-init.ly:948`).
        text.push('/');
        text.push_str(&english_name(bass_step, bass_alter));
    }

    let mut harmony = Harmony::new(text);
    harmony.name = suffix;
    harmony.root_tpc = root_tpc;
    harmony.bass_tpc = bass_tpc;
    Some(harmony)
}

/// Nom anglais capitalisé d'une hauteur (`chord-name:markup 'english`).
fn english_name(step: u8, alter: i8) -> String {
    const STEPS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
    let mut name = STEPS
        .get(usize::from(step))
        .copied()
        .unwrap_or("C")
        .to_owned();
    match alter {
        1 => name.push('#'),
        -1 => name.push('b'),
        alter if alter > 1 => name.push_str(&"#".repeat(usize::try_from(alter).unwrap_or(1))),
        alter if alter < -1 => name.push_str(&"b".repeat(usize::try_from(-alter).unwrap_or(1))),
        _ => {}
    }
    name
}

/// Suffixe du nom (`<name>` MusicXML) et texte gravé par LilyPond.
///
/// `minor-modifier` et `maj7-modifier` de `scm/chord-entry.scm:229-252` :
/// `m`/`min` rend la tierce mineure et s'écrit avec `minorChordModifier`,
/// `maj` rend la septième majeure. Les chiffres sont les degrés ajoutés
/// (`ignatzek-format-chord-name`, `scm/chord-ignatzek-names.scm:99-144`).
fn suffix(quality: &str) -> (String, String) {
    let bytes = quality.as_bytes();
    let mut index = 0;
    let mut minor = false;
    let mut major = false;
    let mut word = String::new();
    let mut degrees = String::new();
    while index < bytes.len() {
        let tail = &quality[index..];
        let next_alphabetic = tail.chars().nth(1).is_some_and(char::is_alphabetic);
        if tail.starts_with("min") {
            minor = true;
            index += 3;
        } else if tail.starts_with("maj") {
            major = true;
            index += 3;
        } else if tail.starts_with('m') && !next_alphabetic {
            // Un `m` au milieu d'un mot (`dim7`) n'est pas un modificateur
            // (`strip_minor_modifier`, `modes.rs:394-439`).
            minor = true;
            index += 1;
        } else if bytes[index].is_ascii_alphabetic() {
            while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                word.push(bytes[index] as char);
                index += 1;
            }
        } else if bytes[index].is_ascii_digit() || bytes[index] == b'.' {
            degrees.push(bytes[index] as char);
            index += 1;
        } else {
            // `-`/`+` après un degré : `b`/`#` dans la nomenclature usuelle.
            if !degrees.is_empty() && !degrees.ends_with('.') {
                match bytes[index] {
                    b'-' => degrees.push('b'),
                    b'+' => degrees.push('#'),
                    _ => {}
                }
            }
            index += 1;
        }
    }
    let mut name = String::new();
    if minor {
        name.push('m');
    }
    if major {
        name.push_str("maj");
    }
    name.push_str(&word);
    name.push_str(&degrees);
    // `c:maj` est un accord majeur sans septième écrite : LilyPond n'affiche
    // aucun suffixe (`maj7-modifier` porte uniquement sur le degré 7).
    if name == "maj" {
        name.clear();
    }
    (name.clone(), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_par_defaut() {
        for (name, text, suffix) in [
            ("a:m", "Am", "m"),
            ("a:min", "Am", "m"),
            ("c", "C", ""),
            ("c:7", "C7", "7"),
            ("c:m7", "Cm7", "m7"),
            ("c:maj7", "Cmaj7", "maj7"),
            ("c:dim7", "Cdim7", "dim7"),
            ("bes:m", "Bbm", "m"),
        ] {
            let h = harmony(Language::Nederlands, name).expect(name);
            assert_eq!(h.text, text, "{name}");
            assert_eq!(h.name, suffix, "{name}");
        }
    }

    #[test]
    fn basse_et_langue() {
        let h = harmony(Language::Nederlands, "c/g").expect("c/g");
        assert_eq!(h.text, "C/G");
        assert!(h.bass_tpc.is_some());
        let h = harmony(Language::Francais, "la:m").expect("la:m");
        assert_eq!(h.text, "Am");
    }
}
