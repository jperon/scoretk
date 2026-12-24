// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/pagelayout.cpp:614-820`
// (`PageLayout::distributeStaves`),
// `src/engraving/rendering/score/verticalgapdata.cpp:33-232`
// (`VerticalGapData`, `VerticalGapDataList`),
// `src/engraving/rendering/score/systemlayout.cpp:2485-2581, 2900-2989`
// (skyline distances between staves and systems) and
// `src/engraving/infrastructure/skyline.cpp:198-216` (`Skyline::minDistance`)
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited
// and others, modified (rewritten in Rust) in 2026: gaps are plain
// fixed-point numbers, with no `System*`, `SysStaff*` or item graph.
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

//! Vertical justification of one page (`enableVerticalSpread`, the default
//! in 4.7.4). MuseScore's `layoutPage` leaves the distances untouched when
//! spreading is enabled and calls `distributeStaves` instead
//! (`pagelayout.cpp:549-558`): the gaps above every staff are equalised
//! according to their stretch factor, then the remaining page space is
//! distributed up to `maxPageFillSpread`.

use alloc::vec::Vec;

use crate::breaking::SystemPlan;
use crate::layout::PageSpec;
use crate::skyline::Skyline;
use crate::staffs::{staff_gap, StaffInfo};
use crate::style::STAFF_HEIGHT;

/// One gap above a staff. Values are 1/1024 staff space; factors are also
/// fixed point (1024 = 1.0), as are the maximum spacings.
#[derive(Clone, Copy, Debug)]
struct Gap {
    /// Distance from the bottom line of the preceding staff to the top line
    /// of this staff, before spreading.
    normalised: i32,
    /// `spreadSystem`, `spreadSquareBracket` or `spreadCurlyBracket`.
    factor: i32,
    /// Maximum normalised spacing (`maxSystemSpread`, `maxStaffSpread`,
    /// `maxAkkoladeDistance`), divided by the factor as in
    /// `verticalgapdata.cpp:80-84, 114-128`.
    maximum: i32,
    /// Space already added, in normalised units.
    added: i32,
    /// Last step, to be able to undo it (`verticalgapdata.cpp:180-186`).
    last_step: i32,
    /// Space added by the final fill pass, in actual units.
    fill: i32,
    fixed: bool,
}

impl Gap {
    fn spacing(&self) -> i32 {
        self.normalised + self.added
    }

    /// `VerticalGapData::isFixedHeight` (`verticalgapdata.cpp:177-180`): a
    /// gap at or above its maximum cannot grow. A skyline-forced gap may be
    /// larger than the nominal maximum; it must not be shrunk back to it.
    fn is_fixed(&self) -> bool {
        self.fixed || self.normalised >= self.maximum
    }

    fn add(&mut self, step: i32) -> i32 {
        if self.is_fixed() {
            return 0;
        }
        let mut step = step;
        if self.normalised + self.added + step >= self.maximum {
            step = self.maximum - self.normalised - self.added;
        }
        self.added += step;
        self.last_step = step;
        step
    }

    /// Full distance in staff spaces: the initial spacing is unchanged,
    /// only the added space is scaled by the stretch factor
    /// (`verticalgapdata.cpp:143-147`).
    fn distance(&self) -> i32 {
        self.normalised + self.added * self.factor / 1024
    }

    fn sum_factors(gaps: &[Gap]) -> i32 {
        gaps.iter()
            .filter(|gap| !gap.is_fixed())
            .map(|gap| gap.factor)
            .sum()
    }

    /// `VerticalGapDataList::smallest(limit)` (`verticalgapdata.cpp:227-241`).
    fn smallest(gaps: &[Gap], limit: i32) -> i32 {
        let mut best: Option<i32> = None;
        for gap in gaps {
            if gap.is_fixed() || (limit + 1023) / 1024 == (gap.spacing() + 1023) / 1024 {
                continue;
            }
            best = Some(best.map_or(gap.spacing(), |value| value.min(gap.spacing())));
        }
        best.unwrap_or(0)
    }
}

/// Gaps above the staves of one page, in visual order.
fn page_gaps(
    systems: &[SystemPlan],
    staffs: &[StaffInfo],
    spec: &PageSpec,
    page: usize,
) -> Vec<Gap> {
    let mut gaps = Vec::new();
    let on_page: Vec<&SystemPlan> = systems
        .iter()
        .filter(|system| system.page == page)
        .collect();
    for (index, system) in on_page.iter().enumerate() {
        // Gaps and brackets follow the visible staves, as in MuseScore's
        // `visibleStaves` loop (`systemlayout.cpp:2472-2483, 2499-2579`).
        for position in 0..system.staff_offsets.len() {
            if index == 0 && position == 0 {
                // `VerticalGapData` for the first staff on a page has
                // `m_fixedHeight` set (`pagelayout.cpp:629,179`,
                // `verticalgapdata.cpp:35-39`).
                let fixed = if page == 0 && spec.title_frame_height > 0 {
                    spec.frame_system_distance
                } else {
                    spec.staff_upper_border
                };
                gaps.push(Gap {
                    normalised: fixed,
                    factor: 1024,
                    maximum: fixed,
                    added: 0,
                    last_step: 0,
                    fill: 0,
                    fixed: true,
                });
                continue;
            }
            if position == 0 {
                let here = systems
                    .iter()
                    .position(|other| core::ptr::eq(other, *system));
                if here.is_some_and(|here| crate::vertical_frames::separated(spec, systems, here)) {
                    let previous = on_page[index - 1];
                    let distance = system.y - previous.y - previous.height;
                    gaps.push(Gap {
                        normalised: distance,
                        factor: 1024,
                        maximum: distance,
                        added: 0,
                        last_step: 0,
                        fill: 0,
                        fixed: true,
                    });
                    continue;
                }
            }
            let bracket = crate::decor::bracket_at(staffs, &system.visible_staves, position);
            // The gap is the *measured* one, after the skyline pass. Spreading
            // only ever adds space: a skyline-forced distance is never shrunk
            // back to the nominal style distance (`verticalgapdata.cpp:35-54`).
            let (normalised, factor, maximum) = if position == 0 {
                let previous = on_page[index - 1];
                (
                    system.y - previous.y - previous.height,
                    spec.spread_system,
                    spec.max_system_spread * 1024 / spec.spread_system.max(1),
                )
            } else {
                let (factor, max_spacing) = match bracket {
                    Some((1, _)) => (
                        spec.spread_curly_bracket,
                        spec.max_akkolade_distance.min(spec.max_staff_spread),
                    ),
                    Some((0 | 3, _)) => (spec.spread_square_bracket, spec.max_staff_spread),
                    _ => (1024, spec.max_staff_spread),
                };
                // The gap runs from the previous *visible* staff's bottom
                // line: a reduced staff is shorter than `STAFF_HEIGHT`, so the
                // distance between the two top lines would overstate it.
                let previous_height = system
                    .visible_staves
                    .get(position - 1)
                    .copied()
                    .and_then(|index| staffs.get(index))
                    .map_or(STAFF_HEIGHT, StaffInfo::height);
                (
                    system.staff_offsets[position]
                        - system.staff_offsets[position - 1]
                        - previous_height,
                    factor,
                    max_spacing * 1024 / factor.max(1),
                )
            };
            gaps.push(Gap {
                normalised,
                factor,
                maximum,
                added: 0,
                last_step: 0,
                fill: 0,
                fixed: false,
            });
        }
    }
    gaps
}

