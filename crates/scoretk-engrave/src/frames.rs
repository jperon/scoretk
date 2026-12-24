// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/box.cpp`,
// `engraving/rendering/score/horizontalspacing.cpp` et `systemlayout.cpp` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Horizontal frames (`<HBox>`): room taken between measures.
//!
//! A frame takes its width as it is, never stretched
//! (`computeSpacingForFullSystem`, `horizontalspacing.cpp:66-100`;
//! `justifySystem`, `:185-225`). A frame carrying a layout break closes the
//! system of the preceding measure (`systemlayout.cpp:165-263`); any other
//! frame is a measure base of its own, placed by the breaking pass.

use crate::atoms::MeasureAtom;
use crate::breaking::SystemPlan;
use crate::display::DisplayList;
use crate::layout::SharedMeasure;
use crate::staffs::StaffInfo;
use alloc::vec::Vec;
use scoretk_core::model::Score;

fn units(sp: f64) -> i32 {
    // `HBox::computeMinWidth` (`box.cpp:71-74`), in score spatium.
    (sp * f64::from(crate::style::SP) + 0.5) as i32
}

/// Records on `atom` the frames around the measures it stands for: `first` is
/// its first model measure and `next` the model measure of the following atom,
/// `None` for the last one.
pub(crate) fn attach(score: &Score, atom: &mut MeasureAtom, first: usize, next: Option<usize>) {
    let count = score.measures.len();
    crate::vertical_frames::attach(score, atom, next);
    for frame in &score.engraving.horizontal_frames {
        let width = units(frame.total_width());
        // A break before the very first measure has no system to close.
        let closes = frame.ends_system() && frame.measure > 0;
        if frame.measure == first && !closes {
            atom.frame_before += width;
            atom.frame_header |= frame.create_system_header;
        }
        let follows = match next {
            Some(next) => closes && frame.measure == next,
            // Every frame after the last measure stays with it.
            None => frame.measure > first && frame.measure <= count,
        };
        if follows {
            // Alone after a vertical frame, the box makes a system without
            // measures, which is not engraved: only its breaks are kept.
            if !(closes && frame.after_vertical_frame) {
                atom.frame_after += width;
            }
            // Placed on its own after the frames, the box carries its page
            // break itself.
            let alone =
                closes && frame.after_vertical_frame && crate::vertical_frames::active(score);
            atom.page_break |= frame.page_break && !alone;
            atom.line_break |= frame.line_break || frame.page_break;
        }
    }
}

/// Horizontal runs of the staff lines of a system from `left` to `right`:
/// lines belong to measures, so there are none under a frame.
pub(crate) fn staff_runs(grids: &[SharedMeasure], left: i32, right: i32) -> Vec<(i32, i32)> {
    let mut runs = Vec::new();
    let mut start = left;
    let mut x = left;
    for grid in grids {
        if grid.lead > 0 {
            if x.min(right) > start {
                runs.push((start, x.min(right)));
            }
            start = x + grid.lead;
        }
        x += grid.lead + grid.end();
    }
    if right > start {
        runs.push((start, right));
    }
    runs
}

/// Decorations drawn again after a frame standing inside a system: the initial
/// bar line in front of every measure following an `HBox`
/// (`MeasureLayout::createSystemBeginBarLine`, `systemlayout.cpp:2186`) and,
/// when the frame asks for a system header, the brackets
/// (`SystemLayout::addBrackets`, `systemlayout.cpp:420-442, 2326-2365`).
#[allow(clippy::too_many_arguments)] // page-local helper: the system geometry
pub(crate) fn place_restart_decor(
    out: &mut DisplayList,
    atoms: &[Vec<MeasureAtom>],
    system: &SystemPlan,
    staffs: &[StaffInfo],
    visible: &[usize],
    decor: &SystemPlan,
    grids: &[SharedMeasure],
    left: i32,
) {
    let mut x = left;
    for (measure, grid) in grids.iter().enumerate() {
        x += grid.lead;
        if measure > 0 && grid.lead > 0 {
            if atoms[0][system.first + measure].frame_header {
                crate::decor::place_brackets(out, staffs, visible, decor, x);
            }
            crate::decor::place_initial_barline(out, staffs, visible, decor, x);
        }
        x += grid.end();
    }
}
