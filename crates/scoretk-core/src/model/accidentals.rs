// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : règle de gravure des altérations, déplacée du
// lecteur LilyPond (`builder.rs::apply_accidentals`) vers le modèle commun
// pour être réutilisée par l'export MEI. Rédigé en Rust en 2026.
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

//! Altérations réellement imprimées.
//!
//! MuseScore ne stocke un objet `Accidental` que pour les signes à graver
//! (`engraving/dom/accidental.cpp`, `AccidentalState` dans
//! `engraving/dom/accidental.h`) : l'état d'une mesure part de l'armure, puis
//! retient la dernière altération de chaque degré **et octave** jusqu'à la
//! barre suivante. LilyPond applique la même règle (*Notation Reference*,
//! "Accidentals" : "an accidental affects all notes on that step and octave
//! for the rest of the measure"); les notes liées ne reprennent pas de signe.
//! Les lecteurs qui n'écrivent pas explicitement le signe (LilyPond, MEI
//! externe, MusicXML sans `<accidental>`) doivent donc le reconstruire avant
//! tout export qui grave effectivement les altérations.

use std::collections::BTreeMap;

use super::{
    Accidental, AccidentalType, ChordRest, Fraction, NoteId, Score, SegmentItem, SegmentType,
    StaffId, Track, VOICES,
};

/// État des altérations imprimées d'une mesure, comme `AccidentalState` de
/// MuseScore (`engraving/dom/accidental.h`) : armure en vigueur, puis dernière
/// altération retenue pour chaque degré **et octave** depuis le début de la
/// mesure.
///
/// Une seule source pour l'armure : l'appelant lui passe exactement l'armure
/// qu'il grave (par exemple l'armure transposée d'un rendu), jamais une
/// valeur recalculée à part.
#[derive(Clone, Debug)]
pub struct AccidentalState {
    key_fifths: i8,
    alters: BTreeMap<(u8, i8), i8>,
}

impl AccidentalState {
    /// État vide au début d'une mesure sous l'armure `key_fifths`.
    pub fn new(key_fifths: i8) -> Self {
        Self {
            key_fifths,
            alters: BTreeMap::new(),
        }
    }

    /// Change l'armure en vigueur et oublie les altérations de la mesure : une
    /// nouvelle armure remplace l'état précédent (changement d'armure en cours
    /// de mesure).
    pub fn set_key(&mut self, key_fifths: i8) {
        if key_fifths != self.key_fifths {
            self.key_fifths = key_fifths;
            self.alters.clear();
        }
    }

    /// Altération à imprimer pour une note de classe tonale `tpc` et de
    /// hauteur `pitch`, ou `None` si l'armure ou une altération précédente de
    /// la mesure l'impose déjà. Met à jour l'état, comme
    /// `AccidentalState::checkAccidental` : les notes liées et les signes
    /// explicites retenus par l'appelant comptent quand même dans l'état.
    pub fn check(&mut self, tpc: i8, pitch: u8) -> Option<AccidentalType> {
        if !(0..=40).contains(&tpc) {
            return None;
        }
        // `tpc2step` de MuseScore : la spirale des quintes parcourt fa, do,
        // sol, ré, la, mi, si.
        let offset = i32::from(tpc) + 8;
        let index = usize::try_from(offset.rem_euclid(7)).unwrap_or(0);
        let step = [3u8, 0, 4, 1, 5, 2, 6][index];
        let alter = (offset.div_euclid(7) - 3) as i8;
        let octave = (i32::from(pitch) - i32::from(alter)).div_euclid(12) - 1;
        let octave = i8::try_from(octave).unwrap_or(4);
        let current = self
            .alters
            .get(&(step, octave))
            .copied()
            .unwrap_or_else(|| key_alter(self.key_fifths, step));
        if alter == current {
            return None;
        }
        self.alters.insert((step, octave), alter);
        match alter {
            -2 => Some(AccidentalType::DoubleFlat),
            -1 => Some(AccidentalType::Flat),
            0 => Some(AccidentalType::Natural),
            1 => Some(AccidentalType::Sharp),
            2 => Some(AccidentalType::DoubleSharp),
            _ => None,
        }
    }
}

/// Pose sur chaque note l'altération imprimée imposée par l'armure et par
/// l'état de sa mesure. Les altérations déjà présentes (signes explicites de
/// la source, altérations de précaution) sont conservées mais mettent à jour
/// l'état, comme dans MuseScore.
pub fn apply_accidentals(score: &mut Score) {
    let staff_count = score.staves.len();
    for staff_index in 0..staff_count {
        let staff = StaffId::from_index(staff_index);
        let track = Track::new(staff, 0);
        let mut key_fifths = 0i8;
        for measure_index in 0..score.measures.len() {
            // Armure en vigueur au début de la mesure.
            for segment in &score.measures[measure_index].segments {
                if !segment.kind.is_key_sig_type()
                    || segment.tick > score.measures[measure_index].start_tick
                {
                    continue;
                }
                if let Some(SegmentItem::KeySig(key)) = segment.element(track) {
                    key_fifths = key.transposed_key.fifths();
                }
            }
            let mut state = AccidentalState::new(key_fifths);
            let mut positions: Vec<(Fraction, usize)> = score.measures[measure_index]
                .segments
                .iter()
                .enumerate()
                .filter(|(_, segment)| segment.kind == SegmentType::ChordRest)
                .map(|(index, segment)| (segment.tick, index))
                .collect();
            positions.sort();
            for (_, segment_index) in positions {
                for voice in 0..VOICES {
                    let note_ids: Vec<NoteId> = score.measures[measure_index].segments
                        [segment_index]
                        .chord_rest(Track::new(staff, u8::try_from(voice).unwrap_or(0)))
                        .and_then(ChordRest::chord_ref)
                        .map(|chord| chord.notes.clone())
                        .unwrap_or_default();
                    for id in note_ids {
                        let note = score.note(id);
                        // Altération à imprimer, et mise à jour de l'état :
                        // l'armure et les signes déjà posés dans la mesure.
                        let Some(kind) = state.check(note.tpc_transposed, note.pitch) else {
                            continue;
                        };
                        // A tie makes the new note sound with the previous
                        // pitch, but prints no new sign (LilyPond *Notation
                        // Reference*, "Ties": the tie supersedes the
                        // accidental). The state nevertheless follows the
                        // sounding pitch.
                        let tied = note.tie_back.is_some();
                        if note.accidental.is_some() || tied {
                            continue;
                        }
                        score.note_mut(id).accidental = Some(Accidental {
                            kind,
                            bracket: false,
                            parentheses: false,
                            visible: true,
                            user: false,
                            small: false,
                        });
                    }
                }
            }
        }
    }
}

/// Altération d'un degré naturel donnée par une armure.
pub fn key_alter(fifths: i8, step: u8) -> i8 {
    let sharps = [3u8, 0, 4, 1, 5, 2, 6];
    let flats = [6u8, 2, 5, 1, 4, 0, 3];
    if fifths > 0 {
        let count = usize::try_from(fifths).unwrap_or(0).min(7);
        if sharps[..count].contains(&step) {
            return 1;
        }
    } else if fifths < 0 {
        let count = usize::try_from(-fifths).unwrap_or(0).min(7);
        if flats[..count].contains(&step) {
            return -1;
        }
    }
    0
}