/// Frame entries that `PageLayout::distributeStaves` pushes into `vgdl` on
/// `page` but that this model does not hold as `Gap`s: one fixed entry per
/// vertical frame system (`pagelayout.cpp:628-634`; `addSpaceAroundVBox` sets
/// `m_fixedHeight`, `verticalgapdata.cpp:83-91`), and the leading title frame
/// when it is kept as `title_frame_height` instead of a `VerticalFrame`
/// (`credits.rs`). Screen pages keep their historical layout.
fn frame_entries(systems: &[SystemPlan], spec: &PageSpec, page: usize) -> usize {
    let title = usize::from(!spec.screen && page == 0 && spec.title_frame_height > 0);
    title + crate::vertical_frames::frames_on_page(spec, systems, page)
}

/// // Port of `PageLayout::distributeStaves` (`pagelayout.cpp:697-790`):
/// equalise the smallest gaps first, then spend the remaining page space in
/// bounded fill steps. `frame_entries` counts the fixed frame entries that
/// only enter `vgdl.size()` (`pagelayout.cpp:761`).
fn spread(gaps: &mut [Gap], mut remaining: i32, spec: &PageSpec, frame_entries: usize) {
    if remaining <= 0 || !spec.enable_vertical_spread {
        return;
    }
    for _ in 0..20 {
        let smallest = Gap::smallest(gaps, 0);
        let mut next = Gap::smallest(gaps, smallest);
        // `pagelayout.cpp:718-720`: a zero smallest or next-smallest ends
        // the equalisation pass (all gaps already have the same spacing).
        if smallest == 0 || next == 0 {
            break;
        }
        let sum = Gap::sum_factors(gaps);
        if sum == 0 {
            break;
        }
        if (next - smallest) * sum / 1024 > remaining {
            next = smallest + remaining * 1024 / sum;
        }
        let mut added = 0;
        let mut modified: Vec<usize> = Vec::new();
        for (index, gap) in gaps.iter_mut().enumerate() {
            if gap.is_fixed() || gap.spacing() != smallest {
                continue;
            }
            let step = gap.add(next - gap.spacing());
            if step != 0 {
                added += step * gap.factor / 1024;
                modified.push(index);
            }
            if remaining - added <= 0 {
                break;
            }
        }
        if remaining - added <= 0 {
            for index in modified {
                let gap = &mut gaps[index];
                gap.added -= gap.last_step;
                gap.last_step = 0;
            }
            break;
        }
        remaining -= added;
    }

    // `pagelayout.cpp:754-787`: leftover space is distributed to all gaps,
    // capped by `maxPageFillSpread` per `vgdl` entry. A frame is a fixed
    // entry: it adds no stretch factor and receives no space, but counts in
    // `vgdl.size()` (`pagelayout.cpp:761`).
    let entries = gaps.len() + frame_entries;
    remaining = remaining.min(spec.max_page_fill_spread * entries as i32);
    for _ in 0..20 {
        if remaining <= 0 {
            break;
        }
        let sum = Gap::sum_factors(gaps);
        if sum == 0 {
            break;
        }
        let step = remaining * 1024 / sum;
        let mut added = 0;
        for gap in gaps.iter_mut() {
            if gap.is_fixed() {
                continue;
            }
            // `factor` is fixed point (1024 = 1.0): convert the fill already
            // spent in *actual* units back to staff spaces before comparing
            // it with `maxPageFillSpread`. The old division by 1024-scaled
            // factor let a single gap absorb the whole page's free space.
            let fill_spent = gap.fill * 1024 / gap.factor.max(1);
            let fill_step = if (step + fill_spent) > spec.max_page_fill_spread {
                (spec.max_page_fill_spread - fill_spent).max(0)
            } else {
                step
            };
            let step = gap.add(fill_step);
            gap.fill += step * gap.factor / 1024;
            added += step * gap.factor / 1024;
        }
        remaining -= added;
    }
}

/// // Port of the vertical part of `SystemLayout::layoutSystem`
/// (`systemlayout.cpp:2485-2581`) and `SystemLayout::minDistance`
/// (`:2900-2989`): the style distance is a floor, and any item protruding
/// past the staff lines adds `minVerticalDistance` to it.
///
/// `upper_height` is the height of the upper system's last staff: the
/// skyline is staff-local, so `sld -= sysStaff->bbox().height()` must use the
/// real (magnitude-scaled) height, not `STAFF_HEIGHT`
/// (`systemlayout.cpp:2954-2955`).
fn system_gap(upper: &Skyline, upper_height: i32, lower: &Skyline, spec: &PageSpec) -> i32 {
    // `SystemLayout::minDistance` (`systemlayout.cpp:2954-2956`):
    // `sld = sysStaff->skyline().minDistance(bottom->staff(firstStaff)->skyline(),
    // minHorizontalClearance)` then `sld -= bbox.height() - minVerticalDistance`.
    // `Skyline::minDistance` goes through `Shape::minVerticalDistance`
    // (`shape.cpp:233-245`): only items overlapping horizontally constrain the
    // distance, and the largest such overlap wins. No overlap leaves the style
    // distance alone, so two skylines whose extreme inks sit side by side must
    // not be charged as if they were stacked.
    let style_gap = if spec.enable_vertical_spread {
        spec.min_system_spread
    } else {
        spec.min_system_distance
    };
    let Some(skyline_gap) = upper
        .south()
        .min_distance(lower.north(), spec.skyline_clearance)
    else {
        return style_gap;
    };
    style_gap.max(skyline_gap - upper_height + spec.min_vertical_distance)
}

