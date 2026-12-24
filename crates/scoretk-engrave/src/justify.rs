// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Exact width of a justified system.
//!
//! `HorizontalSpacing::justifySystem` (`horizontalspacing.cpp:185-227`) puts
//! one spring on every chord/rest segment, of constant `1 / stretch`, and
//! `stretchSegmentsToWidth` (`:1087-1115`) finds the one force `F` for which
//! the widths `max(natural width, F * stretch)` add up to the system width.
//! An overfull system is first narrowed (`squeezeSystemToFit`, `:135-182`)
//! and then stretched again with the same springs (`systemlayout.cpp:415-421`),
//! its natural widths being the narrowed ones.
//!
//! In fixed point the widths are taken from running totals, so every justified
//! system ends exactly at its target and no segment goes below its natural
//! width.

use alloc::vec::Vec;

use crate::atoms::{AtomKind, MeasureAtom};
use crate::layout::SharedMeasure;

/// One stretchable segment of a system.
pub(crate) struct Spring {
    /// Index of the measure within the system.
    pub measure: usize,
    /// Index of the segment within the measure.
    pub segment: usize,
    /// Width of the segment before any stretching or squeezing.
    pub natural: i32,
    /// Width the segment keeps whatever the force.
    pub minimum: i32,
    /// Duration stretch (`Segment::stretch`); zero when unknown.
    pub stretch: i32,
    /// Width of the right-aligned segments that follow, covered by this
    /// spring and taken back once it is stretched (`right_aligned_width`).
    pub inside: i32,
}

/// Width of the mid-measure clefs between `segment` and the next spring.
/// A clef segment is right aligned, and its width is subtracted from the
/// preceding chord/rest segment's `widthOffset`
/// (`horizontalspacing.cpp:634-678`; `Segment::isRightAligned`,
/// `dom/segment.h:325`), so that segment's spring covers the whole distance to
/// the next chord/rest (`:205`) and the clef is taken out of it afterwards
/// (`:1109`).
pub(crate) fn right_aligned_width(
    staves: &[&MeasureAtom],
    segment: usize,
    bases: &[i32],
    width: i32,
) -> i32 {
    let has = |index: usize, wanted: fn(&AtomKind) -> bool| {
        staves.iter().any(|atom| {
            atom.events
                .iter()
                .any(|event| usize::from(event.segment) == index && wanted(&event.kind))
        })
    };
    (segment + 1..bases.len())
        .take_while(|&index| {
            !staves
                .iter()
                .any(|atom| crate::timetick::is_spring(atom, index))
        })
        .filter(|&index| has(index, |kind| matches!(kind, AtomKind::Clef { .. })))
        .map(|index| bases.get(index + 1).copied().unwrap_or(width) - bases[index])
        .sum()
}

/// Remaining duration width, in percent, of the successive passes of
/// `squeezeSystemToFit`: `stretchReduction` starts at `1 - 0.33` and loses
/// 0.33 per pass (`horizontalspacing.cpp:143-156`); it turns negative on the
/// fourth, where only the minimum widths remain.
const STRETCH_REDUCTIONS: [i64; 5] = [100, 67, 34, 1, 0];

/// Rewrites the spring widths of `grids`, listed in system order by
/// `springs`, so that the measures add up to `target`. Leaves the grids alone
/// when even the minimum widths do not fit.
pub(crate) fn fill(grids: &mut [SharedMeasure], springs: &[Spring], target: i32) {
    let width: i64 = grids
        .iter()
        .map(|grid| i64::from(grid.lead + grid.end()))
        .sum();
    let elastic: i64 = springs
        .iter()
        .map(|spring| {
            let xs = &grids[spring.measure].xs;
            i64::from(xs[spring.segment + 1] - xs[spring.segment] + spring.inside)
        })
        .sum();
    let available = i64::from(target) - (width - elastic);
    let widths = if springs.iter().all(|spring| spring.stretch > 0) {
        stretched(springs, available)
    } else {
        proportional(springs, available)
    };
    let Some(widths) = widths else {
        return;
    };
    let mut springs = springs.iter().zip(widths).peekable();
    for (measure, grid) in grids.iter_mut().enumerate() {
        let old: Vec<i32> = grid.xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
        for (segment, old) in old.into_iter().enumerate() {
            let width = springs
                .next_if(|(spring, _)| (spring.measure, spring.segment) == (measure, segment))
                .map_or(old, |(spring, width)| width - spring.inside);
            grid.xs[segment + 1] = grid.xs[segment] + width;
        }
    }
}

/// `stretchSegmentsToWidth` (`horizontalspacing.cpp:1087-1115`): the width of
/// every spring, adding up to `available`.
fn stretched(springs: &[Spring], available: i64) -> Option<Vec<i32>> {
    let floors = STRETCH_REDUCTIONS.iter().find_map(|&percent| {
        let floors: Vec<i64> = springs
            .iter()
            .map(|spring| {
                (i64::from(spring.natural) * percent / 100).max(i64::from(spring.minimum))
                    + i64::from(spring.inside)
            })
            .collect();
        (floors.iter().sum::<i64>() <= available).then_some(floors)
    })?;
    let stretch = |index: usize| i128::from(springs[index].stretch);
    // Sorted by pre-tension, `natural width / stretch` (`:1093`).
    let mut order: Vec<usize> = (0..springs.len()).collect();
    order.sort_by(|&a, &b| {
        (i128::from(floors[a]) * stretch(b)).cmp(&(i128::from(floors[b]) * stretch(a)))
    });
    // The force is `total / constants` (`:1096-1104`).
    let mut total = i128::from(available - floors.iter().sum::<i64>());
    let mut constants = 0_i128;
    let mut taut = alloc::vec![false; springs.len()];
    for &index in &order {
        if constants > 0 && total * stretch(index) < i128::from(floors[index]) * constants {
            break;
        }
        total += i128::from(floors[index]);
        constants += stretch(index);
        taut[index] = true;
    }
    let mut sum = 0_i128;
    Some(
        (0..springs.len())
            .map(|index| {
                if !taut[index] {
                    return floors[index] as i32;
                }
                let before = total * sum / constants;
                sum += stretch(index);
                (total * sum / constants - before) as i32
            })
            .collect(),
    )
}

/// Atoms built by hand carry no stretch table: the room beyond the minimum
/// widths is shared in proportion to the natural widths.
fn proportional(springs: &[Spring], available: i64) -> Option<Vec<i32>> {
    let weight = |spring: &Spring| i64::from(spring.natural - spring.minimum);
    let total: i64 = springs.iter().map(weight).sum();
    let rest = available - springs.iter().map(|s| i64::from(s.minimum)).sum::<i64>();
    if total <= 0 || rest < 0 {
        return None;
    }
    let mut sum = 0_i64;
    Some(
        springs
            .iter()
            .map(|spring| {
                let before = rest * sum / total;
                sum += weight(spring);
                spring.minimum + (rest * sum / total - before) as i32
            })
            .collect(),
    )
}
