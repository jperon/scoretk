// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : tables et conversions CapXML communes aux deux
// sens, d'après `CapXML-5.4.0.xsd` (Copyright © 2004-2025 Hartmut Ring,
// Bernd Jungmann, Christian Schauss, déposé par capella-software AG) et
// `src/importexport/capella/internal/capxml.cpp` de MuseScore Studio 4.7.4,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! Vocabulaire CapXML partagé par la lecture et l'écriture.
//!
//! Les citations `CapXML-5.4.0.xsd:§` désignent le schéma publié par
//! capella-software AG ; les citations `capxml.cpp:` désignent le port de
//! MuseScore Studio 4.7.4.

pub use scoretk_core::model::Layers;

use scoretk_core::model::{tpc, ArticulationType, ClefType, DurationType};

/// Erreur commune aux deux directions CapXML.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Archive ZIP illisible ou sans `score.xml`.
    #[error("archive CapX invalide : {0}")]
    Zip(String),
    /// Document XML mal formé.
    #[error("CapXML invalide : {0}")]
    Xml(String),
    /// Valeur CapXML non conforme au schéma.
    #[error("CapXML non pris en charge : {0}")]
    Invalid(String),
    /// Encodage ou version non pris en charge.
    #[error("CapXML non pris en charge : {0}")]
    Unsupported(String),
}

/// Résultat des opérations CapXML.
pub type Result<T> = std::result::Result<T, Error>;

/// Espace de noms CapXML 2.0, utilisé en écriture.
pub const NS_2_0: &str = "http://www.capella.de/CapXML/2.0";
/// Espace de noms CapXML 5.4, reconnu en lecture.
pub const NS_5_4: &str = "http://www.capella.de/CapXML/5.4";
/// Entrée unique de l'archive, comme dans `importCapXml` (`capxml.cpp:1414`).
pub const SCORE_ENTRY: &str = "score.xml";

/// `pitchStr2Char` (`capxml.cpp:437-459`) : dans un `.capx`, la hauteur est
/// absolue avec **C5 = do central = 60**. La table `C.D.EF.G.A.B` donne
/// l'index diatonique, auquel on ajoute `12 * octave`.
pub fn pitch_str_to_midi(pitch: &str) -> Option<u8> {
    let bytes = pitch.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_uppercase() || !bytes[1].is_ascii_digit() {
        return None;
    }
    let steps = b"C.D.EF.G.A.B";
    let index = steps.iter().position(|step| *step == bytes[0])?;
    let value = index + 12 * usize::from(bytes[1] - b'0');
    u8::try_from(value).ok().filter(|value| *value <= 127)
}

/// Écriture inverse de [`pitch_str_to_midi`] : le do central (MIDI 60) est C5.
pub fn midi_to_pitch_str(pitch: u8) -> String {
    const STEPS: [char; 12] = ['C', 'C', 'D', 'D', 'E', 'F', 'F', 'G', 'G', 'A', 'A', 'B'];
    let class = usize::from(pitch) % 12;
    format!("{}{}", STEPS[class], pitch / 12)
}

/// `Tpc` d'une lettre et d'une altération, comme `step2tpc`
/// (`engraving/dom/pitchspelling.h`) ; `C, D, E, F, G, A, B` = 14, 16, 18,
/// 13, 15, 17, 19.
pub fn step_alter_to_tpc(step: u8, alter: i32) -> i8 {
    const BASE: [i8; 7] = [14, 16, 18, 13, 15, 17, 19];
    let index = usize::from(step).min(6);
    let value = i32::from(BASE[index]) + 7 * alter;
    i8::try_from(value).unwrap_or(tpc::INVALID)
}

/// Numéro de degré `C=0 … B=6`, ou `None`.
pub fn step_index(step: char) -> Option<u8> {
    "CDEFGAB".find(step).map(|index| index as u8)
}

/// Dénominateur **non réduit** d'un n-olet CapXML, avant `prolong`
/// (`TupletFractionCap`, `capella.cpp:382-405`) : plus grande puissance de deux
/// strictement inférieure à `count`, ou trois fois cette puissance si
/// `tripartite`.
pub const fn tuplet_normal_denominator(count: u32, tripartite: bool) -> u32 {
    let factor = if tripartite { 3 } else { 1 };
    let mut power = 1u32;
    while power.saturating_mul(2).saturating_mul(factor) < count {
        power *= 2;
    }
    power * factor
}

