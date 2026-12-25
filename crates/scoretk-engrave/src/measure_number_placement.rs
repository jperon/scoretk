// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/engraving/rendering/score/autoplace.cpp`
// (`Autoplace::autoplaceMeasureElement`, `Autoplace::itemsShouldIgnoreEachOther`),
// `src/engraving/rendering/score/systemlayout.cpp:1280-1287`
// (`SystemLayout::layoutSystemElements`, measure numbers) et
// `src/engraving/rendering/score/measurenumberlayout.cpp:33-118,181-223`
// (`MeasureNumberLayout::layoutMeasureNumber`, `layoutMeasureNumberBase`,
// `checkBarlineCollisions`) de MuseScore Studio 4.7.4 (tag v4.7.4), Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Per-staff placement and vertical autoplace of measure numbers.
//!
//! A measure number is placed on its own staff after the text lines
//! (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1278-1287`),
//! before ottavas/pedals, lyrics, chord symbols, staff texts and voltas. Its
//! shape clears the staff's north or south skyline by `measureNumberMinDistance`
//! (`Autoplace::autoplaceMeasureElement`, `autoplace.cpp:128-200`), then joins
//! that skyline for the following passes (`systemlayout.cpp:1285-1286`).

use alloc::vec::Vec;
use core::ops::Range;

use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::layout::{place_text_kind_styled, staff_len, text_cap_height, text_font_em};
use crate::measure_number::{horizontal_anchor, should_show, MeasureNumberLayout};
use crate::measure_number_barline::{clear_barline, ink_pen_x};
use crate::skyline::{Skyline, SkylineLine};
use crate::staffs::StaffInfo;
use crate::style::{MEASURE_NUMBER_FONT_SIZE, SP, STAFF_HEIGHT};

/// Which visible staff receives numbers and on which side of a staff below
/// the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StaffTarget {
    pub position: usize,
    pub below: bool,
}

