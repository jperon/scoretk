// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage partiel de `src/engraving/rendering/score/tupletlayout.cpp`,
// `src/engraving/rendering/score/autoplace.cpp` et
// `src/engraving/rendering/score/tlayout.cpp` (`fillTupletShape`) de MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026 : la forme d'un n-olet est une liste de
// rectangles et l'horizon une `Skyline` sans pointeurs d'objets.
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

//! Ordering, manual offsets and automatic placement of n-olets
//! (`TupletLayout::layoutTupletAndNestedTuplets`, `tupletlayout.cpp:94-109`;
//! `Autoplace::autoplaceMeasureElement`, `autoplace.cpp:128-202`).

use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::model::UserOffset;

use crate::atoms::Atom;
use crate::cross_staff::{merge_moved, own_items, PlacedMoved};
use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::layout::{self, PageSpec};
use crate::skyline::{Skyline, SkylineLine};
use crate::style::{SP, STAFF_HEIGHT};

/// Orders the n-olet groups of a staff as
/// `TupletLayout::layoutTupletAndNestedTuplets` does (`tupletlayout.cpp:94-109`)
/// from `SystemLayout::layoutTuplets` (`systemlayout.cpp:1745-1759`): inner
/// n-olets first, recursively, and a parent after its nested tuplets.
pub(crate) fn order_groups(
    groups: Vec<(usize, Vec<usize>)>,
    events: &[(i32, &Atom)],
) -> Vec<(usize, Vec<usize>)> {
    // `Tuplet::elements()` walk in reverse order: siblings are visited last
    // first, the parent is laid out last (`tupletlayout.cpp:95-108`).
    let first_event = |id: usize| {
        groups
            .iter()
            .find(|(group, _)| *group == id)
            .and_then(|(_, members)| members.first().copied())
            .unwrap_or(usize::MAX)
    };
    let parent_of = |id: usize| -> Option<usize> {
        events.iter().find_map(|(_, event)| {
            let position = event.tuplets.iter().position(|tuplet| tuplet.id == id)?;
            let parent = event.tuplets.get(position + 1)?;
            // Every element of the chain carries the same parent link; the
            // first event is enough to read it.
            Some(parent.id)
        })
    };
    let mut children: Vec<Vec<usize>> = alloc::vec![Vec::new(); groups.len()];
    let mut tops: Vec<usize> = Vec::new();
    for (index, (id, _)) in groups.iter().enumerate() {
        let parent =
            parent_of(*id).and_then(|parent| groups.iter().position(|(group, _)| *group == parent));
        match parent {
            Some(parent) => children[parent].push(index),
            None => tops.push(index),
        }
    }
    let by_reverse_position = |indices: &mut Vec<usize>| {
        indices.sort_by(|&left, &right| {
            first_event(groups[right].0).cmp(&first_event(groups[left].0))
        });
    };
    by_reverse_position(&mut tops);
    for list in &mut children {
        by_reverse_position(list);
    }
    fn visit(index: usize, children: &[Vec<usize>], order: &mut Vec<usize>) {
        for &child in &children[index] {
            visit(child, children, order);
        }
        order.push(index);
    }
    let mut order = Vec::with_capacity(groups.len());
    for &top in &tops {
        visit(top, &children, &mut order);
    }
    let mut slots: Vec<Option<(usize, Vec<usize>)>> = groups.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| slots[index].take())
        .collect()
}

/// Adds the user bracket offsets (`item->p1() += item->userP1();
/// item->p2() += item->userP2()`, `tupletlayout.cpp:533-534`), stored in
/// staff spaces (`TRead::read(Tuplet*)`, `read410/tread.cpp:1609-1612`).
pub(crate) fn apply_user_points(
    p1: &mut (i32, i32),
    p2: &mut (i32, i32),
    user_p1: UserOffset,
    user_p2: UserOffset,
) {
    let fixed = |value: f64| (value * f64::from(SP)).round() as i32;
    p1.0 += fixed(user_p1.x);
    p1.1 += fixed(user_p1.y);
    p2.0 += fixed(user_p2.x);
    p2.1 += fixed(user_p2.y);
}

