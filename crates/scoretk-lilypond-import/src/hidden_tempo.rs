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

//! The hidden `\midi` tempo facing the music's tempo.
//!
//! LilyPond applies the `\midi` `\tempo` as the playback tempo. A visible
//! `\tempo` at instant 0, in any voice, replaces it only when it carries a
//! metronome value: its MIDI then carries only the music's tempo. A text-only
//! `\tempo` provides no tempo value, so the `\midi` tempo stays in effect.
//! The reader prepends the `\midi` tempo to the first voice
//! (`parser::prepend_hidden_tempo`); this pass drops it as soon as a visible
//! tempo with a value exists at instant 0.

use scoretk_core::model::{Annotation, Fraction, Score, SegmentAnnotation};

/// True for a tempo of the given visibility.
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

/// Drops the hidden `\midi` tempos when the music sets a visible tempo at
/// instant 0.
///
/// A segment's instant is `measure.start_tick + segment.tick`; only instant 0
/// matters, a later `\tempo` leaves the hidden tempo in effect until then.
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
