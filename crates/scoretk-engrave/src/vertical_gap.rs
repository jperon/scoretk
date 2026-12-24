// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/verticalgapdata.cpp:35-257`
// (`VerticalGapData`, `VerticalGapDataList`) and of the bracket
// classification of `PageLayout::distributeStaves`
// (`src/engraving/rendering/score/pagelayout.cpp:628-697`) of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026: fixed-point numbers, no spacers.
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

//! One gap above a staff of a page, and the stretch factor and maximum that
//! its brackets give it.

use alloc::vec::Vec;

use crate::layout::PageSpec;
use crate::staffs::StaffInfo;

/// `BracketType::NORMAL` and `BRACE` (`types/types.h:1118-1120`): `SQUARE`
/// and `LINE` do not spread (`pagelayout.cpp:651-659`).
const NORMAL: i8 = 0;
const BRACE: i8 = 1;

/// What the brackets give the gap above one visible staff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BracketKind {
    pub around_normal: bool,
    pub around_curly: bool,
    pub inside_curly: bool,
}

/// Bracket state carried from a system to the next one of the same page.
#[derive(Default)]
pub(crate) struct BracketSpacing {
    transfer_normal: bool,
    transfer_curly: bool,
}

impl BracketSpacing {
    /// A frame drops the transfer (`pagelayout.cpp:635-636`).
    pub fn frame(&mut self) {
        *self = Self::default();
    }

    /// One entry per visible position of a system (`pagelayout.cpp:638-697`).
    /// `visible` holds indices into `staffs`; every staff of `staffs` is
    /// walked, hidden ones included.
    pub fn system(
        &mut self,
        staffs: &[StaffInfo],
        visible: &[usize],
        positions: usize,
    ) -> Vec<BracketKind> {
        let mut kinds = alloc::vec![BracketKind::default(); positions];
        let (mut normal, mut curly) = (false, false);
        let (mut end_normal, mut end_curly) = (-1_isize, -1_isize);
        let mut previous = -1_isize;
        for (slot, staff) in staffs.iter().enumerate() {
            let index = staff.index as isize;
            // `end == staffNr`, also across a staff left out of `staffs`.
            normal |= previous < end_normal && end_normal <= index;
            curly |= previous < end_curly && end_curly <= index;
            previous = index;
            for bracket in &staff.brackets {
                let end = index + bracket.span as isize;
                if bracket.kind == NORMAL {
                    normal |= index > end_normal - 1;
                    end_normal = end_normal.max(end);
                } else if bracket.kind == BRACE {
                    curly |= index > end_curly - 1;
                    end_curly = end_curly.max(end);
                }
            }
            let Some(position) = visible.iter().position(|&shown| shown == slot) else {
                continue;
            };
            let Some(kind) = kinds.get_mut(position) else {
                continue;
            };
            kind.around_normal = normal || self.transfer_normal;
            if kind.around_normal {
                normal = false;
                self.transfer_normal = false;
            }
            kind.around_curly = curly || self.transfer_curly;
            if kind.around_curly {
                curly = false;
                self.transfer_curly = false;
            } else {
                kind.inside_curly = index < end_curly;
            }
        }
        // `pagelayout.cpp:696-697`: any such bracket in the system.
        self.transfer_normal = end_normal >= 0;
        self.transfer_curly = end_curly >= 0;
        kinds
    }
}

/// `VerticalGapData`. Lengths are 1/1024 staff space; factors are fixed
/// point (1024 = 1.0). Everything but `initial` is *normalised*, that is
/// divided by the factor.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gap {
    /// Measured distance before spreading, never changed.
    initial: i32,
    normalised: i32,
    factor: i32,
    maximum: i32,
    added: i32,
    last_step: i32,
    /// Space added by the fill pass, normalised.
    fill: i32,
    fixed: bool,
}

impl Gap {
    /// Fixed height (`verticalgapdata.cpp:38-40, 87-93`).
    pub fn fixed(distance: i32) -> Self {
        Self {
            initial: distance,
            normalised: distance,
            factor: 1024,
            maximum: distance,
            added: 0,
            last_step: 0,
            fill: 0,
            fixed: true,
        }
    }