/// Applies the skylines measured on a preliminary layout: widens the offsets
/// between adjacent staves and the distances between consecutive systems.
/// Nothing here can reduce a style distance (`systemlayout.cpp:2574, 2989`).
pub fn apply_skylines(
    systems: &mut [SystemPlan],
    skylines: &[Vec<Vec<Skyline>>],
    staffs: &[StaffInfo],
    spec: &PageSpec,
) {
    // Consecutive systems may end up on the same page after `repaginate` even
    // when the preliminary pagination put them on two pages (a system pushed
    // down by a widened gap can move the page break before it). Keep the
    // previous system across page boundaries so the skyline-driven gap between
    // the two is encoded in their y difference and survives repagination;
    // a pair that stays on two pages is reset to the page top there.
    let mut previous: Option<(i32, i32, Skyline, i32)> = None;
    for (page, page_skylines) in skylines.iter().enumerate() {
        // `SystemLayout::minDistance(top VBox, bottom system)`
        // (`systemlayout.cpp:2906-2913`): a title frame keeps
        // `frameSystemDistance` from the system's top ink (`System::minTop`,
        // the top staff's north skyline, tempo and rehearsal marks included),
        // not from its top staff line; `paddingToNotationBelow`
        // (`styledef.cpp:142`) clears the frame's text. Shift the whole page,
        // like MuseScore's `systemShift` (`pagelayout.cpp:775-800`), so the
        // gaps between systems do not change.
        if page == 0 && spec.title_frame_height > 0 {
            if let Some(top) = page_skylines.first().and_then(|staves| staves.first()) {
                let first_y = systems
                    .iter()
                    .find(|system| system.page == page)
                    .map_or(0, |system| system.y);
                let mut extra = (-top.north().max() + crate::style::PADDING_TO_NOTATION_BELOW
                    - spec.frame_system_distance)
                    .max(0);
                // A bottom credit pushed under the subtitle overflows the
                // frame. Only the ink horizontally under its box constrains
                // the first system, so a rehearsal mark far to the side does
                // not move it: page y = system y + skyline y, and the
                // topmost such ink must stay `paddingToNotationBelow` under
                // the credit.
                for credit in &spec.descended_credits {
                    if let Some(highest) = top.north().min_at(credit.x0, credit.x1, 0) {
                        extra = extra.max(
                            credit.bottom + crate::style::PADDING_TO_NOTATION_BELOW
                                - highest
                                - first_y,
                        );
                    }
                }
                for system in systems.iter_mut().filter(|system| system.page == page) {
                    system.y += extra;
                }
            }
        }
        let on_page = systems.iter_mut().filter(|system| system.page == page);
        for (system, staff_skylines) in on_page.zip(page_skylines.iter()) {
            // MuseScore only compares skylines of two *adjacent visible*
            // staves (`systemlayout.cpp:2472-2483, 2554-2579`). Our skyline
            // slots are keyed by visible position, not by absolute staff
            // index, so a hidden staff's empty skyline cannot widen a gap.
            let count = system
                .staff_offsets
                .len()
                .min(system.visible_staves.len())
                .min(staff_skylines.len());
            let mut top = 0;
            for position in 1..count {
                let upper_index = system.visible_staves[position - 1];
                let lower_index = system.visible_staves[position];
                let upper = staffs.get(upper_index);
                let lower = staffs.get(lower_index);
                // `dist = staffHeight + distance`: a reduced staff is shorter
                // than `STAFF_HEIGHT` and its akkolade distance scales with
                // its own magnitude (`systemlayout.cpp:2506-2513`).
                let (upper_height, style_distance) = match (upper, lower) {
                    (Some(upper), Some(lower)) => (upper.height(), staff_gap(upper, lower, spec)),
                    _ => (STAFF_HEIGHT, spec.staff_distance),
                };
                let base = top + upper_height + style_distance;
                // // Port of `SystemLayout::layoutSystem`
                // (`systemlayout.cpp:2567-2574`): `SysStaff` skylines are in
                // system coordinates, so `minDistance` already contains the
                // offset of the upper staff's top line. Our skylines are
                // staff-local; adding `top` here is what lets a low lyric
                // verse push the *next* staff down instead of intersecting
                // it. Omitting it left the T B lyrics of the private score
                // touching the organ staff.
                let d = staff_skylines[position - 1]
                    .south()
                    .min_distance(staff_skylines[position].north(), spec.skyline_clearance)
                    .map(|d| d + spec.min_vertical_distance + top);
                top = d.map_or(base, |d| base.max(d));
                // `minVertSpaceForCrossStaffBeams` (`systemlayout.cpp:2576`).
                if let Some(floor) = staff_skylines[position - 1].next_staff_floor() {
                    top = top.max(system.staff_offsets[position - 1] + floor);
                }
                system.staff_offsets[position] = top;
            }
            let last_position = count.saturating_sub(1);
            let last_height = system
                .visible_staves
                .get(last_position)
                .and_then(|&index| staffs.get(index))
                .map_or(STAFF_HEIGHT, StaffInfo::height);
            system.height = system
                .staff_offsets
                .get(last_position)
                .copied()
                .unwrap_or(0)
                + last_height;
            // `System::minBottom()`: the last staff's south skyline holds the
            // lowest ink of the system, including every lyric verse
            // (`lyricslayout.cpp:704-742`, `:733,739`). The system height set
            // by `systemlayout.cpp:2583` stops at the staff's bottom line, so
            // the excess below it is what page filling must add
            // (`pagelayout.cpp:257,394`). The skyline already contains the
            // staff lines, hence no protrusion gives exactly zero.
            // `System::minTop()` (`dom/system.cpp:909-918`): height of the
            // highest ink above the first visible staff (rehearsal marks,
            // tempo, repeat marks…). `PageLayout::collectPage`
            // (`pagelayout.cpp:196-201`) places a page's first system at
            // `max(staffUpperBorder, minTop())` below the top margin.
            system.min_top = staff_skylines
                .first()
                .map_or(0, |skyline| (-skyline.north().max()).max(0));
            system.min_bottom = staff_skylines
                .get(last_position)
                .map_or(0, |skyline| (skyline.south().max() - last_height).max(0));
            if let Some((previous_y, previous_height, previous_skyline, previous_staff_height)) =
                &previous
            {
                if let Some(first_staff) = staff_skylines.first() {
                    system.y = previous_y
                        + previous_height
                        + system_gap(previous_skyline, *previous_staff_height, first_staff, spec);
                }
            }
            if let Some(last_staff) = staff_skylines.get(last_position) {
                previous = Some((system.y, system.height, last_staff.clone(), last_height));
            }
        }
    }
}

