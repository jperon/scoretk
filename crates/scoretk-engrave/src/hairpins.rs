// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutHairpinSegment`, `layoutSystemSLine`), of
// `src/engraving/rendering/score/autoplace.cpp` (`autoplaceSpannerSegment`)
// and of `src/engraving/dom/hairpin.cpp` (`Hairpin::linePos`) of MuseScore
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

//! Hairpins (crescendo and diminuendo wedges), resolved against the compact
//! atoms like the curves of [`crate::curves`]: [`attach`] stores each hairpin
//! of a staff in the measures it spans, [`place_system`] draws it on a system.
//! Hairpins drawn as a line with a text (`cresc.`) are not handled.
//!
//! A dynamic or an expression at either end makes room for itself
//! (`manageHairpinSnapping`, `tlayout.cpp:3043-3109`). The model keeps no
//! voice for a direction, so any one of the staff on the same side counts.

use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::model::{Placement, Score, SegmentType, SpannerType, Tick};

use crate::atoms::MeasureAtom;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{shared_segment_x, staff_len, PageSpec, SharedMeasure};
use crate::skyline::Skyline;
use crate::style::{SP, STAFF_HEIGHT, THIN_BARLINE_WIDTH};

/// `hairpinPosAbove`/`hairpinPosBelow` (`styledef.cpp:281-288`): 1.75 sp
/// from the top line or from the bottom line.
const OFFSET: i32 = SP * 175 / 100;
/// Half of `hairpinHeight` (1.15 sp).
const HALF_HEIGHT: i32 = SP * 115 / 200;
/// `hairpinLineWidth` (0.12 sp).
const LINE_WIDTH: i32 = SP * 12 / 100;
/// `hairpinMinDistance` (`styledef.cpp:1962`, 0.7 sp).
const MIN_DISTANCE: i32 = SP * 7 / 10;

/// `autoplaceHairpinDynamicsDistance` (`styledef.cpp:754`, 0.5 sp).
const DYNAMICS_DISTANCE: i32 = SP / 2;

/// A dynamic or an expression drawn on the system.
pub(crate) struct Attached {
    /// Measure ordinal and source segment of the annotation.
    pub at: (usize, u16),
    pub below: bool,
    /// `false` for an expression.
    pub dynamic: bool,
    /// Its display items.
    pub items: Range<usize>,
}

impl Attached {
    /// Left and right edges of the drawn annotation.
    fn edges(&self, out: &DisplayList) -> Option<(i32, i32)> {
        out.items[self.items.clone()]
            .iter()
            .filter_map(|item| item.bbox(out))
            .fold(None, |edges, (x0, _, x1, _)| {
                Some(edges.map_or((x0, x1), |(l, r): (i32, i32)| (l.min(x0), r.max(x1))))
            })
    }
}

/// A position of the score, in atom coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HairpinAnchor {
    /// 0-based measure ordinal (`MeasureAtom::ordinal`).
    pub measure: usize,
    /// Source segment index; `None` for the bar line closing the measure.
    pub segment: Option<u16>,
}

/// One hairpin, stored in every measure it spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HairpinAtom {
    /// Unique within one staff.
    pub id: u32,
    pub crescendo: bool,
    /// Explicit `<direction>up`; otherwise the staff decides.
    pub above: bool,
    pub start: HairpinAnchor,
    pub end: HairpinAnchor,
    /// Segments whose dynamic or expression the hairpin snaps to
    /// (`findStartDynamicOrExpression`, `findEndDynamicOrExpression`).
    pub snap_start: Option<(usize, u16)>,
    pub snap_end: Option<(usize, u16)>,
}