/// Staff horizon at the time `TupletLayout::layout` runs.
///
/// // Port of `SystemLayout::layoutSystemElements`
/// (`systemlayout.cpp:1221-1236`) and `createSkylines` (`:1609-1743`): at
/// this point the staff skyline holds the staff lines, bar lines, time
/// signatures, chord/rest shapes (noteheads, stems, beams, grace notes,
/// tremolos, arpeggios), ties (`layoutTiesAndBends`, `:1223`), close-to-note
/// articulations (`ChordLayout::layoutArticulations2`, `chordlayout.cpp:1166`)
/// and fingerings (`ChordLayout::layoutChordBaseFingering`). Slurs are
/// processed after tuplets (`processLines(slurs)`, `:1242`) and are therefore
/// not in this horizon.
pub(crate) fn horizon(
    out: &DisplayList,
    range: Range<usize>,
    moved: &[PlacedMoved],
    position: usize,
    staff_y: i32,
    spec: &PageSpec,
) -> Skyline {
    let own = own_items(&out.items, range, moved);
    // Slurs are laid out after tuplets (`systemlayout.cpp:1242`). Beams enter
    // the skyline with their slanted staircase shape (`Beam::addSkyline`,
    // `dom/beam.cpp:663-671`, `BeamSegment::shape`, `:819-865`), not with
    // their bounding box: a sloped beam's bbox would raise a n-olet number
    // by up to half the beam slant.
    let filtered: Vec<DisplayItem> = own
        .iter()
        .copied()
        .filter(|item| !matches!(item.kind, ItemKind::Slur | ItemKind::Beam))
        .collect();
    let mut skyline = layout::skyline_from_items(&filtered, out, staff_y, spec, false);
    for item in own.iter().filter(|item| item.kind == ItemKind::Beam) {
        add_beam_shape(&mut skyline, item, staff_y);
    }
    merge_moved(&mut skyline, out, moved, position, staff_y, spec, false);
    skyline
}

/// Adds one beam to both sides of the skyline with the staircase shape of
/// `BeamSegment::shape` (`dom/beam.cpp:819-865`): the beam is cut into
/// `max(floor(horizontalLength / spatium), 1)` rectangles along its top edge
/// (`Geometry::Beam` carries the top edge, C++ carries the centre line).
fn add_beam_shape(skyline: &mut Skyline, item: &DisplayItem, staff_y: i32) {
    let Geometry::Beam {
        x1,
        y1,
        x2,
        y2,
        width,
    } = item.geometry
    else {
        return;
    };
    let (start_x, start_y, end_x, end_y) = if x1 <= x2 {
        (x1, y1, x2, y2)
    } else {
        (x2, y2, x1, y1)
    };
    let length = end_x - start_x;
    if length <= 0 {
        return;
    }
    let count = (length / SP).max(1);
    let horizontal_step = f64::from(length) / f64::from(count);
    let vertical_step = f64::from(end_y - start_y) / f64::from(count);
    for index in 0..count {
        let x = f64::from(start_x) + f64::from(index) * horizontal_step;
        let y = f64::from(start_y) + f64::from(index) * vertical_step;
        let left = x.round() as i32;
        let right = (x + horizontal_step).round() as i32;
        let top = y.round() as i32;
        let bottom = top + width;
        skyline.add(
            left,
            top - staff_y,
            right,
            bottom - staff_y,
            STAFF_HEIGHT,
            0,
        );
    }
}

/// One rectangle of a `Shape` in page coordinates.
type Rect = (i32, i32, i32, i32);

/// // Port of the `tupletRect` lambda of `TLayout::fillTupletShape`
/// (`tlayout.cpp:6407-6426`): a slanted bracket segment becomes a staircase
/// of rectangles of `height` (`tupletBracketHookHeight`), one side of the
/// line toward the staff, in two steps per spatium.
fn tuplet_rect(p1: (i32, i32), p2: (i32, i32), height: i32, is_up: bool, out: &mut Vec<Rect>) {
    let x_length = f64::from(p2.0 - p1.0);
    if x_length == 0.0 {
        return;
    }
    let steps = 2.0 * (x_length / f64::from(SP)).ceil();
    if steps.is_nan() || steps <= 0.0 || steps > 1.0e6 {
        return;
    }
    let steps = steps as i64;
    let x_step = x_length / steps as f64;
    let y_step = f64::from(p2.1 - p1.1) / steps as f64;
    let rect_height = if is_up {
        f64::from(height)
    } else {
        -f64::from(height)
    } - y_step;
    let mut x_cur = f64::from(p1.0);
    let mut y_cur = f64::from(p1.1) + y_step;
    for _ in 0..steps {
        let x0 = x_cur;
        let x1 = x_cur + x_step;
        let y0 = y_cur;
        let y1 = y_cur + rect_height;
        let (left, right) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let (top, bottom) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        let left = left.round() as i32;
        let right = right.round() as i32;
        let top = top.round() as i32;
        let bottom = bottom.round() as i32;
        if right > left && bottom > top {
            out.push((left, top, right, bottom));
        }
        x_cur += x_step;
        y_cur += y_step;
    }
}