/// Port of `PageLayout::layoutPage` (`pagelayout.cpp:524-613`) for the
/// case `enableVerticalSpread == false`: normalise the distances between
/// systems with the free page height, but never exceed `maxSystemDistance`.
/// Systems with a VBox or a fixed down distance are left untouched
/// (`pagelayout.cpp:542-545`); neither occurs in this page-local model yet.
fn distribute_without_spread(
    systems: &mut [SystemPlan],
    staffs: &[StaffInfo],
    spec: &PageSpec,
    page: usize,
) {
    let on_page: alloc::vec::Vec<usize> = systems
        .iter()
        .enumerate()
        .filter(|(_, system)| system.page == page)
        .map(|(index, _)| index)
        .collect();
    if on_page.len() < 2 {
        return;
    }
    let mut distances: alloc::vec::Vec<i32> = on_page
        .windows(2)
        .map(|pair| systems[pair[1]].y - systems[pair[0]].y)
        .collect();
    let mut heights: alloc::vec::Vec<i32> =
        on_page.iter().map(|&index| systems[index].height).collect();
    // `pagelayout.cpp:535-541`: no stretch next to a frame.
    let mut fixed = alloc::vec![false; distances.len()];
    for (index, pair) in on_page.windows(2).enumerate() {
        match crate::vertical_frames::gap_above(spec, systems, pair[1]) {
            Some(Some(bottom)) => heights[index] = bottom - systems[pair[0]].y,
            Some(None) => fixed[index] = true,
            None => {}
        }
    }
    let last = *on_page.last().unwrap();
    // `pagelayout.cpp:139,257-264,702`: the page ends at its bottom margin
    // (less the footer reservation) and the last system reserves
    // `max(minBottom, staffLowerBorder)`.
    let bottom = spec.page_bottom(page);
    let last_staff_height = systems[last]
        .visible_staves
        .last()
        .and_then(|&index| staffs.get(index))
        .map_or(STAFF_HEIGHT, StaffInfo::height);
    let (last_bottom, last_clearance) = crate::vertical_frames::trailing(spec, systems, last)
        .unwrap_or((
            systems[last].y
                + systems[last].staff_offsets.last().copied().unwrap_or(0)
                + last_staff_height,
            systems[last].min_bottom.max(spec.staff_lower_border),
        ));
    let mut remaining = bottom - last_bottom - last_clearance;
    if remaining <= 0 {
        return;
    }
    // `pagelayout.cpp:564`: shortest bottom-to-top gap first.
    let mut order: alloc::vec::Vec<usize> = (0..distances.len()).collect();
    order.retain(|&index| !fixed[index]);
    if order.is_empty() {
        return;
    }
    order.sort_by_key(|&index| distances[index] - heights[index]);
    let stretched = order.clone();
    for position in 1..order.len() {
        let (shortest, taller) = (order[position - 1], order[position]);
        let normal = distances[shortest] - heights[shortest];
        let next = distances[taller] - heights[taller];
        if next <= normal {
            continue;
        }
        let mut fill = next - normal;
        let wanted = fill * position as i32;
        if wanted > remaining {
            fill = remaining / position as i32;
        }
        let total = (fill * position as i32).min(remaining);
        for &index in order.iter().take(position) {
            let candidate = distances[index] + fill;
            distances[index] = if candidate - heights[index] > spec.max_system_distance {
                (spec.max_system_distance + heights[index]).max(distances[index])
            } else {
                candidate
            };
        }
        remaining -= total;
        if remaining <= 0 {
            break;
        }
    }
    if remaining > 0 {
        let step = remaining / stretched.len() as i32;
        for &index in &stretched {
            let candidate = distances[index] + step;
            distances[index] = if candidate - heights[index] > spec.max_system_distance {
                (spec.max_system_distance + heights[index]).max(distances[index])
            } else {
                candidate
            };
        }
    }
    // `pagelayout.cpp:604-611`: every y is the accumulated distance.
    let mut y = systems[on_page[0]].y;
    for (index, &system_index) in on_page.iter().enumerate() {
        systems[system_index].y = y;
        if index < distances.len() {
            y += distances[index];
        }
    }
}