/// Resolves the hairpins of one staff.
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        let SpannerType::Hairpin(kind) = spanner.kind else {
            continue;
        };
        if !spanner.visible || spanner.start.track.staff().index() != staff {
            continue;
        }
        let detail = spanner.hairpin.as_ref();
        if detail.is_some_and(|h| h.line || !h.begin_text.is_empty() || !h.end_text.is_empty()) {
            continue;
        }
        let Some(start) = start_anchor(score, spanner.start.tick) else {
            continue;
        };
        let Some(end) = end_anchor(score, spanner.end.tick) else {
            continue;
        };
        let hairpin = HairpinAtom {
            id,
            crescendo: kind == scoretk_core::model::HairpinType::Crescendo,
            above: detail.is_some_and(|h| h.placement == Placement::Above),
            start,
            end,
            snap_start: segment_at(score, spanner.start.tick),
            snap_end: (spanner.end.tick != spanner.start.tick)
                .then(|| segment_at(score, spanner.end.tick))
                .flatten(),
        };
        id += 1;
        for atom in atoms.iter_mut() {
            if atom.ordinal >= start.measure && atom.ordinal <= end.measure {
                atom.hairpins.push(hairpin);
            }
        }
    }
}

/// First chord/rest segment at or after `tick` (`Score::tick2rightSegment`).
fn start_anchor(score: &Score, tick: Tick) -> Option<HairpinAnchor> {
    score
        .measures
        .iter()
        .enumerate()
        .find_map(|(ordinal, measure)| {
            if tick >= measure.end_tick() {
                return None;
            }
            let segment = measure
                .segments
                .iter()
                .position(|s| s.kind == SegmentType::ChordRest && s.tick >= tick)?;
            Some(HairpinAnchor {
                measure: ordinal,
                segment: Some(segment as u16),
            })
        })
}

/// The chord/rest segment exactly at `tick`, where annotations sit.
fn segment_at(score: &Score, tick: Tick) -> Option<(usize, u16)> {
    let anchor = start_anchor(score, tick)?;
    let segment = anchor.segment?;
    (score.measures[anchor.measure].segments[usize::from(segment)].tick == tick)
        .then_some((anchor.measure, segment))
}

/// `Hairpin::linePos(Grip::END)` (`hairpin.cpp`): a hairpin ending on a
/// measure boundary ends on the bar line before it.
fn end_anchor(score: &Score, tick: Tick) -> Option<HairpinAnchor> {
    if let Some(ordinal) = score.measures.iter().position(|m| m.end_tick() == tick) {
        return Some(HairpinAnchor {
            measure: ordinal,
            segment: None,
        });
    }
    start_anchor(score, tick)
}

/// The system a staff's hairpins are drawn on, in page coordinates.
pub(crate) struct HairpinPage<'a> {
    /// Atoms of the system's measures, for this staff.
    pub atoms: &'a [MeasureAtom],
    pub grids: &'a [SharedMeasure],
    /// Left x of each measure.
    pub measure_xs: &'a [i32],
    /// Top line of the staff.
    pub y: i32,
    pub part: usize,
    /// `dynamicsHairpinsAboveForVocalStaves` on a vocal staff
    /// (`styledef.cpp:758`).
    pub vocal_above: bool,
    pub staff_mag: i32,
    pub spec: &'a PageSpec,
}

impl HairpinPage<'_> {
    /// x of an anchor on this system; `None` when it is on another one.
    fn x(&self, anchor: HairpinAnchor) -> Option<i32> {
        let measure = self
            .atoms
            .iter()
            .position(|atom| atom.ordinal == anchor.measure)?;
        let left = self.measure_xs[measure];
        let grid = &self.grids[measure];
        Some(match anchor.segment {
            Some(segment) => {
                let base = grid.bases.get(usize::from(segment)).copied().unwrap_or(0);
                shared_segment_x(base, segment, grid, left)
            }
            // A bar line segment starts at the left of its stroke.
            None => left + grid.end() - THIN_BARLINE_WIDTH / 2,
        })
    }

    /// `Hairpin::linePos(Grip::END)`: one spatium before the end segment.
    fn end_x(&self, anchor: HairpinAnchor) -> Option<i32> {
        Some(self.x(anchor)? - staff_len(SP, self.staff_mag))
    }
}

