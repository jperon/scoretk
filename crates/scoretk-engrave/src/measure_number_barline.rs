// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurenumberlayout.cpp:36-95,
// 156-223` (`MeasureNumberLayout::layoutMeasureNumber`, `refBarlineSegment`,
// `checkBarlineCollisions`) de MuseScore Studio, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Reference bar line and ink placement of measure numbers.
//!
//! The horizontal reference follows `MeasureNumberLayout::refBarlineSegment`
//! (`measurenumberlayout.cpp:156-179`), the ink anchoring
//! `layoutMeasureNumber` (`:86-92`) and the bar-line collision clearance
//! `checkBarlineCollisions` (`:181-223`). All coordinates are in 1/1024 sp.

use scoretk_core::model::AlignH;

use crate::atoms::{BarCode, MeasureAtom};
use crate::layout::{text_ink_bounds, SharedMeasure};
use crate::staffs::StaffInfo;
use crate::style::{SP, THIN_BARLINE_WIDTH};

/// A reference bar line, relative to the measure origin (`pageX` and width).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RefBarline {
    /// Left edge (`BarLine::pageX() - measure->pageX()`).
    pub left: i32,
    /// `barLineWidth` of the bar line, dots included for repeat signs.
    pub width: i32,
    /// `SegmentType::BeginBarLine`, which skips the `barLineSpan` test in
    /// `checkBarlineCollisions` (`measurenumberlayout.cpp:202`).
    pub begin: bool,
}

fn trailer_width(atom: &MeasureAtom) -> i32 {
    atom.trailer.map_or(0, |trailer| trailer.width)
}

/// Backward reference search: `refBarlineSegment`
/// (`measurenumberlayout.cpp:160-167`) for `alignToBarline` or `LEFT`.
///
/// `initial_barline` is the generated `BeginBarLine` (`createSystemBeginBarLine`,
/// `measurelayout.cpp:2843-2884`) at a system or frame start; `begin_bar` is
/// an explicit `SegmentType::BeginBarLine` of the measure.
pub(crate) fn backward_ref_barline(
    atom: &MeasureAtom,
    grid: &SharedMeasure,
    previous: Option<(&MeasureAtom, &SharedMeasure)>,
    has_header: bool,
    initial_barline: bool,
    start_repeat_left: Option<i32>,
    begin_bar: BarCode,
) -> Option<RefBarline> {
    // `BeginBarLine` is the first segment at tick 0. A system or frame start
    // creates one (`measurelayout.cpp:2846-2858`) at the measure origin.
    if begin_bar.0 != 0 {
        return Some(RefBarline {
            left: 0,
            width: crate::barline_width::width(begin_bar, &atom.bar_style),
            begin: true,
        });
    }
    if initial_barline {
        return Some(RefBarline {
            left: 0,
            width: THIN_BARLINE_WIDTH,
            begin: true,
        });
    }
    // `StartRepeatBarLine` is the first segment when no generated header
    // precedes it; the system header is laid out before the repeat segment
    // (`measurenumberlayout.cpp:161-166`, `horizontalspacing.cpp:1404-1417`).
    if !has_header && matches!(atom.start_bar.0, 4 | 6) {
        let left = if grid.lead > 0 {
            // Drawn after a frame at the measure's left edge shifted by the
            // same thin half width as `layout.rs`'s frame-start bar line.
            -THIN_BARLINE_WIDTH / 2
        } else {
            start_repeat_left.unwrap_or(0)
        };
        return Some(RefBarline {
            left,
            width: crate::barline_width::width(atom.start_bar, &atom.bar_style),
            begin: false,
        });
    }
    // Otherwise the previous measure's end bar line, in the same system.
    // `end_width` is zero when a plain end bar line was disabled for the next
    // measure's start repeat (`createEndBarLines`,
    // `measurelayout.cpp:1654-1680`).
    if let Some((previous_atom, previous_grid)) = previous {
        let width = crate::barline_width::end_width(
            previous_atom.end_bar,
            atom.start_bar,
            &previous_atom.bar_style,
        );
        if width > 0 {
            return Some(RefBarline {
                left: -(grid.lead + previous_grid.bar),
                width,
                begin: false,
            });
        }
    }
    None
}

