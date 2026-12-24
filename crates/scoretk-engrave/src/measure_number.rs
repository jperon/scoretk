// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/measure.cpp:556-625`
// (`Measure::showMeasureNumberInAutoMode`, `showMeasureNumberOnStaff`,
// `showMeasureNumber`), `rendering/score/measurelayout.cpp:1323-1353`
// (`MeasureLayout::layoutMeasureNumber`) and
// `rendering/score/measurenumberlayout.cpp:33-118`
// (`MeasureNumberLayout::layoutMeasureNumber`, `layoutMeasureNumberBase`,
// `refBarlineSegment`) of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C)
// MuseScore Limited and others, modified (rewritten in Rust) in 2026.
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

//! Measure numbers selected and placed from style rules.
//!
//! The selection follows `Measure::showMeasureNumber` (`measure.cpp:615-625`):
//! `AUTO` evaluates the style (`showMeasureNumber`, `showMeasureNumberOne`,
//! `measureNumberInterval`, `measureNumberSystem`), while a measure can force
//! `SHOW` or `HIDE` with `<measureNumberMode>`. Positions follow
//! `MeasureNumberLayout` (`measurenumberlayout.cpp:33-118`).

use alloc::format;
use alloc::vec::Vec;

use scoretk_core::model::{AlignH, MeasureNumberMode, MeasureNumberPlacement};

use crate::atoms::{Atom, AtomKind, MeasureAtom};
use crate::breaking::SystemPlan;
use crate::display::{DisplayList, ItemKind};
use crate::layout::{
    measure_header_end, place_text_kind_styled, shared_event_x, PageSpec, SharedMeasure,
};
use crate::staffs::StaffInfo;
use crate::style::{MEASURE_NUMBER_FONT_SIZE, SP, STAFF_HEIGHT};

/// Whether `Measure::showMeasureNumber()` is true for `atom` at `index` in
/// the score's measure atoms (`measure.cpp:615-625`).
pub(crate) fn should_show(
    atom: &MeasureAtom,
    index: usize,
    atoms: &[MeasureAtom],
    spec: &PageSpec,
    system_first: usize,
) -> bool {
    match atom.measure_number_mode {
        MeasureNumberMode::Show => true,
        MeasureNumberMode::Hide => false,
        MeasureNumberMode::Auto => {
            // `Measure::showMeasureNumberInAutoMode` (`measure.cpp:560-599`).
            if !spec.show_measure_number {
                return false;
            }
            // `if (irregular()) return false;`: the `<irregular>` flag is
            // the model's `exclude_from_numbering`.
            if atom.exclude_from_numbering {
                return false;
            }
            let interval = spec.measure_number_interval;
            let prev = index
                .checked_sub(1)
                .and_then(|previous| atoms.get(previous).map(|atom| (previous, atom)));
            // `Measure::isFirstInSection` is true for the score's first
            // measure or after a section break (`measure.cpp:2137-2147`).
            // A synthetic one-atom excerpt with a non-zero `Measure::no()`
            // stands for a later system, so it is not treated as measure 1.
            let is_first_in_section = |i: usize| {
                if i == 0 {
                    atom.numbering == 0
                } else {
                    atoms
                        .get(i - 1)
                        .is_some_and(|previous| previous.section_break)
                }
            };
            let prev_first_in_section = prev.is_some_and(|(p, previous)| {
                if p == 0 {
                    previous.numbering == 0
                } else {
                    atoms
                        .get(p - 1)
                        .is_some_and(|earlier| earlier.section_break)
                }
            });
            if is_first_in_section(index) {
                return spec.show_measure_number_one;
            }
            if !spec.measure_number_system
                && interval != 1
                && prev.is_some_and(|(_, previous)| previous.exclude_from_numbering)
                && prev_first_in_section
            {
                return spec.show_measure_number_one;
            }
            if spec.measure_number_system {
                let is_first_in_system = index == system_first;
                return is_first_in_system
                    || prev.is_some_and(|(p, previous)| {
                        previous.exclude_from_numbering && p == system_first
                    });
            }
            if interval == 1 {
                return true;
            }
            if interval <= 0 {
                return false;
            }
            // `((no() + 1) % interval) == (showOne ? 1 : 0)` (`:597`).
            let number = atom.numbering.saturating_add(1);
            number % interval == i32::from(spec.show_measure_number_one)
        }
    }
}

/// Context needed to place one system's measure numbers.
pub(crate) struct MeasureNumberLayout<'a> {
    pub atoms: &'a [MeasureAtom],
    pub system: &'a SystemPlan,
    pub grids: &'a [SharedMeasure],
    pub spec: &'a PageSpec,
    pub staffs: &'a [StaffInfo],
    pub visible: &'a [usize],
    pub left: i32,
    pub sy: i32,
}