/// Rewrites the system positions and per-staff offsets of one page, filling
/// the page instead of packing every system against the top margin.
pub fn spread_page(systems: &mut [SystemPlan], staffs: &[StaffInfo], spec: &PageSpec, page: usize) {
    let frames = frame_entries(systems, spec, page);
    let mut gaps = page_gaps(systems, staffs, spec, page);
    let last = systems.iter().rev().find(|system| system.page == page);
    let Some(last) = last else {
        return;
    };
    let last_staff_height = last
        .visible_staves
        .last()
        .and_then(|&index| staffs.get(index))
        .map_or(STAFF_HEIGHT, StaffInfo::height);
    let last_bottom = last.y + last.staff_offsets.last().copied().unwrap_or(0) + last_staff_height;
    // `pagelayout.cpp:139,257-264,702`: bottom margin (less the footer
    // reservation), then the larger of the system's lyric ink and
    // `staffLowerBorder`.
    let bottom = spec.page_bottom(page);
    let last_index = systems.iter().rposition(|system| system.page == page);
    let (last_bottom, clearance) = last_index
        .and_then(|index| crate::vertical_frames::trailing(spec, systems, index))
        .unwrap_or((last_bottom, last.min_bottom.max(spec.staff_lower_border)));
    spread(&mut gaps, bottom - last_bottom - clearance, spec, frames);

    let mut gap_index = 0;
    let mut y = 0;
    let mut first = true;
    for system in systems.iter_mut().filter(|system| system.page == page) {
        if first {
            y = system.y;
            first = false;
        }
        // Gap above the first staff of this system (or the fixed page frame
        // above the very first one, which `assign_pages` already applied).
        let top_gap = gaps[gap_index];
        gap_index += 1;
        if !top_gap.fixed {
            y += top_gap.distance();
        } else if gap_index > 1 {
            // Frames stand above: the distance is kept.
            y += top_gap.normalised;
        }
        system.y = y;
        system.staff_offsets[0] = 0;
        let mut offset = 0;
        for staff_index in 1..system.staff_offsets.len() {
            let gap = gaps[gap_index];
            gap_index += 1;
            // A gap is measured from the previous staff's *bottom* line to
            // this staff's top line: the offsets are top-line to top-line,
            // so the previous staff's real height must be added as well. The
            // old code used the constant `STAFF_HEIGHT`, putting a reduced
            // staff's neighbour one staff-height too far.
            let previous_height = system
                .visible_staves
                .get(staff_index - 1)
                .and_then(|&index| staffs.get(index))
                .map_or(STAFF_HEIGHT, StaffInfo::height);
            offset += previous_height + gap.distance();
            system.staff_offsets[staff_index] = offset;
        }
        let last_height = system
            .visible_staves
            .last()
            .and_then(|&index| staffs.get(index))
            .map_or(STAFF_HEIGHT, StaffInfo::height);
        system.height = offset + last_height;
        y += offset + last_height;
    }
}

/// Page filling, dispatching on `enableVerticalSpread` as
/// `PageLayout::layoutPage` does (`pagelayout.cpp:548-558`).
pub fn distribute_page(
    systems: &mut [SystemPlan],
    staffs: &[StaffInfo],
    spec: &PageSpec,
    page: usize,
) {
    if spec.enable_vertical_spread {
        spread_page(systems, staffs, spec, page);
    } else {
        distribute_without_spread(systems, staffs, spec, page);
    }
}

/// Applies page filling to every page of a breaking plan.
pub fn distribute_all(systems: &mut [SystemPlan], staffs: &[StaffInfo], spec: &PageSpec) {
    let pages = systems.last().map_or(1, |system| system.page + 1);
    for page in 0..pages {
        distribute_page(systems, staffs, spec, page);
    }
}