/// Forward reference search: `refBarlineSegment`
/// (`measurenumberlayout.cpp:168-175`) for `HCENTER`/`RIGHT` without
/// `alignToBarline`. Only `RIGHT` uses the result.
///
/// `first_cr_segment` is the source segment index of the first chord/rest;
/// `next` is the following measure of the same system when its start repeat
/// replaces the disabled end bar line (`measurelayout.cpp:1654-1680`).
pub(crate) fn forward_ref_barline(
    atom: &MeasureAtom,
    grid: &SharedMeasure,
    first_cr_segment: Option<u16>,
    next: Option<(&MeasureAtom, &SharedMeasure)>,
) -> Option<RefBarline> {
    let first_cr = first_cr_segment?;
    // First explicit mid-measure bar line after the first chord/rest.
    if let Some(&(segment, code, _)) = atom
        .mid_bars
        .iter()
        .filter(|(segment, _, _)| *segment > first_cr)
        .min_by_key(|(segment, _, _)| *segment)
    {
        let left = grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
        let width = crate::barline_width::width(code, &atom.bar_style);
        if width > 0 {
            return Some(RefBarline {
                left,
                width,
                begin: false,
            });
        }
    }
    if let Some((next_atom, _)) = next {
        if atom.end_bar.0 == 1 && next_atom.start_bar.0 == 4 && next_atom.frame_lead == 0 {
            // The plain end bar was disabled; the next measure's
            // `StartRepeatBarLine` sits at the same tick.
            let width = crate::barline_width::width(next_atom.start_bar, &next_atom.bar_style);
            return Some(RefBarline {
                left: grid.end() - trailer_width(atom),
                width,
                begin: false,
            });
        }
    }
    let width = crate::barline_width::width(atom.end_bar, &atom.bar_style);
    if width == 0 {
        return None;
    }
    Some(RefBarline {
        left: grid.end() - trailer_width(atom) - width,
        width,
        begin: false,
    })
}

/// Horizontal pen position whose ink edge is anchored at `anchor`:
/// `layoutMeasureNumber` (`measurenumberlayout.cpp:86-92`) moves the text by
/// `-itemBBox.left()`, `-0.5 * (right + left)` or `-itemBBox.right()`.
pub(crate) fn ink_pen_x(
    text: &str,
    em: i32,
    italic: bool,
    h_placement: AlignH,
    anchor: i32,
) -> i32 {
    let (ink_left, ink_right) = text_ink_bounds(text, em, false, italic);
    match h_placement {
        AlignH::Left => anchor - ink_left,
        AlignH::HCenter => anchor - (ink_left + ink_right) / 2,
        AlignH::Right | AlignH::Justify => anchor - ink_right,
    }
}

