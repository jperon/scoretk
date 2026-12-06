// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. Les tables de correspondance suivent le modèle
// documenté de musxdom (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et les énumérations du pivot MuseScore,
// réécrites en Rust en 2026.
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

//! Tables Finale → modèle pour les durées, clefs, armures, hauteurs et barres.

use scoretk_core::model::{
    tpc, AccidentalType, BarLineType, ClefType, Duration, DurationType, Fraction, Key,
};

/// Octaves d'une noire Finale (`Edu`), exprimées en ticks de la ronde du pivot.
pub const EDU_PER_QUARTER: i64 = 1024;
/// Nombre de ticks de ronde par noire dans le pivot.
const QUARTER_TICKS: i64 = 4;

/// Types de figure Finale, du plus long au plus court, en EDU.
const NOTE_TYPES: &[(i64, DurationType)] = &[
    (4096, DurationType::Long),
    (2048, DurationType::Whole),
    (1024, DurationType::Quarter),
    (512, DurationType::Eighth),
    (256, DurationType::Sixteenth),
    (128, DurationType::ThirtySecond),
    (64, DurationType::SixtyFourth),
    (32, DurationType::OneHundredTwentyEighth),
    (16, DurationType::TwoHundredFiftySixth),
    (8, DurationType::FiveHundredTwelfth),
    (4, DurationType::OneThousandTwentyFourth),
];

/// Convertit une durée Finale (`<dura>`) en figure et points.
///
/// Portage de `calcDurationInfoFromEdu` (musxdom, `dom/Entries.cpp`) : le bit
/// de poids fort donne la figure, les bits 1 à droite les points.
pub fn duration_from_edu(edu: i64) -> Option<Duration> {
    if !(1..0x10000).contains(&edu) {
        return None;
    }
    let mut msb = 1i64;
    while msb << 1 <= edu {
        msb <<= 1;
    }
    let kind = NOTE_TYPES.iter().find(|(value, _)| *value == msb)?.1;
    let mut dots = 0u8;
    let mut bit = msb >> 1;
    while bit > 0 && edu & bit != 0 {
        dots += 1;
        bit >>= 1;
    }
    Some(Duration::with_dots(kind, dots))
}

/// Durée réelle d'un événement, en ticks de ronde.
pub fn fraction_from_edu(edu: i64) -> Fraction {
    Fraction::new(edu, EDU_PER_QUARTER * QUARTER_TICKS)
}

/// Convertit l'armure Finale (`<key>`, octet signé) en nombre de quintes.
pub fn fifths_from_key(value: i64) -> i8 {
    (value as u8) as i8
}

/// Construit une armure du pivot à partir de la valeur Finale.
pub fn key_from_finale(value: i64) -> Key {
    Key::new(fifths_from_key(value))
}

/// Convertit une indication de mesure Finale (`beats`, `divbeat`) en
/// numérateur / dénominateur MusicXML.
pub fn time_signature(beats: i64, divbeat: i64) -> Option<(i32, i32)> {
    if beats < 1 || divbeat < 1 || EDU_PER_QUARTER % divbeat != 0 {
        return None;
    }
    Some((
        beats as i32,
        (EDU_PER_QUARTER * QUARTER_TICKS / divbeat) as i32,
    ))
}

/// Centre tonal d'une armure (musxdom, `KeySignature::calcTonalCenterIndex`).
fn tonal_center(fifths: i8) -> usize {
    const SHARPS: [usize; 8] = [0, 4, 1, 5, 2, 6, 3, 0];
    const FLATS: [usize; 8] = [0, 3, 6, 2, 5, 1, 4, 0];
    let index = if fifths >= 0 {
        fifths as usize % 8
    } else {
        (-(fifths as i16)) as usize % 8
    };
    if fifths >= 0 {
        SHARPS[index]
    } else {
        FLATS[index]
    }
}

/// Altération apportée par l'armure à une lettre (0 = C … 6 = B).
fn key_alteration(fifths: i8, step: usize) -> i8 {
    const SHARP_ORDER: [usize; 7] = [3, 0, 4, 1, 5, 2, 6];
    const FLAT_ORDER: [usize; 7] = [6, 2, 5, 1, 4, 0, 3];
    let count = if fifths >= 0 {
        fifths as usize
    } else {
        (-fifths as i16) as usize
    };
    let order = if fifths >= 0 { SHARP_ORDER } else { FLAT_ORDER };
    let sign = if fifths >= 0 { 1 } else { -1 };
    let mut alteration = 0;
    for &note in order.iter().take(count.min(7)) {
        if note == step {
            alteration += sign;
        }
    }
    alteration
}

/// Hauteur calculée depuis `harmLev`/`harmAlt` (musxdom,
/// `KeySignature::calcPitch`) : `(MIDI, tpc, step, alteration réelle)`.
pub fn pitch_from_finale(harm_lev: i64, harm_alt: i64, fifths: i8) -> Option<(u8, i8, usize, i8)> {
    const SEMITONES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    const NATURAL_TPC: [i8; 7] = [tpc::C, tpc::D, tpc::E, tpc::F, tpc::G, tpc::A, tpc::B];
    let adjusted = tonal_center(fifths) as i64 + harm_lev;
    let octave = adjusted.div_euclid(7) + 4;
    let step = adjusted.rem_euclid(7) as usize;
    let alteration = harm_alt as i8 + key_alteration(fifths, step);
    if !(0..=10).contains(&octave) || alteration.abs() > 3 {
        return None;
    }
    // Do4 (octave 4) = MIDI 60 : l'octave scientifique est décalée d'un.
    let pitch = (octave + 1) as i32 * 12 + SEMITONES[step] + i32::from(alteration);
    if !(0..=127).contains(&pitch) {
        return None;
    }
    let spelling = NATURAL_TPC[step] + 7 * alteration;
    let spelling = if (-8..=40).contains(&spelling) {
        spelling
    } else {
        tpc::INVALID
    };
    Some((pitch as u8, spelling, step, alteration))
}

