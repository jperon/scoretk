// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Le décalage reprend la table `ottavaDefault` de `engraving/dom/ottava.h`
// de MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published
// by the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Hauteur écrite des notes sous `\ottava`.
//!
//! Le modèle stocke la hauteur **écrite** (`Note::pitch`, comme
//! `Note::pitch()` dans MuseScore) : le rendu ajoute le décalage de l'ottava
//! pour retrouver la hauteur sonnante (`Note::ppitch()`, table
//! `ottavaDefault` de `engraving/dom/ottava.h:67-74`). Le source LilyPond
//! épelle au contraire la hauteur **sonnante** : « leaving the sounding
//! pitch unchanged » (Notation Reference §1.3.3) — `c'''4` sous
//! `\ottava 1` sonne do 6 et s'écrit une octave plus bas.
//!
//! Le lecteur laisse donc `Spanner::play` à vrai et retire le décalage des
//! notes couvertes, pour que le modèle porte la hauteur écrite. Le MIDI
//! (`scoretk-midi-export/src/render.rs::pitch_offsets`) et le MusicXML
//! (`scoretk-musicxml-export/src/ottava.rs`) réajoutent ce décalage au
//! rendu, et l'écrivain `.ly` l'ajoute à l'orthographe
//! (`scoretk-lilypond-export/src/ottava.rs`).

use scoretk_core::model::{ChordRestKind, NoteId, OttavaType, Score, SpannerType, StaffId, Tick};

/// Décalage de hauteur jouée, en demi-tons
/// (`Ottava::pitchShift`, table `ottavaDefault`, `engraving/dom/ottava.h:67-74`).
pub(crate) fn pitch_shift(kind: OttavaType) -> i32 {
    match kind {
        OttavaType::OctaveUp => 12,
        OttavaType::OctaveDown => -12,
        OttavaType::FifteenthUp => 24,
        OttavaType::FifteenthDown => -24,
    }
}

/// Ottavas actives : portée, début inclus, fin exclue, décalage.
type Ottavas = Vec<(StaffId, Tick, Tick, i32)>;

/// Décalages cumulés des ottavas d'une portée à un tick.
fn shift_at(ottavas: &Ottavas, staff: StaffId, tick: Tick) -> i32 {
    ottavas
        .iter()
        .filter(|(staff_, start, end, _)| *staff_ == staff && *start <= tick && tick < *end)
        .map(|(_, _, _, shift)| *shift)
        .sum()
}

/// Retire aux notes couvertes le décalage d'octave de chaque ottava jouée.
///
/// Une ottava couvre `[début, fin[` sur toute la portée — toutes les voix,
/// agréments compris (`Chord::grace_chords`) — comme `Staff::updateOttava`
/// décale la portée entière dans MuseScore. Seules les ottavas
/// `Spanner::play` décalent : `Staff::updateOttava`
/// (`engraving/dom/staff.cpp:1285`) ne retient que les `playSpanner()`.
/// Une ottava qui n'aboutit pas à un spanner (jamais fermée, type inconnu,
/// durée nulle) ne décale rien.
pub(crate) fn shift_written_pitches(score: &mut Score) {
    let ottavas: Ottavas = score
        .spanners
        .iter()
        .filter_map(|spanner| {
            let SpannerType::Ottava(kind) = &spanner.kind else {
                return None;
            };
            spanner.play.then(|| {
                (
                    spanner.start.track.staff(),
                    spanner.start.tick,
                    spanner.end.tick,
                    pitch_shift(*kind),
                )
            })
        })
        .collect();
    if ottavas.is_empty() {
        return;
    }
    let mut covered: Vec<(NoteId, i32)> = Vec::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            for (track, item) in segment.iter_elements() {
                let shift = shift_at(&ottavas, track.staff(), segment.tick);
                if shift == 0 {
                    continue;
                }
                let Some(chord_rest) = item.as_chord_rest() else {
                    continue;
                };
                match &chord_rest.kind {
                    ChordRestKind::Chord(chord) => {
                        covered.extend(chord.notes.iter().map(|id| (*id, shift)));
                        for grace in &chord.grace_chords {
                            covered.extend(grace.chord.notes.iter().map(|id| (*id, shift)));
                        }
                    }
                    ChordRestKind::Rest(rest) => {
                        for grace in &rest.grace_chords {
                            covered.extend(grace.chord.notes.iter().map(|id| (*id, shift)));
                        }
                    }
                }
            }
        }
    }
    for (id, shift) in covered {
        let note = score.note_mut(id);
        note.pitch = (i32::from(note.pitch) - shift).clamp(0, 127) as u8;
    }
}