/// `checkBarlineCollisions` (`measurenumberlayout.cpp:181-223`): keeps a
/// measure number on a spanned staff clear of the vertical bar line by
/// `0.25 sp` (`:201`). `anchor` is the ink edge selected by `h_placement`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn clear_barline(
    anchor: &mut i32,
    barline: Option<&RefBarline>,
    measure_x: i32,
    h_placement: AlignH,
    below: bool,
    position: usize,
    staffs: &[StaffInfo],
    visible: &[usize],
) {
    if h_placement == AlignH::HCenter {
        return;
    }
    // `getProperty(Pid::PLACEMENT) == ABOVE` selects the previous visible
    // staff; otherwise the item's own staff (`:192-196`). `below` is the
    // actual placement, which already accounts for `isSystemObjectBelowBottomStaff`.
    let barline_position = if below {
        Some(position)
    } else {
        position.checked_sub(1)
    };
    let Some(barline_position) = barline_position else {
        return;
    };
    let Some(&staff_index) = visible.get(barline_position) else {
        return;
    };
    let Some(staff) = staffs.get(staff_index) else {
        return;
    };
    let Some(barline) = barline else {
        return;
    };
    if !barline.begin && !staff.bar_line_span {
        return;
    }
    if staff.lines == 0 {
        return;
    }
    let min_distance = SP / 4;
    let bar_left = measure_x + barline.left;
    if h_placement == AlignH::Left {
        let minimum = bar_left + barline.width + min_distance;
        if minimum > *anchor {
            *anchor = minimum;
        }
    } else {
        let maximum = bar_left - min_distance;
        if maximum < *anchor {
            *anchor = maximum;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::SharedMeasure;

    fn grid(bar: i32) -> SharedMeasure {
        SharedMeasure {
            bases: alloc::vec![0],
            xs: alloc::vec![0, 10 * SP],
            bar,
            lead: 0,
        }
    }

    fn atom(start_bar: u8, end_bar: u8) -> MeasureAtom {
        MeasureAtom {
            start_bar: BarCode(start_bar),
            end_bar: BarCode(end_bar),
            ..MeasureAtom::default()
        }
    }

    #[test]
    fn backward_uses_previous_end_bar_line_same_system() {
        let previous = atom(1, 1);
        let current = atom(1, 1);
        let previous_grid = grid(crate::barline_width::width(BarCode(1), &Default::default()));
        let current_grid = grid(crate::barline_width::width(BarCode(1), &Default::default()));
        let reference = backward_ref_barline(
            &current,
            &current_grid,
            Some((&previous, &previous_grid)),
            false,
            false,
            None,
            BarCode(0),
        )
        .expect("previous bar line");
        assert_eq!(reference.left, -previous_grid.bar);
        assert_eq!(
            reference.width,
            crate::barline_width::width(BarCode(1), &Default::default())
        );
    }

    #[test]
    fn backward_uses_own_start_repeat_and_generated_begin_bar_line() {
        let current = atom(4, 1);
        let current_grid = grid(0);
        let reference = backward_ref_barline(
            &current,
            &current_grid,
            None,
            false,
            false,
            None,
            BarCode(0),
        )
        .expect("start repeat");
        assert_eq!(reference.left, 0);
        assert_eq!(
            reference.width,
            crate::barline_width::width(BarCode(4), &Default::default())
        );
        let begin =
            backward_ref_barline(&current, &current_grid, None, true, true, None, BarCode(0))
                .expect("begin bar line");
        assert!(begin.begin);
        assert_eq!(begin.left, 0);
        assert_eq!(begin.width, THIN_BARLINE_WIDTH);
    }

    #[test]
    fn forward_finds_next_start_repeat_when_plain_end_is_merged() {
        let current = atom(1, 1);
        let next = atom(4, 1);
        let mut current_grid = grid(crate::barline_width::width(BarCode(1), &Default::default()));
        current_grid.bar = 0;
        let reference =
            forward_ref_barline(&current, &current_grid, Some(0), Some((&next, &grid(0))))
                .expect("next start repeat");
        assert_eq!(reference.left, current_grid.end());
        assert_eq!(
            reference.width,
            crate::barline_width::width(BarCode(4), &Default::default())
        );
    }

    #[test]
    fn ink_pen_anchors_the_ink_box() {
        let text = "2";
        let em = 1638;
        let (left, right) = text_ink_bounds(text, em, false, true);
        assert_eq!(ink_pen_x(text, em, true, AlignH::Left, 100), 100 - left);
        assert_eq!(
            ink_pen_x(text, em, true, AlignH::HCenter, 100),
            100 - (left + right) / 2
        );
        assert_eq!(ink_pen_x(text, em, true, AlignH::Right, 100), 100 - right);
    }

    #[test]
    fn collision_clears_a_spanned_barline_only() {
        let staff = |bar_line_span| StaffInfo {
            index: 0,
            lines: 5,
            part: 0,
            long_name: alloc::string::String::new(),
            short_name: alloc::string::String::new(),
            instrument_names: alloc::vec::Vec::new(),
            brackets: alloc::vec::Vec::new(),
            bar_line_span,
            merge_matching_rests: false,
            mag: 1024,
        };
        let barline = RefBarline {
            left: 0,
            width: 184,
            begin: false,
        };
        // Number above the second staff sees staff 0's bar line.
        let mut anchor = 0;
        clear_barline(
            &mut anchor,
            Some(&barline),
            1000,
            AlignH::Left,
            false,
            1,
            &[staff(true), staff(false)],
            &[0, 1],
        );
        assert_eq!(anchor, 1000 + 184 + SP / 4);
        // Without a bar line span, nothing moves.
        let mut anchor = 0;
        clear_barline(
            &mut anchor,
            Some(&barline),
            1000,
            AlignH::Left,
            false,
            1,
            &[staff(false), staff(false)],
            &[0, 1],
        );
        assert_eq!(anchor, 0);
    }
}