/// Retrouve `tripartite` et `prolong` depuis les nombres affichés du n-olet
/// (`actualNotes` / `normalNotes`), qui gardent le dénominateur non réduit.
pub fn tuplet_flags_from_numbers(actual: i64, normal: i64) -> (bool, bool) {
    let count = actual.clamp(2, 15) as u32;
    let tripartite = normal > 0 && normal % 3 == 0 && {
        let quotient = normal / 3;
        quotient > 0 && quotient & (quotient - 1) == 0
    };
    let base = i64::from(tuplet_normal_denominator(count, tripartite));
    (tripartite, normal == base * 2)
}

/// `qstring2timestep` (`capxml.cpp:80-111`) : `base` est une fraction de ronde.
pub fn base_to_duration(base: &str) -> Option<DurationType> {
    match base {
        "2/1" => Some(DurationType::Breve),
        "1/1" => Some(DurationType::Whole),
        "1/2" => Some(DurationType::Half),
        "1/4" => Some(DurationType::Quarter),
        "1/8" => Some(DurationType::Eighth),
        "1/16" => Some(DurationType::Sixteenth),
        "1/32" => Some(DurationType::ThirtySecond),
        "1/64" => Some(DurationType::SixtyFourth),
        "1/128" => Some(DurationType::OneHundredTwentyEighth),
        _ => None,
    }
}

/// Fraction écrite dans `@base` pour une figure.
pub fn duration_to_base(kind: DurationType) -> Option<&'static str> {
    match kind {
        DurationType::Breve => Some("2/1"),
        DurationType::Whole => Some("1/1"),
        DurationType::Half => Some("1/2"),
        DurationType::Quarter => Some("1/4"),
        DurationType::Eighth => Some("1/8"),
        DurationType::Sixteenth => Some("1/16"),
        DurationType::ThirtySecond => Some("1/32"),
        DurationType::SixtyFourth => Some("1/64"),
        DurationType::OneHundredTwentyEighth => Some("1/128"),
        _ => None,
    }
}

/// `CapClef::readCapx` (`capxml.cpp:233-256`) : seuls trois noms sont
/// reconnaissus par MuseScore ; les autres retombent sur la clef de sol.
pub fn clef_name_to_type(name: &str) -> ClefType {
    match name {
        "G2-" => ClefType::G8Vb,
        "treble" | "G2" => ClefType::G,
        "bass" | "F4" => ClefType::F,
        _ => ClefType::G,
    }
}

/// Nom CapXML d'une clef, pour l'écriture.
pub fn clef_type_to_name(clef: ClefType) -> &'static str {
    match clef {
        ClefType::G8Vb => "G2-",
        ClefType::F | ClefType::F8Vb | ClefType::F15Mb => "bass",
        _ => "treble",
    }
}

/// `qstring2timesig` (`capxml.cpp:274-325`) : `C` = 4/4, `allaBreve` = 2/2,
/// `longAllaBreve` = 4/2, `infinite` non pris en charge (4/4 par défaut).
pub fn parse_time(text: &str) -> (i32, i32, bool) {
    match text {
        "C" => (4, 4, false),
        "allaBreve" => (2, 2, true),
        "longAllaBreve" => (4, 2, true),
        "infinite" | "" => (4, 4, false),
        _ => {
            if let Some((numerator, denominator)) = text.split_once('/') {
                if let (Ok(numerator), Ok(denominator)) =
                    (numerator.parse::<i32>(), denominator.parse::<i32>())
                {
                    if numerator > 0
                        && denominator > 0
                        && denominator & (denominator - 1) == 0
                        && denominator <= 128
                    {
                        return (numerator, denominator, false);
                    }
                }
            }
            (4, 4, false)
        }
    }
}

/// Représentation CapXML d'une indication de mesure.
pub fn format_time(numerator: i32, denominator: i32, alla_breve: bool) -> String {
    if alla_breve {
        if numerator == 4 {
            "longAllaBreve".to_owned()
        } else {
            "allaBreve".to_owned()
        }
    } else {
        format!("{numerator}/{denominator}")
    }
}

