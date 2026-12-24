// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutTextLineBaseSegment`, `layoutSystemSLine`), of
// `src/engraving/rendering/score/tdraw.cpp` (`drawTextLineBaseSegment`), of
// `src/engraving/rendering/score/autoplace.cpp` (`autoplaceSpannerSegment`)
// and of `src/engraving/dom/ottava.cpp` (`Ottava::linePos`) of MuseScore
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

//! Ottava lines: [`attach`] stores each one of a staff in the measures it
//! spans, as [`crate::hairpins`] does, and [`place_system`] draws the part
//! on a system. The split between systems and the anchors are those of the
//! hairpins (`SLine` in MuseScore).

use alloc::vec::Vec;

use scoretk_core::model::{OttavaType, Score, SpannerType};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed, Glyph};

use crate::atoms::MeasureAtom;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::hairpins::{segment_before, start_anchor, HairpinAnchor, HairpinPage};
use crate::layout::staff_len;
use crate::skyline::Skyline;
use crate::style::{SP, STAFF_HEIGHT};

/// `ottavaPosAbove`/`ottavaPosBelow` (`styledef.cpp:671-672`): 2 sp from the
/// top line or from the bottom line.
const OTTAVA_OFFSET: i32 = 2 * SP;
/// `ottavaLineWidth` (0.11 sp, `styledef.cpp:675`).
const LINE_WIDTH: i32 = SP * 11 / 100;
/// `ottavaHookAbove`/`ottavaHookBelow` (1 sp, `styledef.cpp:673-674`).
const OTTAVA_HOOK: i32 = SP;
/// `ottavaDashLineLen` and `ottavaDashGapLen` (`styledef.cpp:677-678`), in
/// line widths.
const DASH: i32 = 6;
const GAP: i32 = 6;
/// `gapBetweenTextAndLine` (`TextLineBase`, 0.5 sp).
const TEXT_GAP: i32 = SP / 2;
/// `ottavaMinDistance` (0.7 sp, `styledef.cpp:1964`).
const OTTAVA_MIN_DISTANCE: i32 = SP * 7 / 10;

/// One ottava, stored in every measure it spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineAtom {
    /// Unique within one staff.
    pub id: u32,
    pub kind: OttavaType,
    pub start: HairpinAnchor,
    /// The last chord/rest segment before the end of the line.
    pub end: HairpinAnchor,
    /// The first chord/rest segment from the end of the line on.
    pub next: Option<HairpinAnchor>,
}

/// Resolves the ottavas of one staff.
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        let SpannerType::Ottava(kind) = spanner.kind else {
            continue;
        };
        if !spanner.visible || spanner.start.track.staff().index() != staff {
            continue;
        }
        let Some(start) = start_anchor(score, spanner.start.tick) else {
            continue;
        };
        let Some(end) = segment_before(score, spanner.end.tick) else {
            continue;
        };
        let line = LineAtom {
            id,
            kind,
            start,
            end,
            next: start_anchor(score, spanner.end.tick),
        };
        id += 1;
        for atom in atoms.iter_mut() {
            if atom.ordinal >= start.measure && atom.ordinal <= end.measure {
                atom.lines.push(line);
            }
        }
    }
}

/// A box of a segment, in the coordinates of its items.
type Box4 = (i32, i32, i32, i32);

/// The part of a line on one system, built around `y = 0` on the line axis
/// and moved to its place by [`autoplace`].
struct Segment {
    measure: usize,
    items: Vec<DisplayItem>,
    boxes: Vec<Box4>,
}

/// Draws the ottavas of one staff of a system. `skyline` holds the ink of the
/// staff; `staff_start` is the index of the staff's first display item.
/// Returns the range of the items drawn.
pub(crate) fn place_system(
    out: &mut DisplayList,
    page: &HairpinPage<'_>,
    skyline: &Skyline,
    staff_start: usize,
) -> core::ops::Range<usize> {
    let first_drawn = out.items.len();
    let mut lines: Vec<LineAtom> = Vec::new();
    for atom in page.atoms {
        for line in &atom.lines {
            if !lines.iter().any(|l| l.id == line.id) {
                lines.push(*line);
            }
        }
    }
    lines.sort_by_key(|l| l.id);
    let staff_end = out.items.len();
    // `SystemLayout::processLines`: the segments are autoplaced one by one,
    // then all of them enter the skyline.
    let mut segments = Vec::new();
    for line in lines {
        if let Some(segment) = ottava(out, page, &line, staff_start..staff_end) {
            segments.push(segment);
        }
    }
    for segment in segments {
        let above = matches!(segment.0, OttavaType::OctaveUp | OttavaType::FifteenthUp);
        let segment = segment.1;
        let offset = if above {
            -OTTAVA_OFFSET
        } else {
            STAFF_HEIGHT + OTTAVA_OFFSET
        };
        let axis = autoplace(skyline, &segment.boxes, offset, above, OTTAVA_MIN_DISTANCE);
        out.set_measure(segment.measure, page.part);
        out.set_note(None);
        for mut item in segment.items {
            item.translate_y(page.y + axis);
            out.push(item);
        }
    }
    first_drawn..out.items.len()
}