    /// A stretchable gap: constructor maximum `maxStaffSpread`
    /// (`verticalgapdata.cpp:45-46`), then the calls of
    /// `pagelayout.cpp:669-684`, in their order.
    pub fn staff(actual: i32, new_system: bool, kind: BracketKind, spec: &PageSpec) -> Self {
        let mut gap = Self {
            maximum: spec.max_staff_spread,
            fixed: false,
            ..Self::fixed(actual)
        };
        if new_system {
            // `addSpaceBetweenSections` (`verticalgapdata.cpp:75-81`).
            gap.update_factor(spec.spread_system);
            gap.maximum = gap.normalise(spec.max_system_spread);
        }
        if kind.around_normal {
            gap.update_factor(spec.spread_square_bracket);
        }
        if kind.around_curly {
            gap.update_factor(spec.spread_curly_bracket);
        } else if kind.inside_curly {
            // `insideCurlyBracket` (`verticalgapdata.cpp:117-120`).
            gap.maximum = gap.normalise(spec.max_akkolade_distance);
        }
        gap
    }

    fn normalise(&self, length: i32) -> i32 {
        (i64::from(length) * 1024 / i64::from(self.factor)) as i32
    }

    /// `updateFactor` (`verticalgapdata.cpp:61-69`): the largest factor wins
    /// and the spacing is divided by it.
    fn update_factor(&mut self, factor: i32) {
        if self.fixed {
            return;
        }
        let factor = factor.max(self.factor);
        self.normalised =
            (i64::from(self.normalised) * i64::from(self.factor) / i64::from(factor)) as i32;
        self.factor = factor;
    }

    pub fn factor(&self) -> i32 {
        self.factor
    }

    /// `spacing()`, normalised (`verticalgapdata.cpp:136-139`).
    pub fn spacing(&self) -> i32 {
        self.normalised + self.added
    }

    /// Measured distance plus `actualAddedSpace`
    /// (`verticalgapdata.cpp:145-148`).
    pub fn distance(&self) -> i32 {
        self.initial + (i64::from(self.added) * i64::from(self.factor) / 1024) as i32
    }

    /// `isFixedHeight` (`verticalgapdata.cpp:177-180`).
    fn is_fixed(&self) -> bool {
        self.fixed || self.normalised == self.maximum
    }

    /// `addSpacing` (`verticalgapdata.cpp:154-171`). A spacing above the
    /// maximum is clamped and receives nothing; `distance` does not shrink.
    pub fn add(&mut self, mut step: i32) -> i32 {
        if self.fixed {
            return 0;
        }
        if self.normalised >= self.maximum {
            self.normalised = self.maximum;
            step = 0;
        } else if self.normalised + self.added + step >= self.maximum {
            step = self.maximum - self.normalised - self.added;
        }
        self.added += step;
        self.last_step = step;
        step
    }

    /// `undoLastAddSpacing` (`verticalgapdata.cpp:186-190`).
    pub fn undo_last_add(&mut self) {
        self.added -= self.last_step;
        self.last_step = 0;
    }

    /// `addFillSpacing` (`verticalgapdata.cpp:196-205`): `max_fill` caps the
    /// normalised space, so a gap may gain `max_fill * factor`.
    pub fn add_fill(&mut self, step: i32, max_fill: i32) -> i32 {
        let step = step.min(max_fill - self.fill);
        let added = self.add(step);
        self.fill += added;
        added
    }

    /// `sumStretchFactor` (`verticalgapdata.cpp:227-236`).
    pub fn sum_factors(gaps: &[Gap]) -> i32 {
        gaps.iter()
            .filter(|gap| !gap.is_fixed())
            .map(|gap| gap.factor)
            .sum()
    }

    /// `VerticalGapDataList::smallest(limit)` (`verticalgapdata.cpp:242-257`). `unit` is MuseScore's layout unit, in which `ceil` rounds.
    pub fn smallest(gaps: &[Gap], limit: Option<i32>, unit: i32) -> Option<i32> {
        let round = |length: i32| (length + unit - 1).div_euclid(unit);
        gaps.iter()
            .filter(|gap| !gap.is_fixed())
            .map(Gap::spacing)
            .filter(|&spacing| !limit.is_some_and(|limit| round(limit) == round(spacing)))
            .min()
    }
}

#[cfg(test)]
#[path = "vertical_gap_tests.rs"]
mod tests;