/// `readCapxArticulation` (`capxml.cpp:360-383`) : les huit types du schéma.
pub fn articulation_code(text: &str) -> u8 {
    match text {
        "staccato" => 1,
        "tenuto" => 2,
        "staccato tenuto" => 3,
        "staccatissimo" => 4,
        "normalAccent" => 5,
        "strongAccent" => 6,
        "weakBeat" => 7,
        "strongBeat" => 8,
        _ => 0,
    }
}

/// `readCapxArticulation` → type d'articulation du modèle. Les huit codes sont
/// représentés : la nuance métrique `weakBeat` devient `SoftAccent` et
/// `strongBeat` devient `Stress`, comme dans les tables `ArticulationType`.
pub const fn articulation_code_to_type(code: u8) -> Option<ArticulationType> {
    match code {
        1 => Some(ArticulationType::Staccato),
        2 => Some(ArticulationType::Tenuto),
        3 => Some(ArticulationType::Portato),
        4 => Some(ArticulationType::Staccatissimo),
        5 => Some(ArticulationType::Accent),
        6 => Some(ArticulationType::Marcato),
        7 => Some(ArticulationType::SoftAccent),
        8 => Some(ArticulationType::Stress),
        _ => None,
    }
}

/// Type du modèle → code CapXML, pour l'écriture inverse.
pub fn articulation_type_to_code(kind: &ArticulationType) -> Option<u8> {
    match kind {
        ArticulationType::Staccato => Some(1),
        ArticulationType::Tenuto => Some(2),
        ArticulationType::Portato => Some(3),
        ArticulationType::Staccatissimo => Some(4),
        ArticulationType::Accent => Some(5),
        ArticulationType::Marcato => Some(6),
        ArticulationType::SoftAccent => Some(7),
        ArticulationType::Stress => Some(8),
        _ => None,
    }
}

pub fn articulation_name(code: u8) -> Option<&'static str> {
    match code {
        1 => Some("staccato"),
        2 => Some("tenuto"),
        3 => Some("staccato tenuto"),
        4 => Some("staccatissimo"),
        5 => Some("normalAccent"),
        6 => Some("strongAccent"),
        7 => Some("weakBeat"),
        8 => Some("strongBeat"),
        _ => None,
    }
}

/// `CapExplicitBarline::readCapx` (`capxml.cpp:198-227`), en sens inverse.
pub fn barline_type(text: &str) -> &'static str {
    match text {
        "double" => "double",
        "end" => "end",
        "repEnd" => "repEnd",
        "repBegin" => "repBegin",
        "repEndBegin" => "repEndBegin",
        "dashed" => "dashed",
        _ => "single",
    }
}

/// Caractère de la police `capella3` pour une nuance (`format-ref/capella.md` §7).
pub fn dynamic_glyph(text: &str) -> Option<char> {
    match text {
        "ppp" => Some('r'),
        "pp" => Some('q'),
        "p" => Some('p'),
        "sf" => Some('s'),
        "f" => Some('f'),
        "ff" => Some('g'),
        "fff" => Some('h'),
        "mp" => Some('i'),
        "mf" => Some('j'),
        "sfz" => Some('z'),
        "fz" => Some('{'),
        "fp" => Some('|'),
        _ => None,
    }
}

/// Nuance portée par un glyphe `capella3`, ou `None`.
pub fn glyph_dynamic(glyph: char) -> Option<&'static str> {
    match glyph {
        'r' => Some("ppp"),
        'q' => Some("pp"),
        'p' => Some("p"),
        's' => Some("sf"),
        'f' => Some("f"),
        'g' => Some("ff"),
        'h' => Some("fff"),
        'i' => Some("mp"),
        'j' => Some("mf"),
        'z' => Some("sfz"),
        '{' => Some("fz"),
        '|' => Some("fp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capx_pitch_uses_c5_as_middle_c() {
        assert_eq!(pitch_str_to_midi("C5"), Some(60));
        assert_eq!(pitch_str_to_midi("A4"), Some(57));
        assert_eq!(midi_to_pitch_str(60), "C5");
        assert_eq!(pitch_str_to_midi("H5"), None);
    }

    #[test]
    fn time_signatures_follow_qstring2timesig() {
        assert_eq!(parse_time("C"), (4, 4, false));
        assert_eq!(parse_time("allaBreve"), (2, 2, true));
        assert_eq!(parse_time("longAllaBreve"), (4, 2, true));
        assert_eq!(parse_time("12/8"), (12, 8, false));
        assert_eq!(parse_time("infinite"), (4, 4, false));
    }
}
