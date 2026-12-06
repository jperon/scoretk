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
            let mut state: BTreeMap<(u8, i8), i8> = BTreeMap::new();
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
                        let tpc = note.tpc_transposed;
                        if !(0..=40).contains(&tpc) {
                            continue;
                        }
                        // `tpc2step` de MuseScore : la spirale des quintes
                        // parcourt fa, do, sol, ré, la, mi, si.
                        let index =
                            usize::try_from((i32::from(tpc) + 8).rem_euclid(7)).unwrap_or(0);
                        let step = [3u8, 0, 4, 1, 5, 2, 6][index];
                        let alter = ((i32::from(tpc) + 8) / 7 - 3) as i8;
                        let octave = (i32::from(note.pitch) - i32::from(alter)).div_euclid(12) - 1;
                        let octave = i8::try_from(octave).unwrap_or(4);
                        let current = state
                            .get(&(step, octave))
                            .copied()
                            .unwrap_or_else(|| key_alter(key_fifths, step));
                        if alter == current {
                            continue;
                        }
                        // A tie makes the new note sound with the previous
                        // pitch, but prints no new sign (LilyPond *Notation
                        // Reference*, "Ties": the tie supersedes the
                        // accidental). The state nevertheless follows the
                        // sounding pitch.
                        let tied = note.tie_back.is_some();
                        state.insert((step, octave), alter);
                        if note.accidental.is_some() || tied {
                            continue;
                        }
                        let kind = match alter {
                            -2 => AccidentalType::DoubleFlat,
                            -1 => AccidentalType::Flat,
                            0 => AccidentalType::Natural,
                            1 => AccidentalType::Sharp,
                            2 => AccidentalType::DoubleSharp,
                            _ => continue,
                        };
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