/// Draws the hairpins of one staff of a system. `skyline` holds the ink of
/// the staff without the dynamics, which hairpins ignore
/// (`Autoplace::itemsShouldIgnoreEachOther`), and without the expressions of
/// `attached`, ignored only by the hairpin snapped to them.
pub(crate) fn place_system(
    out: &mut DisplayList,
    page: &HairpinPage<'_>,
    skyline: &Skyline,
    attached: &[Attached],
) {
    let mut hairpins: Vec<HairpinAtom> = Vec::new();
    for atom in page.atoms {
        for hairpin in &atom.hairpins {
            if !hairpins.iter().any(|h| h.id == hairpin.id) {
                hairpins.push(*hairpin);
            }
        }
    }
    hairpins.sort_by_key(|h| h.id);
    for hairpin in hairpins {
        let (Some(x), Some(end)) = (page.x(hairpin.start), page.end_x(hairpin.end)) else {
            continue;
        };
        let above = hairpin.above || page.vocal_above;
        // `manageHairpinSnapping`: an expression wins over a dynamic at the
        // start, a dynamic over an expression at the end.
        let snapped = |at: Option<(usize, u16)>, dynamic: bool| {
            attached
                .iter()
                .filter(|a| Some(a.at) == at && a.below != above)
                .max_by_key(|a| a.dynamic == dynamic)
        };
        let before = snapped(hairpin.snap_start, false);
        let after = snapped(hairpin.snap_end, true);
        let distance = staff_len(DYNAMICS_DISTANCE, page.staff_mag);
        let (mut x, mut end) = (x, end);
        if let Some((_, right)) = before.and_then(|a| a.edges(out)) {
            x = x.max(right + distance);
        }
        if let Some((left, _)) = after.and_then(|a| a.edges(out)) {
            // Shortened to make room, or extended across a gap over 3 sp.
            let limit = left - distance;
            if limit < end || limit - end > staff_len(3 * SP, page.staff_mag) {
                end = limit;
            }
        }
        // `layoutHairpinSegment`: never shorter than one spatium.
        let end = end.max(x + staff_len(SP, page.staff_mag));
        let mut skyline = skyline.clone();
        for a in attached.iter().filter(|a| !a.dynamic) {
            let is = |other: Option<&Attached>| other.is_some_and(|o| o.items == a.items);
            if !is(before) && !is(after) {
                skyline.merge(crate::layout::skyline_from_items(
                    &out.items[a.items.clone()],
                    out,
                    page.y,
                    page.spec,
                    true,
                ));
            }
        }
        let line = if above {
            -OFFSET
        } else {
            STAFF_HEIGHT + OFFSET
        };
        let (start_half, end_half) = if hairpin.crescendo {
            (0, HALF_HEIGHT)
        } else {
            (HALF_HEIGHT, 0)
        };
        // `autoplaceSpannerSegment`: the segment's whole box is pushed away
        // from the staff until it clears the skyline by the minimum distance.
        let extent = start_half.max(end_half) + LINE_WIDTH / 2;
        let line = if above {
            skyline
                .north()
                .min_at(x, end, 0)
                .map_or(line, |top| line.min(top - MIN_DISTANCE - extent))
        } else {
            skyline
                .south()
                .max_at(x, end, 0)
                .map_or(line, |bottom| line.max(bottom + MIN_DISTANCE + extent))
        };
        let centre = page.y + line - LINE_WIDTH / 2;
        out.set_measure(hairpin.start.measure, page.part);
        out.set_note(None);
        for side in [-1, 1] {
            out.push(DisplayItem::beam(
                ItemKind::Hairpin,
                x,
                centre + side * start_half,
                end,
                centre + side * end_half,
                LINE_WIDTH,
            ));
        }
    }
}