/// Places the measure numbers of one staff, at the point
/// `SystemLayout::layoutSystemElements` handles them (`systemlayout.cpp:1280-
/// 1287`), and adds their boxes to the staff's skyline.
///
/// `skyline` is the staff's skyline after the text lines (`allOtherSpanners`,
/// `systemlayout.cpp:1278`). The number items carry a system-level source
/// reference, as before; they are emitted into a temporary list carrying that
/// context and then appended to `out`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_staff(
    out: &mut DisplayList,
    ctx: &MeasureNumberLayout<'_>,
    target: StaffTarget,
    staff_y: i32,
    staff_mag: i32,
    autoplace_skyline: &Skyline,
    skyline: &mut Skyline,
) -> Range<usize> {
    let spec = ctx.spec;
    let em = text_font_em(
        spec,
        MEASURE_NUMBER_FONT_SIZE,
        spec.measure_number_font_spatium_dependent,
    );
    let h_placement = spec.measure_number_h_placement;
    let initial_barline = crate::decor::initial_barline_drawn(ctx.staffs, ctx.visible);
    let info = ctx
        .visible
        .get(target.position)
        .and_then(|&index| ctx.staffs.get(index));
    let lines = info.map_or(5, |staff| staff.lines);
    let staff_height = info.map_or(STAFF_HEIGHT, StaffInfo::height);

    // Number items keep the system-level source reference they had when they
    // were emitted before the staff loop (`SourceRef::system`).
    let mut temp = DisplayList::new(out.page);
    temp.set_system(ctx.system_index);
    let mut placed: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut measure_x = ctx.left;
    for (mi, grid) in ctx.grids.iter().enumerate() {
        // Room of the horizontal frames before the measure.
        measure_x += grid.lead;
        let index = ctx.system.first + mi;
        let Some(atom) = ctx.atoms.get(index) else {
            break;
        };
        if should_show(atom, index, ctx.atoms, spec, ctx.system.first) {
            let label = alloc::format!("{}", atom.numbering.saturating_add(1));
            let (anchor, collision_bar) =
                horizontal_anchor(atom, ctx, mi, grid, measure_x, initial_barline);
            let mut target_x = anchor;
            clear_barline(
                &mut target_x,
                collision_bar.as_ref(),
                measure_x,
                h_placement,
                target.below,
                target.position,
                ctx.staffs,
                ctx.visible,
            );
            let baseline = if target.below {
                // `layoutMeasureNumberBase` (`measurenumberlayout.cpp:128-138`):
                // below, the text top is at staff height plus
                // `measureNumberPosBelow` (2 sp); `lines == 1` adds
                // 2 spatia (`:132-136`).
                let top = staff_y
                    + staff_height
                    + spec.measure_number_pos_below
                    + if lines == 1 { 2 * SP } else { 0 };
                top + text_cap_height(&label, em, false)
            } else {
                // `layoutMeasureNumberBase` (`:139-148`) with the
                // `OFFSET` style `measureNumberPosAbove` (`textstyle.cpp:573`,
                // `textbase.cpp:2845-2846`): the baseline is at the staff top
                // plus that offset (-2 sp by default); `lines == 1` adds
                // -2 spatia (`:143-145`).
                staff_y + spec.measure_number_pos_above + if lines == 1 { -2 * SP } else { 0 }
            };
            // The glyph outline and the vertical position are scaled once by
            // `scale_staff_range` after the staff is built; the pen advances
            // inside the run use the same scaled em here.
            let pen_x = ink_pen_x(
                &label,
                staff_len(em, staff_mag),
                spec.measure_number_font_italic,
                h_placement,
                target_x,
            );
            let top = baseline - text_cap_height(&label, em, false);
            let start = temp.items.len();
            place_text_kind_styled(
                &mut temp,
                ItemKind::Text,
                &label,
                pen_x,
                top,
                em,
                false,
                spec.measure_number_font_italic,
                0,
                staff_mag,
            );
            let end = temp.items.len();
            if end > start {
                // `item->shape()` (`autoplace.cpp:164`) of a `TextBase` is
                // the tight box of its whole text block (`textlayout.cpp:
                // 370-373`): one rectangle for the number, not one per digit.
                let Some(mut union) = temp.items[start..end]
                    .iter()
                    .filter_map(|item| item.bbox(&temp))
                    .reduce(union_box)
                else {
                    measure_x += grid.end();
                    continue;
                };
                let dy = autoplace_dy(
                    &[union],
                    staff_y,
                    !target.below,
                    autoplace_skyline,
                    spec.measure_number_min_distance,
                );
                if dy != 0 {
                    for item in &mut temp.items[start..end] {
                        // `ldata->moveY(yd)` (`autoplace.cpp:192`): the whole
                        // number moves, not only one glyph.
                        item.translate_y(dy);
                    }
                    union.1 += dy;
                    union.3 += dy;
                }
                placed.push(union);
            }
        }
        measure_x += grid.end();
    }
    // `system->staff(mno->staffIdx())->skyline().add(bbox, mno)`
    // (`systemlayout.cpp:1285-1286`): every number enters its own staff's
    // skyline once all the numbers of the staff are placed. Numbers ignore
    // each other in `itemsShouldIgnoreEachOther` (`autoplace.cpp:416-425`),
    // so adding them after the loop is equivalent to the C++ add-after-each
    // order and keeps them from pushing one another.
    for (x0, y0, x1, y1) in placed {
        skyline.add(x0, y0 - staff_y, x1, y1 - staff_y, STAFF_HEIGHT, 0);
    }
    let start = out.items.len();
    // Already stamped with `SourceRef::system`; `push` would replace the
    // context saved in `out` with the staff/measure one.
    out.items.extend(temp.items);
    start..out.items.len()
}