/// Kept for callers using the spreading entry point directly; with spread
/// disabled it now follows the `maxSystemDistance` path as well.
pub fn spread_all(systems: &mut [SystemPlan], staffs: &[StaffInfo], spec: &PageSpec) {
    distribute_all(systems, staffs, spec);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::SP;
    use alloc::string::String;
    use alloc::vec;

    fn system(first: usize) -> SystemPlan {
        SystemPlan {
            first,
            count: 1,
            first_system: first == 0,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 8 * SP,
            page: 0,
            height: STAFF_HEIGHT,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: vec![0],
            visible_staves: vec![0],
        }
    }

    fn plan(y: i32, offsets: Vec<i32>) -> SystemPlan {
        SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y,
            page: 0,
            height: offsets.last().copied().unwrap_or(0) + STAFF_HEIGHT,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            visible_staves: (0..offsets.len()).collect(),
            staff_offsets: offsets,
        }
    }

    fn staff_skyline() -> Skyline {
        let mut skyline = Skyline::new();
        skyline.add_staff_line(0, 0, 10 * SP, STAFF_HEIGHT);
        skyline
    }

    #[test]
    fn a_protruding_stem_widens_the_distance_to_the_next_staff() {
        // `systemlayout.cpp:2564-2575`: `max(styleDistance, d +
        // minVerticalDistance)`, where `d` includes each staff's own height.
        let spec = PageSpec {
            staff_distance: 6 * SP,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(0, vec![0, 10 * SP])];
        let mut upper = staff_skyline();
        upper.add(SP, STAFF_HEIGHT, SP + 100, 12 * SP, STAFF_HEIGHT, 0);
        let skylines = vec![vec![upper, staff_skyline()]];
        apply_skylines(&mut systems, &[skylines], &[], &spec);
        assert_eq!(systems[0].staff_offsets[1], 25 * SP / 2);
        assert!(systems[0].height > 12 * SP);
    }

    #[test]
    fn a_low_verse_pushes_the_following_staff_of_a_three_staff_system() {
        // `SysStaff` skylines use system coordinates
        // (`systemlayout.cpp:1609-1724`): `minDistance` already contains the
        // preceding staffs' offsets. Staff-local skylines must add `top`, or
        // a lyric verse below staff 2 intersects staff 3.
        let spec = PageSpec {
            staff_distance: 6 * SP,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(0, vec![0, 10 * SP, 20 * SP])];
        let mut middle = staff_skyline();
        middle.add(SP, STAFF_HEIGHT, SP + 100, 16 * SP, STAFF_HEIGHT, 0);
        let skylines = vec![vec![staff_skyline(), middle, staff_skyline()]];
        apply_skylines(&mut systems, &[skylines], &[], &spec);
        assert_eq!(
            systems[0].staff_offsets[2],
            10 * SP + 16 * SP + SP / 2,
            "staff 3 must clear the protrusion of staff 2 in system coordinates"
        );
    }

    #[test]
    fn a_verse_below_the_last_staff_extends_the_system_bottom() {
        // `pagelayout.cpp:394`: the page box ends at `height + minBottom`.
        // The lyric ink is already in the south skyline, padded with
        // `lyricsMinBottomDistance - minVerticalDistance`
        // (`lyricslayout.cpp:709,733`), so no extra margin is invented here.
        let spec = PageSpec::default();
        let mut systems = vec![plan(0, vec![0])];
        let mut last = staff_skyline();
        last.add(SP, STAFF_HEIGHT, SP + 100, 12 * SP, STAFF_HEIGHT, SP / 2);
        apply_skylines(&mut systems, &[vec![vec![last]]], &[], &spec);
        assert_eq!(systems[0].min_bottom, 8 * SP + SP / 2);
        assert_eq!(
            crate::breaking::content_height(&systems, &spec),
            spec.margin_top + STAFF_HEIGHT + 8 * SP + SP / 2
        );
    }

    #[test]
    fn skylines_compare_only_adjacent_visible_staves() {
        // Staff 1 is hidden, so staff 2 is staff 0's neighbour
        // (`systemlayout.cpp:2472-2483, 2554-2579`): its empty skyline slot
        // must not widen the gap between them.
        let spec = PageSpec {
            staff_distance: 6 * SP,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            hide_empty_staves: true,
            ..PageSpec::default()
        };
        // One offset per original staff, as before the fix, with the middle
        // slot empty (`build_page_with_skylines` only fills visible slots)
        // and the plan declaring only staves 0 and 2 visible.
        let mut systems = vec![plan(0, vec![0, 8 * SP, 16 * SP])];
        systems[0].visible_staves = vec![0, 2];
        systems[0].height = 16 * SP + STAFF_HEIGHT;
        let mut upper = staff_skyline();
        upper.add(SP, STAFF_HEIGHT, SP + 100, 8 * SP, STAFF_HEIGHT, 0);
        let skylines = vec![vec![upper, staff_skyline(), Skyline::new()]];
        apply_skylines(&mut systems, &[skylines], &[], &spec);
        // Style floor: 4 sp staff height + 6 sp distance. The old loop also
        // compared the empty middle slot and charged the hidden staff's
        // height, leaving a 24 sp system height instead of 14 sp.
        assert_eq!(systems[0].staff_offsets[1], 10 * SP);
        assert_eq!(systems[0].height, 10 * SP + STAFF_HEIGHT);
    }

    #[test]
    fn the_top_skyline_sets_min_top_for_the_page_top() {
        // `System::minTop()` (`dom/system.cpp:909-918`) is minus the first
        // visible staff's north skyline; `PageLayout::collectPage`
        // (`pagelayout.cpp:196-201`) uses it to keep ink above the staff
        // inside the page. A rehearsal mark 6 sp above the top line must be
        // measured even though no staff gap needs it.
        let spec = PageSpec {
            margin_top: 8 * SP,
            staff_upper_border: 0,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(spec.margin_top, vec![0])];
        let mut top = staff_skyline();
        top.add(SP, -6 * SP, SP + 100, 0, STAFF_HEIGHT, 0);
        apply_skylines(&mut systems, &[vec![vec![top]]], &[], &spec);
        assert_eq!(systems[0].min_top, 6 * SP);
        crate::breaking::repaginate(&mut systems, &spec);
        assert_eq!(systems[0].y, spec.margin_top + 6 * SP);
    }

    #[test]
    fn a_protruding_item_widens_the_distance_to_the_next_system() {
        let spec = PageSpec {
            min_system_distance: 8 * SP,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(0, vec![0]), plan(12 * SP, vec![0])];
        let mut upper = staff_skyline();
        upper.add(SP, STAFF_HEIGHT, SP + 100, 14 * SP, STAFF_HEIGHT, 0);
        let skylines = vec![vec![upper], vec![staff_skyline()]];
        apply_skylines(&mut systems, &[skylines], &[], &spec);
        // 14 - 4 (staff height) + 0.5 (clearance) = 10.5 sp.
        assert_eq!(systems[1].y, 14 * SP + SP / 2);
    }

    #[test]
    fn repagination_keeps_the_gap_between_a_dynamic_and_the_next_system_mark() {
        // A dynamic below the upper system and a rehearsal mark above the
        // lower one are on two different pages at the preliminary pagination.
        // The skyline pass must still measure their gap: once the widened
        // gaps move the page break before the upper system, repagination puts
        // both on the same page (Il est né, Vcl - Cb - Bas, page 2).
        let spec = PageSpec {
            margin_top: 8 * SP,
            margin_bottom: 8 * SP,
            page_height: 200 * SP,
            min_system_distance: 8 * SP,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            enable_vertical_spread: false,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(8 * SP, vec![0]), plan(8 * SP, vec![0])];
        systems[1].page = 1;
        let mut upper = staff_skyline();
        // A dynamic hangs 10 sp below the upper staff.
        upper.add(SP, STAFF_HEIGHT, SP + 100, 14 * SP, STAFF_HEIGHT, 0);
        let mut lower = Skyline::new();
        lower.add_staff_line(0, 0, 10 * SP, STAFF_HEIGHT);
        // A rehearsal mark rises 10 sp above the lower staff.
        lower.add(SP, -10 * SP, SP + 100, 0, STAFF_HEIGHT, 0);
        apply_skylines(
            &mut systems,
            &[vec![vec![upper]], vec![vec![lower]]],
            &[],
            &spec,
        );
        // 14 - (-10) - 4 + 0.5 = 20.5 sp, encoded across the page boundary.
        assert_eq!(
            systems[1].y - systems[0].y - systems[0].height,
            20 * SP + SP / 2
        );
        crate::breaking::repaginate(&mut systems, &spec);
        assert_eq!(systems[1].page, 0, "both systems now share a page");
        assert_eq!(
            systems[1].y - systems[0].y - systems[0].height,
            20 * SP + SP / 2,
            "the skyline gap must survive the page move"
        );
        // The mark's top clears the dynamic's bottom by `minVerticalDistance`.
        assert_eq!(
            (systems[1].y - 10 * SP) - (systems[0].y + 14 * SP),
            spec.min_vertical_distance
        );
    }

    #[test]
    fn a_title_frame_clears_the_top_skyline_of_the_first_system() {
        // `SystemLayout::minDistance(top VBox, bottom system)`
        // (`systemlayout.cpp:2906-2913`): the frame-to-system distance is
        // `max(bottomGap, System::minTop() + paddingToNotationBelow)`, and
        // `minTop()` is the top staff's north skyline, tempo and rehearsal
        // marks included. `frameSystemDistance` alone ignores that ink.
        let spec = PageSpec {
            margin_top: 8 * SP,
            title_frame_height: 16 * SP,
            frame_system_distance: 7 * SP,
            ..PageSpec::default()
        };
        let mut systems = vec![plan(spec.margin_top + spec.title_frame_height, vec![0])];
        let mut top = staff_skyline();
        // The topmost ink (a rehearsal mark) sits 11 sp above the staff top.
        top.add(0, -11 * SP, 10 * SP, -8 * SP, STAFF_HEIGHT, 0);
        apply_skylines(&mut systems, &[vec![vec![top]]], &[], &spec);
        assert_eq!(
            systems[0].y,
            spec.margin_top
                + spec.title_frame_height
                + 11 * SP
                + crate::style::PADDING_TO_NOTATION_BELOW
                - spec.frame_system_distance
        );
    }

    #[test]
    fn a_descended_credit_clears_only_the_ink_under_its_box() {
        // The frame layout can push a bottom credit under the subtitle, past
        // the VBox bottom. The first system then has to stay
        // `paddingToNotationBelow` under that credit, but only for the ink
        // horizontally under it: a mark far to the right must not move it.
        let spec = PageSpec {
            margin_top: 8 * SP,
            title_frame_height: 16 * SP,
            frame_system_distance: 7 * SP,
            descended_credits: vec![crate::credits::DescendedCredit {
                x0: 0,
                x1: 2 * SP,
                bottom: 20 * SP,
            }],
            ..PageSpec::default()
        };
        let first_y = spec.margin_top + spec.title_frame_height; // 24 sp
        let mut systems = vec![plan(first_y, vec![0])];
        let mut top = staff_skyline();
        // Tall ink under the credit: top -6 sp.
        top.add(0, -6 * SP, SP, -4 * SP, STAFF_HEIGHT, 0);
        // Lower ink far to the right: it sets the frame rule (1 sp of extra)
        // but is outside the credit's box.
        top.add(10 * SP, -SP, 11 * SP, 0, STAFF_HEIGHT, 0);
        apply_skylines(&mut systems, &[vec![vec![top.clone()]]], &[], &spec);
        // 20 sp + 2 sp padding - (-6 sp) - 24 sp = 4 sp.
        assert_eq!(systems[0].y, 28 * SP);

        // Without the credit under that ink nothing changes: the frame rule
        // alone puts the top ink 2 sp below the frame bottom.
        let mut systems = vec![plan(first_y, vec![0])];
        apply_skylines(
            &mut systems,
            &[vec![vec![top]]],
            &[],
            &PageSpec {
                descended_credits: Vec::new(),
                ..spec.clone()
            },
        );
        assert_eq!(systems[0].y, 25 * SP);
    }

    #[test]
    fn without_spread_the_system_distance_is_capped() {
        // `pagelayout.cpp:561-602`: when spreading is off, free space is
        // shared up to `maxSystemDistance`, never beyond it.
        let spec = PageSpec {
            enable_vertical_spread: false,
            max_system_distance: 15 * SP,
            ..PageSpec::default()
        };
        let mut systems = vec![
            plan(0, vec![0]),
            plan(12 * SP, vec![0]),
            plan(24 * SP, vec![0]),
            {
                // A second page makes page 0 a non-last page: distribution
                // applies (last page would be left as-is, pagelayout.cpp:548-558).
                let mut s = plan(0, vec![0]);
                s.page = 1;
                s
            },
        ];
        for system in &mut systems[..3] {
            system.page = 0;
        }
        distribute_page(&mut systems, &[], &spec, 0);
        for pair in systems.windows(2) {
            if pair[0].page != pair[1].page {
                continue;
            }
            assert!(pair[1].y - pair[0].y - pair[0].height <= spec.max_system_distance);
        }
        assert!(systems[1].y > 12 * SP);
    }

    #[test]
    fn systems_are_spread_down_the_page() {
        let spec = PageSpec::default();
        let mut systems: Vec<_> = (0..4).map(system).collect();
        for (index, item) in systems.iter_mut().enumerate() {
            item.y = 8 * SP + (index as i32) * 12 * SP;
        }
        spread_all(&mut systems, &[], &spec);
        let gaps: Vec<i32> = systems
            .windows(2)
            .map(|pair| pair[1].y - pair[0].y)
            .collect();
        assert!(gaps.iter().all(|gap| *gap >= 12 * SP));
        // A page of four systems is filled: the last one sits well below the
        // packed 8 + 3*12 = 44 sp position.
        assert!(systems.last().unwrap().y > 60 * SP);
    }

    #[test]
    fn staff_distances_are_spread_with_the_systems() {
        let spec = PageSpec::default();
        let mut systems = vec![system(0)];
        systems[0].staff_offsets = vec![0, 11 * SP, 22 * SP];
        let staffs = vec![
            StaffInfo {
                index: 0,
                lines: 5,
                part: 0,
                long_name: String::new(),
                short_name: String::new(),
                instrument_names: Vec::new(),
                brackets: Vec::new(),
                bar_line_span: false,
                merge_matching_rests: false,
                mag: 1024,
            },
            StaffInfo {
                index: 1,
                lines: 5,
                part: 0,
                long_name: String::new(),
                short_name: String::new(),
                instrument_names: Vec::new(),
                brackets: Vec::new(),
                bar_line_span: false,
                merge_matching_rests: false,
                mag: 1024,
            },
        ];
        spread_all(&mut systems, &staffs, &spec);
        assert!(systems[0].staff_offsets[1] >= 10 * SP);
        assert!(systems[0].staff_offsets[2] > systems[0].staff_offsets[1]);
        assert!(systems[0].height > 20 * SP);
    }

    #[test]
    fn the_last_page_is_justified_like_the_others() {
        // `PageLayout::collectPage` calls `layoutPage` at every page break,
        // the end of the score included (`pagelayout.cpp:227-275`).
        let spec = PageSpec {
            enable_vertical_spread: false,
            min_system_distance: 8 * SP,
            max_system_distance: 15 * SP,
            page_height: 120 * SP,
            margin_top: 10 * SP,
            margin_bottom: 10 * SP,
            staff_upper_border: 0,
            staff_lower_border: 0,
            ..PageSpec::default()
        };
        let mut systems = vec![
            plan(10 * SP, vec![0]),
            plan(26 * SP, vec![0]),
            plan(42 * SP, vec![0]),
        ];
        distribute_all(&mut systems, &[], &spec);
        for pair in systems.windows(2) {
            assert_eq!(pair[1].y - pair[0].y - pair[0].height, 15 * SP);
        }
    }

    #[test]
    fn a_page_is_justified_up_to_the_maximum_system_distance() {
        // Port of MuseScore `PageLayout::layoutPage`
        // (`pagelayout.cpp:524-613`): with vertical spread disabled, non-last
        // pages are justified up to `maxSystemDistance`, the last one too.
        let spec = PageSpec {
            enable_vertical_spread: false,
            min_system_distance: 8 * SP,
            max_system_distance: 15 * SP,
            max_page_fill_spread: 6 * SP,
            page_height: 120 * SP,
            margin_top: 10 * SP,
            margin_bottom: 10 * SP,
            staff_upper_border: 0,
            staff_lower_border: 0,
            ..PageSpec::default()
        };
        let mut systems = vec![
            plan(10 * SP, vec![0]),
            plan(26 * SP, vec![0]),
            plan(42 * SP, vec![0]),
            {
                let mut s = plan(10 * SP, vec![0]);
                s.page = 1;
                s
            },
        ];
        distribute_all(&mut systems, &[], &spec);
        // Page 0 is justified (gaps grow).
        let gap01 = systems[1].y - systems[0].y;
        let gap12 = systems[2].y - systems[1].y;
        assert!(gap01 > 16 * SP);
        assert!(gap12 > 16 * SP);
        // But never beyond maxSystemDistance.
        let bottom0 = systems[0].height;
        let bottom1 = systems[1].height;
        assert!(gap01 - bottom0 <= 15 * SP);
        assert!(gap12 - bottom1 <= 15 * SP);
        // Page 1 holds a single system, which does not move.
        assert_eq!(systems[3].y, 10 * SP);
    }

    #[test]
    fn side_by_side_protrusions_are_not_stacked() {
        // `SystemLayout::minDistance` (`systemlayout.cpp:2954`) goes through
        // `Skyline::minDistance` → `Shape::minVerticalDistance`
        // (`shape.cpp:233-245`): only items overlapping horizontally constrain
        // the distance. The former global maxima charged the upper system's
        // lowest ink against the lower system's highest ink even when they sat
        // at opposite ends of the system.
        let spec = PageSpec {
            min_system_distance: 8 * SP,
            min_system_spread: 8 * SP,
            enable_vertical_spread: false,
            min_vertical_distance: SP / 2,
            skyline_clearance: SP / 4,
            ..PageSpec::default()
        };
        let mut upper = staff_skyline();
        // Low lyric ink at the left edge.
        upper.add(0, 4 * SP, SP, 12 * SP, 4 * SP, 0);
        let mut lower = Skyline::new();
        lower.add_staff_line(0, 0, 10 * SP, 4 * SP);
        // High rehearsal-mark ink at the right edge: it does not overlap the
        // lyric, and the upper staff lines (which span the width) only meet it
        // at their bottom line: 4 - (-10) - 4 + 0.5 = 10.5 sp, not the
        // 12 - (-10) - 4 + 0.5 = 18.5 sp of the old global maxima.
        lower.add(9 * SP, -10 * SP, 10 * SP, 0, 4 * SP, 0);
        assert_eq!(system_gap(&upper, 4 * SP, &lower, &spec), 10 * SP + SP / 2);

        // When the two inks do overlap, the distance clears both:
        // 12 - (-10) - 4 + 0.5 = 18.5 sp.
        let mut overlapping = Skyline::new();
        overlapping.add_staff_line(0, 0, 10 * SP, 4 * SP);
        overlapping.add(SP / 2, -10 * SP, SP, 0, 4 * SP, 0);
        assert_eq!(
            system_gap(&upper, 4 * SP, &overlapping, &spec),
            18 * SP + SP / 2
        );
    }

    #[test]
    fn repagination_ignores_ink_that_does_not_overlap_horizontally() {
        // End to end: the three systems fit one page with the style distance,
        // while charging the non-overlapping inks (18.5 sp, then 10.5 sp)
        // pushes the third system to page 1.
        let spec = PageSpec {
            margin_top: 8 * SP,
            margin_bottom: 8 * SP,
            page_height: 65 * SP,
            min_system_distance: 8 * SP,
            min_system_spread: 8 * SP,
            enable_vertical_spread: false,
            ..PageSpec::default()
        };
        let mut systems: Vec<SystemPlan> = (0..3)
            .map(|first| SystemPlan {
                first,
                count: 1,
                first_system: first == 0,
                scale: 1024,
                min_scale: 1024,
                justify_to: None,
                y: spec.margin_top + spec.staff_upper_border,
                page: 0,
                height: 4 * SP,
                min_bottom: 0,
                min_top: 0,
                page_break: false,
                staff_offsets: vec![0],
                visible_staves: vec![0],
            })
            .collect();
        let mut upper = staff_skyline();
        upper.add(0, 4 * SP, SP, 12 * SP, 4 * SP, 0);
        let mut lower = Skyline::new();
        lower.add_staff_line(0, 0, 10 * SP, 4 * SP);
        lower.add(9 * SP, -10 * SP, 10 * SP, 0, 4 * SP, 0);
        let skylines = vec![vec![vec![upper.clone()], vec![lower.clone()], vec![lower]]];
        apply_skylines(&mut systems, &skylines, &[], &spec);
        crate::breaking::repaginate(&mut systems, &spec);
        assert_eq!(
            systems.iter().map(|system| system.page).collect::<Vec<_>>(),
            [0, 0, 0]
        );
    }
}
