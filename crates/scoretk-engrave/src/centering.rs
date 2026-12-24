// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/systemlayout.cpp`
// (`centerElementsBetweenStaves`, `elementShouldBeCenteredBetweenStaves`,
// `elementHasAnotherStackedOutside`, `centerElementBetweenStaves`), of
// `alignmentlayout.cpp` (`alignStaffCenteredItems`), of
// `Autoplace::itemsShouldIgnoreEachOther` (`autoplace.cpp`) and of
// `Instrument::isNormallyMultiStaveInstrument` (`dom/instrument.cpp`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Dynamics, expressions and hairpins centred between the staves of a grand
//! staff, once the staves of the page are at their final position.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::instruments::{MULTI_STAFF_SOUND_IDS, MULTI_STAFF_TEMPLATE_IDS};
use scoretk_core::model::{Instrument, Part};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{skyline_from_items, staff_len, PageSpec};
use crate::skyline::Skyline;
use crate::snapping::{chain, Node, NodeKind};
use crate::style::SP;

/// `dynamicsMinDistance` and `expressionMinDistance` (`styledef.cpp:769,1145`).
const TEXT_MIN_DISTANCE: i32 = SP / 2;
/// `hairpinMinDistance` (`styledef.cpp:1962`).
const HAIRPIN_MIN_DISTANCE: i32 = SP * 7 / 10;

/// `Instrument::isNormallyMultiStaveInstrument` (`dom/instrument.cpp:798`).
///
/// Without a template identifier (no `id` attribute, which the MuseScore
/// readers keep as an empty string, or another format), MuseScore deduces one:
/// `Instrument::updateInstrumentId` (`dom/instrument.cpp:1246`) picks a
/// template among those of the sound identifier. So a sound carried by these
/// families alone decides. Without sound either, only a name containing
/// "piano" is kept (`instrtemplate.cpp:761-766`); the weighted search by name
/// is not ported.
fn is_multi_staff_instrument(instrument: &Instrument) -> bool {
    match instrument.musescore_id.as_deref() {
        Some(id) if !id.is_empty() => MULTI_STAFF_TEMPLATE_IDS.contains(&id),
        _ => {
            let sound = instrument.id.trim();
            if sound.is_empty() {
                let name = instrument.track_name.to_lowercase();
                name.contains("piano") && !name.contains("drum")
            } else {
                MULTI_STAFF_SOUND_IDS.contains(&sound)
            }
        }
    }
}

/// `PageSpec::multi_staff_parts_mask`.
pub(crate) fn multi_staff_parts_mask(parts: &[Part]) -> u64 {
    parts
        .iter()
        .take(64)
        .enumerate()
        .filter(|(_, part)| is_multi_staff_instrument(&part.instrument))
        .fold(0, |mask, (i, _)| mask | (1u64 << i))
}

/// `offset().y() != propertyDefault(Pid::OFFSET).y()`: the offset read from
/// the file differs from the style position (`styledef.cpp:764-765,1137-1138`).
pub(crate) fn is_moved_by_hand(offset: Option<(i32, i32)>, dynamic: bool, below: bool) -> bool {
    let style = match (dynamic, below) {
        (true, true) => 2 * SP,
        (true, false) => -SP,
        (false, true) => SP * 5 / 2,
        (false, false) => -SP * 3 / 2,
    };
    offset.is_some_and(|(_, y)| y != style)
}

/// One visible staff of a system, as drawn.
pub(crate) struct CentringStaff {
    /// Its display items.
    pub items: Range<usize>,
    /// y of its top line.
    pub y: i32,
    pub part: usize,
    pub mag: i32,
    /// Its dynamics, expressions and hairpins.
    pub nodes: Vec<Node>,
}

