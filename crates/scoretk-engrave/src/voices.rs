// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/measure.cpp:2360-2419` (`Measure::hasVoices`)
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! `Measure::hasVoices(staffIdx, tick, len)`, MuseScore's "several voices"
//! test.
//!
//! It scans voices 2 to 4 only (`staffIdx * VOICES + 1`), never
//! the first one, the querying element's own voice included: a chord of voice 2
//! alone already has voices. Gap and invisible rests do not count. The model
//! carries no stem, hook or beam visibility, so a stemmed chord always counts.

use scoretk_core::model::{ChordRest, ChordRestKind, DurationType, Score};

use crate::atoms::{duration_code, duration_ticks, has_stem, Atom};

/// True when one of the `(voice, start, end)` spans of a voice other than the
/// first overlaps `[start, end)`. Voices are relative to the staff.
pub(crate) fn has_voices(
    spans: impl IntoIterator<Item = (u32, i32, i32)>,
    start: i32,
    end: i32,
) -> bool {
    spans.into_iter().any(|(voice, other_start, other_end)| {
        voice % 4 != 0 && other_start < end && start < other_end
    })
}

/// Real duration of an event, in MuseScore ticks: `Atom::ticks` is the
/// nominal `ChordRest::ticks()` and ignores the n-olet ratios, while
/// `actualTicks()` divides by each tuplet ratio (`durationelement.cpp:84-117`).
pub(crate) fn actual_ticks(event: &Atom) -> i64 {
    let mut ticks = i64::from(event.ticks);
    for tuplet in &event.tuplets {
        if tuplet.ratio_num > 0 {
            ticks = ticks * tuplet.ratio_den / tuplet.ratio_num;
        }
    }
    ticks
}

/// `actualTicks()` of a chord or rest of the model; a measure rest lasts
/// `measure_ticks`.
pub(crate) fn model_ticks(score: &Score, cr: &ChordRest, measure_ticks: i32) -> i32 {
    if matches!(cr.kind, ChordRestKind::Rest(_)) && cr.duration.kind == DurationType::Measure {
        return measure_ticks.max(1);
    }
    let mut ticks = i64::from(cr.ticks.map_or_else(
        || duration_ticks(duration_code(cr.duration.kind), cr.duration.dots),
        |ticks| ticks.ticks(1920) as i32,
    ));
    let mut current = cr.tuplet;
    while let Some(id) = current {
        let tuplet = score.tuplet(id);
        let num = tuplet.ratio.numerator();
        if num > 0 {
            ticks = ticks * tuplet.ratio.denominator() / num;
        }
        current = tuplet.parent;
    }
    ticks.max(1) as i32
}

/// Whether `hasVoices` sees this element: a visible non-gap rest, or a chord
/// with a stem or a visible note (`measure.cpp:2388-2413`).
pub(crate) fn counts(score: &Score, cr: &ChordRest) -> bool {
    match &cr.kind {
        ChordRestKind::Rest(rest) => rest.visible && !rest.gap,
        ChordRestKind::Chord(chord) => {
            has_stem(duration_code(cr.duration.kind))
                || chord
                    .notes
                    .iter()
                    .any(|id| score.notes.get(id.index()).is_some_and(|note| note.visible))
        }
    }
}

/// `(voice, start, end)` of an atom, for [`has_voices`]. Grace atoms have no
/// duration and are no segment elements, so they yield nothing.
pub(crate) fn atom_span(event: &Atom) -> Option<(u32, i32, i32)> {
    (event.ticks > 0).then(|| {
        let end = i64::from(event.tick) + actual_ticks(event);
        (event.voice, event.tick, end as i32)
    })
}
