// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/measure.cpp:753-768,3423-3446`,
// `engraving/dom/segment.h:135`, `engraving/dom/segment.cpp:1360-1368,2905-2922`,
// `engraving/rendering/score/horizontalspacing.cpp:262-331`,
// `engraving/rendering/score/measurelayout.cpp:3038-3082` et
// `engraving/dom/spanner.cpp:1065-1130` de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Segments anchored at an instant without a chord/rest.
//!
//! MuseScore 4.7.4 has two ways to carry an annotation or a spanner end to a
//! tick where no chord or rest starts:
//!
//! - an empty `ChordRest` segment (what the 3.x/4.x readers create at an
//!   annotation's tick) is an *active* segment: `Measure::computeTicks`
//!   (`dom/measure.cpp:3423-3429`) ends the preceding segment's duration at
//!   it and gives it the remaining ticks, and
//!   `HorizontalSpacing::ignoreSegmentForSpacing` (`horizontalspacing.cpp:
//!   328-331`) keeps it because `Segment::allElementsInvisible`
//!   (`segment.cpp:1360-1368`) is always false for a `ChordRest` segment;
//! - a `TimeTick` segment (`SegmentType::TimeTick`) is not active
//!   (`segment.h:135`): spacing ignores it, and
//!   `MeasureLayout::layoutTimeTickAnchors`
//!   (`measurelayout.cpp:3038-3082`) places it inside the preceding
//!   chord/rest segment proportionally to its tick.
//!
//! Spanners create a `TimeTick` anchor when their end falls inside a
//! chord/rest (`Spanner::startSegment` / `endSegment`,
//! `dom/spanner.cpp:1073-1088,1111-1124`). [`Anchor`] keeps the compact form
//! of that rule: a reference segment slot, the next grid slot (or the
//! measure end), and the tick fractions used by `shared_x`.

use alloc::vec::Vec;

use scoretk_core::model::{Fraction, Measure, Score, Segment, SegmentItem, SegmentType, Tick};

use crate::atoms::MeasureAtom;
use crate::layout::SharedMeasure;

/// Timing facts attached to a measure atom, empty when the measure has
/// neither kind of instant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SegmentTiming {
    /// Source segment indices of `TimeTick` segments. Their
    /// `segment_bases` entry mirrors the next grid position (they advance no
    /// width), as `HorizontalSpacing` ignores them.
    pub time_ticks: Vec<u16>,
    /// Source segment indices of `ChordRest` segments carrying annotations
    /// but no chord/rest. They are active duration springs
    /// (`Measure::computeTicks`, `horizontalspacing.cpp:328-331`).
    pub annotation_chords: Vec<u16>,
}

/// A position inside the span of a chord/rest segment, ported from
/// `MeasureLayout::layoutTimeTickAnchors` (`measurelayout.cpp:3038-3082`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// Source segment index of the reference chord/rest segment.
    pub reference: u16,
    /// Source segment index of the next active segment, if one follows the
    /// reference; `None` means the measure's content end.
    pub next: Option<u16>,
    /// Tick from the reference segment's tick.
    pub relative: Fraction,
    /// Duration of the reference segment (`Segment::ticks()`).
    pub duration: Fraction,
}

/// Whether the segment ends the duration of the previous chord/rest span:
/// a `ChordRest` segment with a chord/rest on a visible staff, or one that
/// only carries annotations (MuseScore's active `ChordRest` segment, see
/// `dom/measure.cpp:3423-3429` and `dom/segment.cpp:1360-1368`).
pub fn is_duration_boundary(segment: &Segment, score: &Score) -> bool {
    if segment.kind != SegmentType::ChordRest {
        return false;
    }
    if !segment.annotations.is_empty() {
        return true;
    }
    segment.iter_elements().any(|(track, item)| {
        matches!(item, SegmentItem::ChordRest(_))
            && score
                .staves
                .get(track.staff().index())
                .is_none_or(|staff| staff.visible)
    })
}

/// `Segment::shortestChordRest()` (`dom/segment.cpp:2905-2922`): the shortest
/// sounding chord/rest of a segment on a visible staff, or the measure's
/// duration when the segment carries none (an annotation-only segment).
/// The atom pass uses a repeat-aware local copy (`atoms.rs`), so this
/// standalone helper remains for other callers.
#[allow(dead_code)]
pub fn shortest_chord_rest(score: &Score, segment: &Segment, measure_ticks: i32) -> i32 {
    let mut shortest = measure_ticks;
    for (track, item) in segment.iter_elements() {
        if score
            .staves
            .get(track.staff().index())
            .is_some_and(|staff| !staff.visible)
        {
            continue;
        }
        if let SegmentItem::ChordRest(chord_rest) = item {
            shortest =
                shortest.min(crate::voices::model_ticks(score, chord_rest, measure_ticks).max(1));
        }
    }
    shortest
}

