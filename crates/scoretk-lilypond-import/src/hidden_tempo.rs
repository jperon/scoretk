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

//! Tempo masqué du bloc `\midi` face au tempo de la musique.
//!
//! LilyPond applique le `\tempo` du `\midi` comme tempo de lecture, mais un
//! `\tempo` visible à l'instant 0, dans n'importe quelle voix, le remplace :
//! son MIDI ne porte alors que le tempo de la musique. Le lecteur ajoute le
//! tempo du `\midi` en tête de la première voix
//! (`parser::prepend_hidden_tempo`) ; cette passe le retire dès qu'un tempo
//! visible existe à l'instant 0.

use scoretk_core::model::{Annotation, Fraction, Score, SegmentAnnotation};

/// Vrai pour un tempo de visibilité donnée.
fn is_tempo(entry: &SegmentAnnotation, visible: bool) -> bool {
    matches!(&entry.annotation, Annotation::Tempo(tempo) if tempo.visible == visible)
}

/// True for a visible tempo that sets a speed. A text-only `\tempo "Allegro"`
/// changes nothing in LilyPond's MIDI, so the `\midi` tempo stays in effect.
fn is_metronome_tempo(entry: &SegmentAnnotation) -> bool {
    matches!(
        &entry.annotation,
        Annotation::Tempo(tempo) if tempo.visible && tempo.beats_per_second.is_some()
    )
}

/// Retire les tempos masqués du `\midi` quand la musique pose un tempo visible
/// à l'instant 0.
///
/// L'instant d'un segment est `measure.start_tick + segment.tick` ; seul
/// l'instant 0 est concerné, un `\tempo` plus tardif laisse le tempo masqué en
/// vigueur jusque-là.
pub(crate) fn drop_masked_midi_tempo(score: &mut Score) {
    let visible_at_start = score.measures.iter().any(|measure| {
        measure.segments.iter().any(|segment| {
            measure.start_tick + segment.tick == Fraction::ZERO
                && segment.annotations.iter().any(is_metronome_tempo)
        })
    });
    if !visible_at_start {
        return;
    }
    for measure in &mut score.measures {
        let start_tick = measure.start_tick;
        for segment in &mut measure.segments {
            if start_tick + segment.tick == Fraction::ZERO {
                segment.annotations.retain(|entry| !is_tempo(entry, false));
            }
        }
    }
}
