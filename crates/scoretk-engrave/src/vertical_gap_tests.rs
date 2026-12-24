// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Tests of the port of `verticalgapdata.cpp` and `pagelayout.cpp:628-697`.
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

use super::*;
use crate::style::SP;
use alloc::string::String;
use alloc::vec;
use scoretk_core::model::StaffBracket;

fn staff(index: usize, brackets: &[(i8, usize)]) -> StaffInfo {
    StaffInfo {
        index,
        lines: 5,
        part: 0,
        long_name: String::new(),
        short_name: String::new(),
        instrument_names: Vec::new(),
        brackets: brackets
            .iter()
            .map(|&(kind, span)| StaffBracket {
                kind,
                span,
                visible: true,
            })
            .collect(),
        bar_line_span: false,
        merge_matching_rests: false,
        mag: 1024,
    }
}

fn kind(around_normal: bool, around_curly: bool, inside_curly: bool) -> BracketKind {
    BracketKind {
        around_normal,
        around_curly,
        inside_curly,
    }
}

#[test]
fn the_factor_divides_the_spacing_and_scales_what_is_added() {
    // `verticalgapdata.cpp:67, 147`: 8.5 / 2.5 = 3.4, plus 6 (fill cap)
    // gives 8.5 + 6 * 2.5 = 23.5.
    let spec = PageSpec::default();
    let mut gap = Gap::staff(17 * SP / 2, true, BracketKind::default(), &spec);
    assert_eq!(gap.spacing(), 17 * SP / 2 * 1024 / 2560);
    assert_eq!(gap.distance(), 17 * SP / 2);
    gap.add_fill(100 * SP, 6 * SP);
    assert_eq!(gap.distance(), 47 * SP / 2);
}

#[test]
fn the_largest_factor_wins() {
    // `verticalgapdata.cpp:66`: `max(factor, m_factor)`.
    let spec = PageSpec::default();
    let gap = Gap::staff(10 * SP, true, kind(true, true, false), &spec);
    assert_eq!(gap.factor(), spec.spread_system);
}

#[test]
fn only_the_section_and_brace_maxima_are_divided() {
    // `verticalgapdata.cpp:45-46, 77-80, 119`.
    let spec = PageSpec::default();
    let section = Gap::staff(SP, true, BracketKind::default(), &spec);
    assert_eq!(section.maximum, spec.max_system_spread * 1024 / 2560);
    let square = Gap::staff(SP, false, kind(true, false, false), &spec);
    assert_eq!(square.maximum, spec.max_staff_spread);
    assert_eq!(square.factor, spec.spread_square_bracket);
    let inside = Gap::staff(SP, false, kind(false, false, true), &spec);
    assert_eq!(inside.maximum, spec.max_akkolade_distance);
    assert_eq!(inside.factor, 1024);
}

#[test]
fn a_spacing_over_the_maximum_is_never_shrunk() {
    // `verticalgapdata.cpp:159-161`.
    let spec = PageSpec::default();
    let mut gap = Gap::staff(30 * SP, false, BracketKind::default(), &spec);
    assert_eq!(gap.add(SP), 0);
    assert_eq!(gap.distance(), 30 * SP);
    assert_eq!(Gap::sum_factors(&[gap]), 0);
}

#[test]
fn the_smallest_rounds_to_the_layout_unit_not_to_the_staff_space() {
    // `verticalgapdata.cpp:249`: `ceil` in layout units.
    let spec = PageSpec::default();
    let gaps = [
        Gap::staff(3 * SP + 10, false, BracketKind::default(), &spec),
        Gap::staff(3 * SP + 500, false, BracketKind::default(), &spec),
    ];
    assert_eq!(
        Gap::smallest(&gaps, Some(3 * SP + 10), 41),
        Some(3 * SP + 500)
    );
}

#[test]
fn a_bracket_opens_then_closes_and_braces_have_an_inside() {
    // `pagelayout.cpp:649-684`: brace on staves 0-1, staff 2 after it.
    let staffs = [staff(0, &[(1, 2)]), staff(1, &[]), staff(2, &[])];
    let kinds = BracketSpacing::default().system(&staffs, &[0, 1, 2], 3);
    assert_eq!(
        kinds,
        vec![
            kind(false, true, false),
            kind(false, false, true),
            kind(false, true, false)
        ]
    );
}

#[test]
fn line_and_square_brackets_do_not_spread() {
    // `pagelayout.cpp:651-659`: only `NORMAL` and `BRACE`.
    let staffs = [staff(0, &[(2, 2), (3, 2)]), staff(1, &[])];
    let kinds = BracketSpacing::default().system(&staffs, &[0, 1], 2);
    assert_eq!(kinds, vec![BracketKind::default(); 2]);
}

#[test]
fn a_hidden_staff_hands_its_flag_to_the_next_visible_one() {
    // `pagelayout.cpp:649-663`: the flags are set before `show()` is tested.
    let staffs = [staff(0, &[]), staff(1, &[(0, 1)]), staff(2, &[])];
    let kinds = BracketSpacing::default().system(&staffs, &[0, 2], 2);
    assert_eq!(kinds[1], kind(true, false, false));
}

#[test]
fn a_bracket_is_transferred_to_the_next_system_unless_a_frame_intervenes() {
    // `pagelayout.cpp:635-636, 696-697`: `end >= 0`, wherever it ends.
    let staffs = [staff(0, &[]), staff(1, &[(0, 1)]), staff(2, &[])];
    let mut spacing = BracketSpacing::default();
    spacing.system(&staffs, &[0, 1, 2], 3);
    assert!(spacing.system(&staffs, &[0, 1, 2], 3)[0].around_normal);
    spacing.frame();
    assert!(!spacing.system(&staffs, &[0, 1, 2], 3)[0].around_normal);
}