/// Union of the boxes of a run of items.
fn bounds(out: &DisplayList, items: Range<usize>) -> Option<(i32, i32, i32, i32)> {
    out.items[items]
        .iter()
        .filter_map(|item| item.bbox(out))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// `itemsShouldIgnoreEachOther` (`autoplace.cpp:394`) between node `this` and
/// another node of the same staff.
fn ignores(nodes: &[Node], this: usize, other: usize) -> bool {
    let (a, b) = (&nodes[this], &nodes[other]);
    if this == other || a.before == Some(other) || a.after == Some(other) {
        return true;
    }
    match (a.kind, b.kind) {
        (NodeKind::Dynamic | NodeKind::Hairpin, NodeKind::Dynamic | NodeKind::Hairpin)
        | (NodeKind::Expression, NodeKind::Expression) => true,
        (NodeKind::Hairpin, _) | (_, NodeKind::Hairpin) => false,
        // A dynamic and an expression of the same segment.
        _ => a.at == b.at,
    }
}

/// Skyline of one staff without its bar lines, whose spanning strokes are not
/// part of MuseScore's skyline, and without the items `skip` rejects.
fn skyline(
    out: &DisplayList,
    spec: &PageSpec,
    staff: &CentringStaff,
    skip: impl Fn(usize, &DisplayItem) -> bool,
) -> Skyline {
    let kept: Vec<DisplayItem> = staff
        .items
        .clone()
        .filter(|&i| out.items[i].kind != ItemKind::BarLine && !skip(i, &out.items[i]))
        .map(|i| out.items[i])
        .collect();
    skyline_from_items(&kept, out, staff.y, spec, true)
}

/// `centerElementBetweenStaves`: moves node `index` of staff `position` to the
/// middle of the free space. Returns the room left above and below it, `None`
/// when it stays put.
fn center(
    out: &mut DisplayList,
    spec: &PageSpec,
    staffs: &mut [CentringStaff],
    position: usize,
    index: usize,
) -> Option<(i32, i32)> {
    let staff = &staffs[position];
    let node = &staff.nodes[index];
    let other = &staffs[if node.above {
        position - 1
    } else {
        position + 1
    }];
    let items = node.items.clone();
    let (x0, y0, x1, y1) = bounds(out, items.clone())?;
    let (x0, x1) = (x0 - spec.skyline_clearance, x1 + spec.skyline_clearance);
    let ignored = |i: usize| {
        (0..staff.nodes.len())
            .any(|n| ignores(&staff.nodes, index, n) && staff.nodes[n].items.contains(&i))
    };
    let own = skyline(out, spec, staff, |i, _| ignored(i));
    // `elementHasAnotherStackedOutside`.
    let stacked = if node.above {
        own.north()
            .min_at(x0, x1, 0)
            .is_some_and(|top| top + staff.y < y0)
    } else {
        own.south()
            .max_at(x0, x1, 0)
            .is_some_and(|bottom| bottom + staff.y > y1)
    };
    if stacked {
        return None;
    }
    let clear = skyline(out, spec, staff, |i, item| {
        ignored(i) || item.kind == ItemKind::Accidental
    });
    let next = skyline(out, spec, other, |_, _| false);
    let (upper, upper_y, lower, lower_y) = if node.above {
        (&next, other.y, &clear, staff.y)
    } else {
        (&clear, staff.y, &next, other.y)
    };
    let minimum = if node.kind == NodeKind::Hairpin {
        HAIRPIN_MIN_DISTANCE
    } else {
        TEXT_MIN_DISTANCE
    };
    let minimum = staff_len(minimum, staff.mag);
    let above = y0 - (upper.south().max_at(x0, x1, 0)? + upper_y) - minimum;
    let below = lower.north().min_at(x0, x1, 0)? + lower_y - y1 - minimum;
    let dy = (below - above) / 2;
    for item in &mut out.items[items] {
        item.translate_y(dy);
    }
    staffs[position].nodes[index].centre += dy;
    Some(((above + dy).max(0), (below - dy).max(0)))
}

/// `centerElementsBetweenStaves`: `staffs` are the visible staves of one
/// system, top to bottom.
pub(crate) fn center_between_staves(
    out: &mut DisplayList,
    spec: &PageSpec,
    mut staffs: Vec<CentringStaff>,
) {
    // The optical centres follow the staff magnification of their items.
    for staff in &mut staffs {
        for node in &mut staff.nodes {
            node.centre = staff.y + staff_len(node.centre - staff.y, staff.mag);
        }
    }
    let mut eligible: Vec<(usize, usize)> = Vec::new();
    for (position, staff) in staffs.iter().enumerate() {
        if staff.part >= 64 || spec.multi_staff_parts_mask & (1u64 << staff.part) == 0 {
            continue;
        }
        for (index, node) in staff.nodes.iter().enumerate() {
            let neighbour = if node.above {
                position.checked_sub(1)
            } else {
                Some(position + 1)
            };
            if !node.manual
                && neighbour
                    .and_then(|n| staffs.get(n))
                    .is_some_and(|other| other.part == staff.part)
            {
                eligible.push((position, index));
            }
        }
    }
    // Hairpins first, then the annotations in segment and staff order.
    eligible.sort_by_key(|&(position, index)| {
        let at = staffs[position].nodes[index].at;
        (at.is_some(), at, position)
    });
    // Room left above and below every node; none for those which stay.
    let mut room: Vec<Vec<(i32, i32)>> = staffs
        .iter()
        .map(|staff| vec![(0, 0); staff.nodes.len()])
        .collect();
    let mut centred = Vec::new();
    for (position, index) in eligible {
        if let Some(space) = center(out, spec, &mut staffs, position, index) {
            room[position][index] = space;
        }
        centred.push((position, index));
    }
    // `alignStaffCenteredItems`: a chain takes the average height of its
    // members, within the room of each of them.
    let mut aligned = Vec::new();
    for (position, index) in centred {
        if aligned.contains(&(position, index)) {
            continue;
        }
        let nodes = &mut staffs[position].nodes;
        let members = chain(nodes, index);
        let sum: i64 = members.iter().map(|&m| i64::from(nodes[m].centre)).sum();
        let mut average = (sum / members.len() as i64) as i32;
        for &m in &members {
            let (above, below) = room[position][m];
            let centre = nodes[m].centre;
            average = centre + (average - centre).clamp(-above, below);
        }
        for m in members {
            aligned.push((position, m));
            let dy = average - nodes[m].centre;
            for item in &mut out.items[nodes[m].items.clone()] {
                item.translate_y(dy);
            }
            nodes[m].centre = average;
        }
    }
}
