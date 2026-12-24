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
//! `HorizontalSpacing::justifySystem` (`horizontalspacing.cpp:185-212`) shares
//! `targetSystemWidth - curSysWidth` among the springs in floating point
//! (`stretchSegmentsToWidth`, `:1087-1111`), so every justified system ends at
//! the same x. In fixed point, truncating the scale and then each segment
//! loses up to a tenth of a staff space; the shares are therefore taken from
//! running totals, which add up exactly.

use alloc::vec::Vec;

use crate::layout::SharedMeasure;

/// One stretchable segment of a system.
pub(crate) struct Spring {
    /// Index of the measure within the system.
    pub measure: usize,
    /// Index of the segment within the measure.
    pub segment: usize,
    /// Width the segment keeps whatever the force.
    pub floor: i32,
    /// Share of the remaining width, relative to the other springs.
    pub weight: i32,
}

/// Rewrites the spring widths of `grids`, listed in system order by
/// `springs`, so that the measures add up to `target`.
pub(crate) fn fill(grids: &mut [SharedMeasure], springs: &[Spring], target: i32) {
    let total: i64 = springs.iter().map(|spring| i64::from(spring.weight)).sum();
    let width: i32 = grids.iter().map(|grid| grid.lead + grid.end()).sum();
    let elastic: i32 = springs
        .iter()
        .map(|spring| {
            let xs = &grids[spring.measure].xs;
            xs[spring.segment + 1] - xs[spring.segment] - spring.floor
        })
        .sum();
    let rest = i64::from(target - (width - elastic));
    if total <= 0 || rest < 0 {
        return;
    }
    let mut springs = springs.iter().peekable();
    let mut sum = 0_i64;
    for (measure, grid) in grids.iter_mut().enumerate() {
        let widths: Vec<i32> = grid.xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
        for (segment, width) in widths.into_iter().enumerate() {
            let width = match springs
                .next_if(|spring| (spring.measure, spring.segment) == (measure, segment))
            {
                Some(spring) => {
                    let before = rest * sum / total;
                    sum += i64::from(spring.weight);
                    spring.floor + (rest * sum / total - before) as i32
                }
                None => width,
            };
            grid.xs[segment + 1] = grid.xs[segment] + width;
        }
    }
}