fn union_box(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Adds the TextLine segments' shapes to `skyline` as MuseScore does:
/// `TLayout::layoutTextLineBaseSegment` adds each begin/end text as one
/// `TextBase::ldata()->bbox()` rectangle (`tlayout.cpp:6034-6043`) plus the
/// line and hook boxes. Our display list stores text as individual glyphs, so
/// consecutive glyphs of a run are merged back into one rectangle.
pub(crate) fn merge_text_line_runs(
    skyline: &mut Skyline,
    items: &[DisplayItem],
    out: &DisplayList,
    staff_y: i32,
) {
    #[derive(Clone, Copy)]
    struct Run {
        y: i32,
        size: i32,
        bold: bool,
        italic: bool,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    }
    let flush = |skyline: &mut Skyline, run: Option<Run>| {
        if let Some(run) = run {
            skyline.add(
                run.x0,
                run.y0 - staff_y,
                run.x1,
                run.y1 - staff_y,
                STAFF_HEIGHT,
                0,
            );
        }
    };
    let mut current: Option<Run> = None;
    for item in items {
        if item.kind != ItemKind::TextLine {
            flush(skyline, current.take());
            continue;
        }
        if let Geometry::Text {
            y,
            size,
            bold,
            italic,
            ..
        } = item.geometry
        {
            if let Some(bbox) = item.bbox(out) {
                if let Some(run) = current.as_mut() {
                    let gap = (size / 4).max(1);
                    if run.y == y
                        && run.size == size
                        && run.bold == bold
                        && run.italic == italic
                        && bbox.0 <= run.x1 + gap
                    {
                        run.x0 = run.x0.min(bbox.0);
                        run.y0 = run.y0.min(bbox.1);
                        run.x1 = run.x1.max(bbox.2);
                        run.y1 = run.y1.max(bbox.3);
                        continue;
                    }
                }
                flush(skyline, current.take());
                current = Some(Run {
                    y,
                    size,
                    bold,
                    italic,
                    x0: bbox.0,
                    y0: bbox.1,
                    x1: bbox.2,
                    y1: bbox.3,
                });
                continue;
            }
        }
        flush(skyline, current.take());
        if let Some((x0, y0, x1, y1)) = item.bbox(out) {
            skyline.add(x0, y0 - staff_y, x1, y1 - staff_y, STAFF_HEIGHT, 0);
        }
    }
    flush(skyline, current);
}

/// // Port of `Autoplace::autoplaceMeasureElement` (`autoplace.cpp:128-200`)
/// for a measure number: compare the number's shape against the staff's north
/// (above) or south (below) skyline and move it by `d + minDistance` when
/// `d > -minDistance`.
///
/// `minDistance` is `measureNumberMinDistance * staffMag` in MuseScore
/// (`styledef.cpp:1220`, `dom/measurenumber.cpp:37`, `autoplace.cpp:188`).
/// Here both the skyline and the number are still in the unscaled staff
/// frame: `scale_staff_range` multiplies the number's offset and ink by
/// `staffMag` once after the staff is built, so the unscaled style distance is
/// the right value here and must not be scaled a second time.
///
/// `itemsShouldIgnoreEachOther` (`autoplace.cpp:394-443`): a measure number
/// ignores only another measure number; the skyline passed here has no
/// numbers yet, so every element it holds constrains the number.
fn autoplace_dy(
    shape: &[(i32, i32, i32, i32)],
    staff_y: i32,
    above: bool,
    skyline: &Skyline,
    min_distance: i32,
) -> i32 {
    if shape.is_empty() {
        return 0;
    }
    // `SkylineLine sk(!above); sk.add(sh);` (`autoplace.cpp:169-170`): the
    // temporary line holds the number's shape without the inside-staff
    // filter of `Skyline::add`.
    let mut shape_line = SkylineLine::new(!above);
    for &(x0, y0, x1, y1) in shape {
        shape_line.push(x0, y0 - staff_y, x1, y1 - staff_y);
    }
    let distance = if above {
        // `d = sk.minDistance(filteredSkyline)` (`autoplace.cpp:171-172`).
        shape_line.min_distance(skyline.north(), 0)
    } else {
        // `d = filteredSkyline.minDistance(sk)` (`:175`).
        skyline.south().min_distance(&shape_line, 0)
    };
    let Some(d) = distance else {
        // No horizontal overlap: `Shape::minVerticalDistance` returns
        // `-DBL_MAX` (`shape.cpp:221-245`), which never passes the test.
        return 0;
    };
    if d > -min_distance {
        let mut dy = d + min_distance;
        if above {
            dy = -dy;
        }
        dy
    } else {
        0
    }
}