/// Altération affichée d'une note Finale (`showAcci` + `harmAlt`).
pub fn accidental_from_finale(harm_alt: i64, show: bool) -> Option<AccidentalType> {
    if !show {
        return None;
    }
    Some(match harm_alt {
        -3 => AccidentalType::TripleFlat,
        -2 => AccidentalType::DoubleFlat,
        -1 => AccidentalType::Flat,
        1 => AccidentalType::Sharp,
        2 => AccidentalType::DoubleSharp,
        3 => AccidentalType::TripleSharp,
        _ => AccidentalType::Natural,
    })
}

/// Clef Finale déduite d'un `clefDef` (`clefYDisp` - `adjust`).
///
/// Portage simplifié de `ClefOptions::ClefDef::calcInfo` (musxdom,
/// `dom/Options.cpp`) pour les clés de sol, ut et fa usuelles.
pub fn clef_from_def(y_disp: i64, adjust: i64) -> Option<ClefType> {
    const LETTERS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
    let position = y_disp - adjust;
    let octave = position.div_euclid(7);
    let letter = LETTERS[position.rem_euclid(7) as usize];
    match (letter, octave) {
        ('G', _) => Some(ClefType::G),
        ('F', _) => Some(ClefType::F),
        ('C', _) => Some(ClefType::C3),
        ('B', _) => Some(ClefType::Perc),
        _ => None,
    }
}

/// Barre de mesure Finale (`<barline>` / `<leftBarline>`).
pub fn barline_from_finale(value: &str, at_start: bool) -> BarLineType {
    match value {
        "normal" | "default" | "invisible" | "none" | "" => BarLineType::Normal,
        "double" => BarLineType::Double,
        "startRepeat" | "repeatStart" => BarLineType::StartRepeat,
        "endRepeat" | "repeatEnd" => BarLineType::EndRepeat,
        "endStartRepeat" => BarLineType::EndStartRepeat,
        "final" => BarLineType::End,
        "dashed" => BarLineType::Broken,
        "tick" => BarLineType::Dotted,
        _ if at_start => BarLineType::Normal,
        _ => BarLineType::Normal,
    }
}

/// Retire les inserts Enigma (`^fontid(9)`, `^size(12)`, `^nfx(0)`, …) d'un
/// texte Finale, en conservant le texte visible.
pub fn plain_text(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(index) = rest.find('^') {
        result.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let Some(end) = after.find('(') else {
            result.push('^');
            rest = after;
            continue;
        };
        let close = after[end + 1..].find(')').map(|pos| end + 1 + pos);
        if let Some(close) = close {
            rest = &after[close + 1..];
        } else {
            result.push('^');
            rest = after;
        }
    }
    result.push_str(rest);
    result.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_dots() {
        assert_eq!(
            duration_from_edu(1024).map(|d| (d.kind, d.dots)),
            Some((DurationType::Quarter, 0))
        );
        assert_eq!(
            duration_from_edu(1536).map(|d| (d.kind, d.dots)),
            Some((DurationType::Quarter, 1))
        );
        assert_eq!(
            duration_from_edu(1792).map(|d| (d.kind, d.dots)),
            Some((DurationType::Quarter, 2))
        );
        assert_eq!(
            duration_from_edu(2048).map(|d| (d.kind, d.dots)),
            Some((DurationType::Whole, 0))
        );
        assert_eq!(duration_from_edu(0), None);
    }

    #[test]
    fn signed_key_and_time() {
        assert_eq!(fifths_from_key(255), -1);
        assert_eq!(fifths_from_key(256), 0);
        assert_eq!(fifths_from_key(2), 2);
        assert_eq!(time_signature(4, 1024), Some((4, 4)));
        assert_eq!(time_signature(12, 512), Some((12, 8)));
    }

    #[test]
    fn pitch_f_and_g_major() {
        // harmLev 0 = tonique dans l'octave de do4 : F4 en fa majeur.
        assert_eq!(pitch_from_finale(0, 0, -1).map(|p| p.0), Some(65));
        assert_eq!(pitch_from_finale(0, 0, 1).map(|p| p.0), Some(67));
        assert_eq!(pitch_from_finale(6, 0, -1).map(|p| p.0), Some(76));
    }

    #[test]
    fn clefs() {
        assert_eq!(clef_from_def(-6, -10), Some(ClefType::G));
        assert_eq!(clef_from_def(-2, 2), Some(ClefType::F));
    }

    #[test]
    fn enigma_inserts() {
        assert_eq!(
            plain_text("^fontid(10)^size(12)^nfx(0)Kyrie eleison"),
            "Kyrie eleison"
        );
    }
}