/// Boundary flags of every source segment of a measure.
pub fn measure_boundaries(score: &Score, measure: &Measure) -> Vec<bool> {
    measure
        .segments
        .iter()
        .map(|segment| is_duration_boundary(segment, score))
        .collect()
}

/// Anchor of the chord/rest span containing `tick`, as
/// `MeasureLayout::layoutTimeTickAnchors` (`measurelayout.cpp:3046-3068`)
/// resolves a `TimeTick` segment or a spanner end:
///
/// - the reference is the active `ChordRest` segment at the same tick, or
///   the last active `ChordRest` segment before it (`:3046-3052`);
/// - its duration runs to the next active segment or the measure end
///   (`Measure::computeTicks`, `dom/measure.cpp:3423-3429`);
/// - `next` is the grid slot at that end (`:3062-3065`), unused when the
///   reference is the last one.
pub fn anchor_at_tick(measure: &Measure, boundaries: &[bool], tick: Tick) -> Option<Anchor> {
    let segments = &measure.segments;
    let is_ref = |index: usize, segment: &Segment| {
        segment.kind == SegmentType::ChordRest && boundaries.get(index).copied().unwrap_or(false)
    };
    let reference = segments
        .iter()
        .enumerate()
        .find(|(index, segment)| is_ref(*index, segment) && segment.tick == tick)
        .or_else(|| {
            segments
                .iter()
                .enumerate()
                .rev()
                .find(|(index, segment)| is_ref(*index, segment) && segment.tick <= tick)
        })
        .map(|(index, _)| index)?;
    let ref_segment = &segments[reference];
    let next_index = segments
        .iter()
        .enumerate()
        .skip(reference + 1)
        .find(|(index, segment)| {
            boundaries.get(*index).copied().unwrap_or(false) && segment.tick > ref_segment.tick
        })
        .map(|(index, _)| index);
    let next_tick = next_index.map_or(measure.start_tick + measure.len, |index| {
        segments[index].tick
    });
    let duration = next_tick - ref_segment.tick;
    let relative = tick - ref_segment.tick;
    if !duration.is_positive() || relative.is_negative() {
        return None;
    }
    Some(Anchor {
        reference: u16::try_from(reference).ok()?,
        next: next_index.and_then(|index| u16::try_from(index).ok()),
        relative,
        duration,
    })
}

/// Scales `value` by `relative / duration`, rounding to nearest. C++ keeps
/// the ratio as a double (`measurelayout.cpp:3068`); fixed point keeps the
/// output reproducible across targets.
fn scale(value: i32, relative: Fraction, duration: Fraction) -> i32 {
    if duration.numerator() <= 0 || value == 0 {
        return 0;
    }
    let numerator =
        i128::from(value) * i128::from(relative.numerator()) * i128::from(duration.denominator());
    let denominator = i128::from(relative.denominator()) * i128::from(duration.numerator());
    if denominator <= 0 {
        return 0;
    }
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        (numerator - denominator / 2) / denominator
    };
    i32::try_from(rounded).unwrap_or(i32::MAX)
}

/// `refCRSeg.x() + width * relativeTick / refSegDuration`
/// (`measurelayout.cpp:3066-3071`), in unscaled measure coordinates.
pub fn interpolated_x(span_start: i32, span_end: i32, anchor: &Anchor) -> i32 {
    span_start + scale(span_end - span_start, anchor.relative, anchor.duration)
}

/// Justified x of an anchor on a shared system grid, in page coordinates.
pub fn shared_x(grid: &SharedMeasure, anchor: &Anchor, left: i32) -> i32 {
    let reference = grid
        .xs
        .get(usize::from(anchor.reference))
        .copied()
        .unwrap_or(0);
    let end = match anchor.next {
        Some(next) => grid.xs.get(usize::from(next)).copied().unwrap_or(reference),
        None => grid.xs.last().copied().unwrap_or(reference),
    };
    left + interpolated_x(reference, end, anchor)
}

/// Whether the span starting at `segment` is a duration spring: a
/// chord/rest event, or an annotation-only `ChordRest` segment kept by
/// `HorizontalSpacing::ignoreSegmentForSpacing`
/// (`horizontalspacing.cpp:328-331`).
pub fn is_spring(atom: &MeasureAtom, segment: usize) -> bool {
    atom.events.iter().any(|event| {
        usize::from(event.segment) == segment
            && !event.grace
            && matches!(
                event.kind,
                crate::atoms::AtomKind::Chord
                    | crate::atoms::AtomKind::Rest { .. }
                    | crate::atoms::AtomKind::MeasureRepeat
            )
    }) || atom
        .timing
        .annotation_chords
        .iter()
        .any(|&index| usize::from(index) == segment)
}