/// `Autoplace::autoplaceSpannerSegment`: the axis of a segment at its style
/// `offset`, pushed away from the staff until every box of its shape clears
/// the skyline by `distance`. Boxes are relative to the axis.
fn autoplace(skyline: &Skyline, boxes: &[Box4], offset: i32, above: bool, distance: i32) -> i32 {
    boxes.iter().fold(offset, |axis, &(x0, y0, x1, y1)| {
        if above {
            skyline
                .north()
                .min_at(x0, x1, 0)
                .map_or(axis, |top| axis.min(top - distance - y1))
        } else {
            skyline
                .south()
                .max_at(x0, x1, 0)
                .map_or(axis, |bottom| axis.max(bottom + distance - y0))
        }
    })
}

/// The segment of an ottava on this system.
fn ottava(
    out: &DisplayList,
    page: &HairpinPage<'_>,
    line: &LineAtom,
    staff: core::ops::Range<usize>,
) -> Option<(OttavaType, Segment)> {
    let (first, last) = (page.atoms.first()?, page.atoms.last()?);
    let begins = line.start.measure >= first.ordinal;
    let ends = line.end.measure <= last.ordinal;
    let mag = page.staff_mag;
    let x = if begins {
        page.x(line.start)?
    } else {
        page.continuation_x
    };
    let width = staff_len(LINE_WIDTH, mag);
    let end = if ends {
        // `Ottava::linePos(Grip::END)`: one spatium after the end chord,
        // without overlapping the following segment.
        let next = line.next.and_then(|anchor| page.x(anchor));
        let right = out.items[staff]
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Notehead | ItemKind::Rest | ItemKind::Flag | ItemKind::Dot
                )
            })
            .filter_map(|item| item.bbox(out))
            .filter(|&(x0, _, _, _)| x0 >= x && next.is_none_or(|next| x0 < next))
            .map(|(_, _, x1, _)| x1)
            .max();
        let end = right.or_else(|| page.x(line.end))? + staff_len(SP, mag);
        next.map_or(end, |next| end.min(next)) - width / 2
    } else {
        page.open_end_x()
    };
    let above = matches!(line.kind, OttavaType::OctaveUp | OttavaType::FifteenthUp);
    let name = match line.kind {
        OttavaType::OctaveUp | OttavaType::OctaveDown => "ottava",
        OttavaType::FifteenthUp | OttavaType::FifteenthDown => "quindicesima",
    };
    let symbol: &Glyph = glyph(name)?;
    let index = glyph_index(name)?;
    let [left, bottom, right, top] = symbol.bbox.map(units_to_fixed);
    // `alignBaseLine`: `ottavaTextAlignAbove` is TOP, `...Below` BASELINE.
    let baseline = if above {
        top - LINE_WIDTH / 2
    } else {
        LINE_WIDTH / 2
    };
    let mut segment = Segment {
        measure: if begins {
            line.start.measure
        } else {
            first.ordinal
        },
        items: Vec::new(),
        boxes: Vec::new(),
    };
    segment
        .items
        .push(DisplayItem::glyph(ItemKind::Ottava, index, x, baseline));
    segment.boxes.push((
        x + staff_len(left, mag),
        baseline - top,
        x + staff_len(right, mag),
        baseline - bottom,
    ));
    let from = x + staff_len(right + TEXT_GAP, mag);
    // No line when the text leaves no room for it.
    if from <= end {
        let hook = ends.then_some(if above { OTTAVA_HOOK } else { -OTTAVA_HOOK });
        // A dashed line goes on by half its width to the corner of the hook.
        let to = if hook.is_some() { end + width / 2 } else { end };
        for (a, b) in dashes(from, to, width) {
            segment.items.push(DisplayItem::beam(
                ItemKind::Ottava,
                a,
                -LINE_WIDTH / 2,
                b,
                -LINE_WIDTH / 2,
                LINE_WIDTH,
            ));
        }
        segment
            .boxes
            .push((from, -LINE_WIDTH / 2, to, LINE_WIDTH / 2));
        if let Some(height) = hook {
            let (y0, y1) = if height > 0 {
                (-LINE_WIDTH / 2, height)
            } else {
                (height, LINE_WIDTH / 2)
            };
            segment.items.push(DisplayItem::rect(
                ItemKind::Ottava,
                end - width / 2,
                y0,
                LINE_WIDTH,
                y1 - y0,
            ));
            segment
                .boxes
                .push((end - width / 2, y0, end + width / 2, y1));
        }
    }
    Some((line.kind, segment))
}

/// `distributedDashPattern` (`tdraw.cpp`): as many dashes of [`DASH`] line
/// widths as fit with gaps of about [`GAP`], the line starting and ending
/// with one. A line too short for two is solid.
fn dashes(from: i32, to: i32, width: i32) -> Vec<(i32, i32)> {
    let length = to - from;
    let dash = DASH * width;
    let count = (length / ((DASH + GAP) * width).max(1)).max(1);
    let gap = (length - dash * (count + 1)) / count;
    if gap <= 0 {
        return alloc::vec![(from, to)];
    }
    (0..=count)
        .map(|i| {
            let start = from + i * (dash + gap);
            (start, if i == count { to } else { start + dash })
        })
        .collect()
}
