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

//! Décalage d'octave écrit des ottavas vers le `.ly`.
//!
//! Le modèle stocke la hauteur **écrite** (`Note::pitch`, comme
//! `Note::pitch()` dans MuseScore). Le `.ly`, au contraire, épelle la hauteur
//! **sonnante** : « leaving the sounding pitch unchanged » (Notation
//! Reference §1.3.3) — `c'''4` sous `\ottava 1` sonne do 6, l'orthographe du
//! source est la hauteur jouée. L'écrivain ajoute donc le décalage de
//! l'ottava à la hauteur écrite, l'inverse exact du lecteur
//! (`scoretk-lilypond-import/src/ottava.rs`).
//!
//! `Spanner::play` décide, comme pour le MIDI
//! (`scoretk-midi-export/src/render.rs::pitch_offsets`, qui ne retient que
//! les `playSpanner()` de `Staff::updateOttava`) : une ottava `play = false`
//! ne décale rien et l'écriture est inchangée.

use scoretk_core::model::{OttavaType, Score, SpannerType, StaffId, Tick};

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

/// Décalage à ajouter à la hauteur écrite des notes d'une portée à un tick.
///
/// L'ottava couvre `[début, fin[` sur toute la portée, toutes les voix :
/// `\ottava` est une propriété du contexte `Staff`
/// (`ly/music-functions-init.ly`). Plusieurs ottavas qui se chevauchent
/// additionnent leurs décalages, comme le fait l'export MusicXML
/// (`scoretk-musicxml-export/src/ottava.rs::shift`).
pub(crate) fn shift_at(score: &Score, staff: StaffId, tick: Tick) -> i32 {
    score
        .spanners
        .iter()
        .filter(|spanner| {
            matches!(spanner.kind, SpannerType::Ottava(_))
                && spanner.play
                && spanner.start.track.staff() == staff
                && spanner.start.tick <= tick
                && tick < spanner.end.tick
        })
        .map(|spanner| match &spanner.kind {
            SpannerType::Ottava(kind) => pitch_shift(*kind),
            _ => 0,
        })
        .sum()
}