/// Shape of one n-olet in page coordinates: the bracket lines (staircase
/// rectangles) and the number text box, NOT the item's bounding box
/// (`TLayout::fillTupletShape`, `tlayout.cpp:6402-6437`).
fn tuplet_shape(
    out: &DisplayList,
    item_start: usize,
    is_up: bool,
    bracket_l: &[(i32, i32)],
    bracket_r: &[(i32, i32)],
    hook_height: i32,
) -> Vec<Rect> {
    let mut shape = Vec::new();
    for pair in bracket_l.windows(2) {
        tuplet_rect(pair[0], pair[1], hook_height, is_up, &mut shape);
    }
    for pair in bracket_r.windows(2) {
        tuplet_rect(pair[0], pair[1], hook_height, is_up, &mut shape);
    }
    // `s.add(item->number()->ldata()->bbox().translated(pos))`: the number's
    // ink box, drawn as its text glyph items (`place_number`).
    let mut number: Option<Rect> = None;
    for item in &out.items[item_start..] {
        if item.kind != ItemKind::Tuplet || !matches!(item.geometry, Geometry::Text { .. }) {
            continue;
        }
        let Some(bbox) = item.bbox(out) else {
            continue;
        };
        number = Some(match number {
            None => bbox,
            Some(old) => (
                old.0.min(bbox.0),
                old.1.min(bbox.1),
                old.2.max(bbox.2),
                old.3.max(bbox.3),
            ),
        });
    }
    if let Some(bbox) = number {
        shape.push(bbox);
    }
    shape
}

/// // Port of `Autoplace::autoplaceMeasureElement` (`autoplace.cpp:128-202`)
/// for a n-olet: measure the n-olet's shape against the staff horizon and
/// move it vertically by `minDistance = tupletMinDistance * staffMag`
/// (`styledef.cpp:1974`, `dom/tuplet.cpp:58`). The chosen side of the skyline
/// then receives the moved shape (`add = true`, `tupletlayout.cpp:90`).
///
/// `itemsShouldIgnoreEachOther` (`autoplace.cpp:394-443`): a `TUPLET`
/// ignores itself (absent from our horizon) and, when `tupletOutOfStaff` is
/// false, the staff lines and other tuplets. `tupletOutOfStaff` is true by
/// default (`styledef.cpp:715`) and `tuplet.rs` keeps that branch, so the
/// n-olet clears everything in the horizon, including inner n-olets.
#[allow(clippy::too_many_arguments)]
pub(crate) fn autoplace(
    out: &mut DisplayList,
    item_start: usize,
    is_up: bool,
    bracket_l: &[(i32, i32)],
    bracket_r: &[(i32, i32)],
    hook_height: i32,
    staff_y: i32,
    mag: i32,
    horizon: &mut Skyline,
) {
    let shape = tuplet_shape(out, item_start, is_up, bracket_l, bracket_r, hook_height);
    if shape.is_empty() {
        return;
    }
    // `minDistance = item->minDistance().val() * sp * staffMag(item)`
    // (`autoplace.cpp:152-153, 188`): `tupletMinDistance` is 0.5 sp.
    let min_distance = layout::staff_len(SP / 2, mag);
    let local = |rect: Rect| -> Rect { (rect.0, rect.1 - staff_y, rect.2, rect.3 - staff_y) };
    let mut shape_line = SkylineLine::new(is_up);
    for &rect in &shape {
        let (x0, y0, x1, y1) = local(rect);
        shape_line.push(x0, y0, x1, y1);
    }
    let distance = if is_up {
        // `sk = SkylineLine(!above)` with `sk.add(sh)`, then
        // `d = sk.minDistance(filteredSkyline)` (`autoplace.cpp:169-174`):
        // shape above the north skyline.
        shape_line.min_distance(horizon.north(), 0)
    } else {
        // `d = filteredSkyline.minDistance(sk)` (`autoplace.cpp:175-176`):
        // shape below the south skyline.
        horizon.south().min_distance(&shape_line, 0)
    };
    let mut moved = shape;
    if let Some(d) = distance {
        if d > -min_distance {
            let mut dy = d + min_distance;
            if is_up {
                dy = -dy;
            }
            if dy != 0 {
                for item in &mut out.items[item_start..] {
                    item.translate_y(dy);
                }
                for rect in &mut moved {
                    rect.1 += dy;
                    rect.3 += dy;
                }
            }
        }
    }
    // `if (add && item->addToSkyline()) staffSkyline.add(sh)`
    // (`autoplace.cpp:197-199`), on the chosen side only.
    let line = if is_up {
        horizon.north_mut()
    } else {
        horizon.south_mut()
    };
    for rect in moved {
        let (x0, y0, x1, y1) = local(rect);
        line.add(x0, y0, x1, y1, STAFF_HEIGHT);
    }
}