/// Places the measure numbers of one system. Called before the staves so they
/// join the first staff's north skyline, as `layoutSystemElements`
/// (`systemlayout.cpp:1280-1287`) adds them before directions.
pub(crate) fn place_system(out: &mut DisplayList, ctx: &MeasureNumberLayout<'_>) {
    let spec = ctx.spec;
    let em = crate::layout::text_font_em(
        spec,
        MEASURE_NUMBER_FONT_SIZE,
        spec.measure_number_font_spatium_dependent,
    );
    let align = match spec.measure_number_h_placement {
        AlignH::Left => 0,
        AlignH::HCenter => 1,
        AlignH::Right | AlignH::Justify => 2,
    };
    let mut measure_x = ctx.left;
    for (mi, grid) in ctx.grids.iter().enumerate() {
        // Room of the horizontal frames before the measure.
        measure_x += grid.lead;
        let index = ctx.system.first + mi;
        let Some(atom) = ctx.atoms.get(index) else {
            break;
        };
        if should_show(atom, index, ctx.atoms, spec, ctx.system.first) {
            let label = format!("{}", atom.numbering.saturating_add(1));
            let anchor = horizontal_anchor(atom, ctx, grid, measure_x);
            for (position, below) in target_staves(spec, ctx.visible) {
                let staff_top =
                    ctx.sy + ctx.system.staff_offsets.get(position).copied().unwrap_or(0);
                let info = ctx.visible.get(position).and_then(|&i| ctx.staffs.get(i));
                let lines = info.map_or(5, |staff| staff.lines);
                let staff_height = info.map_or(STAFF_HEIGHT, StaffInfo::height);
                let y = if below {
                    // `layoutMeasureNumberBase` (`measurenumberlayout.cpp:128-149`):
                    // below, the baseline is at staff height plus the glyph
                    // box and `measureNumberPosBelow` (2 sp). `lines == 1`
                    // adds 2 spatia (`:132-136`).
                    staff_top
                        + staff_height
                        + spec.measure_number_pos_below
                        + if lines == 1 { 2 * SP } else { 0 }
                } else {
                    // Above, the baseline carries `measureNumberPosAbove`
                    // (-2 sp); the engraver's calibrated top anchor is one
                    // spatium higher, which keeps the existing default output
                    // byte-identical (`-3 sp` at the default -2 sp).
                    staff_top + spec.measure_number_pos_above - SP
                        + if lines == 1 { -2 * SP } else { 0 }
                };
                place_text_kind_styled(
                    out,
                    ItemKind::Text,
                    &label,
                    anchor,
                    y,
                    em,
                    false,
                    spec.measure_number_font_italic,
                    align,
                    1024,
                );
            }
        }
        measure_x += grid.end();
    }
}

/// `(visible-staff position, placed below)` for `shouldShowMeasureNumbers`
/// (`staff.cpp:235-253`) and `MeasureNumberPlacement`.
fn target_staves(spec: &PageSpec, visible: &[usize]) -> Vec<(usize, bool)> {
    if visible.is_empty() {
        return Vec::new();
    }
    match spec.measure_number_placement_mode {
        MeasureNumberPlacement::AboveSystem | MeasureNumberPlacement::OnSystemObjectStaves => {
            // Staff::shouldShowMeasureNumbers returns only the first staff
            // (system object staves' per-staff flag is not modelled).
            alloc::vec![(0, false)]
        }
        MeasureNumberPlacement::BelowSystem => {
            // `MeasureNumber::isSystemObjectBelowBottomStaff`
            // (`measurenumber.cpp:62-66`) forces placement below the last
            // visible staff.
            alloc::vec![(visible.len() - 1, true)]
        }
        MeasureNumberPlacement::OnAllStaves => (0..visible.len())
            .map(|position| (position, spec.measure_number_below))
            .collect(),
    }
}

/// Horizontal anchor in page coordinates (`measurenumberlayout.cpp:46-93`).
///
/// The explicit measure-start bar line that `refBarlineSegment` searches is
/// not modelled in the atom grid, so its absence takes the C++ fallback
/// (`setPosX(0)` when aligning to the bar line, the measure start/end pair of
/// `getMeasureStartEndPos` otherwise).
fn horizontal_anchor(
    atom: &MeasureAtom,
    ctx: &MeasureNumberLayout<'_>,
    grid: &SharedMeasure,
    measure_x: i32,
) -> i32 {
    let spec = ctx.spec;
    if spec.measure_number_align_to_barline {
        return measure_x;
    }
    let h = spec.measure_number_h_placement;
    let events: Vec<(i32, &Atom)> = atom
        .events
        .iter()
        .map(|event| (shared_event_x(event, grid, measure_x), event))
        .collect();
    let header_end = measure_header_end(
        atom,
        &events,
        0,
        measure_x,
        &crate::header_layout::HeaderStyle::from_page(spec),
    );
    let first_cr = events.iter().find(|(_, event)| {
        matches!(
            event.kind,
            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
        )
    });
    let has_header = atom
        .events
        .iter()
        .take_while(|event| {
            !matches!(
                event.kind,
                AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
            )
        })
        .any(|event| {
            matches!(
                event.kind,
                AtomKind::Clef { .. } | AtomKind::KeySig { .. } | AtomKind::TimeSig { .. }
            )
        });
    match h {
        AlignH::Left => {
            if has_header {
                first_cr.map(|(x, _)| *x).unwrap_or_else(|| header_end)
            } else {
                measure_x
            }
        }
        AlignH::HCenter => {
            let x1 = if has_header {
                header_end - measure_x
            } else {
                0
            };
            let x2 = match first_cr {
                Some((_, event)) => grid
                    .xs
                    .get(usize::from(event.segment) + 1)
                    .copied()
                    .unwrap_or(grid.end() - grid.bar),
                None => grid.end() - grid.bar,
            };
            measure_x + (x1 + x2) / 2
        }
        AlignH::Right | AlignH::Justify => {
            let x2 = match first_cr {
                Some((_, event)) => grid
                    .xs
                    .get(usize::from(event.segment) + 1)
                    .copied()
                    .unwrap_or(grid.end() - grid.bar),
                None => grid.end() - grid.bar,
            };
            measure_x + x2
        }
    }
}
