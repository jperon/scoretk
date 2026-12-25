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
//! Those drawn as a line with a text (`cresc.`) are placed here too and drawn
//! by [`crate::hairpin_lines`]; the texts of a wedge (`mf <`) are measured and
//! drawn by [`crate::hairpin_text`].
//!
//! A dynamic or an expression at either end makes room for itself
//! (`manageHairpinSnapping`, `tlayout.cpp:3043-3109`). The model keeps no
//! voice for a direction, so any one of the staff on the same side counts.
//! [`crate::snapping`] then aligns a hairpin with what it snapped to.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use scoretk_core::model::{Placement, Score, SegmentType, SpannerType, Tick};

use crate::atoms::MeasureAtom;
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::folded_line_ends::hairpin_end_anchor;
use crate::folded_measures::{
    atom_containing, atom_covers_span, atom_ending_at_tick, atom_last_measure, begins_on_system,
    ends_on_system, folded_chord_anchor, is_folded, segment_before_anchor,
};
use crate::hairpin_lines::HairpinLine;
use crate::hairpin_text::{HairpinText, WedgeTexts};
use crate::layout::{shared_segment_x, staff_len, PageSpec, SharedMeasure};
use crate::skyline::Skyline;
use crate::style::{SP, STAFF_HEIGHT};

/// Half of `hairpinHeight` (1.15 sp).
const HALF_HEIGHT: i32 = SP * 115 / 200;
/// Half of `hairpinContHeight` (0.5 sp): the narrow side of a hairpin
/// broken between two systems.
const HALF_CONT_HEIGHT: i32 = SP / 4;
/// Radius of the `niente` circle: half of 0.6 sp (`tlayout.cpp:2942-2944`).
const TIP_RADIUS: i32 = SP * 3 / 10;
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
    /// y of its optical centre (`AlignmentLayout::yOpticalCenter`).
    pub centre: i32,
    /// A dynamic ending with a forte sign (kerning of an expression).
    pub forte: bool,
    /// The dynamic an expression snapped to, as an index in the same list.
    pub snapped_to: Option<usize>,
    /// Moved vertically away from its style position.
    pub manual: bool,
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
    /// Position inside a chord/rest span when the anchor falls at an instant
    /// without segment (`Spanner::startSegment`/`endSegment`,
    /// `dom/spanner.cpp:1065-1130`, and
    /// `MeasureLayout::layoutTimeTickAnchors`, `measurelayout.cpp:3038-3082`).
    pub time: Option<crate::timetick::Anchor>,
}

/// One hairpin, stored in every measure it spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HairpinAtom {
    /// Unique within one staff.
    pub id: u32,
    pub crescendo: bool,
    /// Circled tip (`hairpinCircledTip`).
    pub niente: bool,
    /// Drawn as a line with a text instead of a wedge.
    pub line: Option<Arc<HairpinLine>>,
    /// Texts at the ends of a wedge.
    pub text: Option<Arc<HairpinText>>,
    /// Placed above by the source.
    pub above: bool,
    /// The source states the side; otherwise the staff may move it above.
    pub explicit: bool,
    pub start: HairpinAnchor,
    pub end: HairpinAnchor,
    /// Segments whose dynamic or expression the hairpin snaps to
    /// (`findStartDynamicOrExpression`, `findEndDynamicOrExpression`).
    pub snap_start: Option<(usize, u16)>,
    pub snap_end: Option<(usize, u16)>,
    /// The end is the first chord/rest of the atom following a folded
    /// multi-measure rest (`Hairpin::linePos`, `dom/hairpin.cpp:802-825`).
    pub folded_mmrest_end: bool,
}

impl HairpinAtom {
    /// `setPlacementBasedOnVoiceAssignment` (`engravingitem.cpp`): an
    /// explicit side wins over the vocal staff.
    pub(crate) fn side_above(&self, vocal_above: bool) -> bool {
        self.above || (!self.explicit && vocal_above)
    }
}

/// Resolves the hairpins of one staff.
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        let SpannerType::Hairpin(kind) = spanner.kind else {
            continue;
        };
        if crate::measure_repeat::spanner_is_copied(score, spanner) {
            continue;
        }
        if !spanner.visible || spanner.start.track.staff().index() != staff {
            continue;
        }
        let detail = spanner.hairpin.as_ref();
        let line = detail.and_then(|h| HairpinLine::of(h, kind)).map(Arc::new);
        let text = detail.and_then(HairpinText::of).map(Arc::new);
        // A line or a text holding markup which is not drawn hides it all.
        if line.is_none()
            && detail.is_some_and(|h| {
                h.line || (text.is_none() && !(h.begin_text.is_empty() && h.end_text.is_empty()))
            })
        {
            continue;
        }
        let Some(start) = start_anchor_in(score, atoms, spanner.start.tick) else {
            continue;
        };
        let Some(end) = hairpin_end_anchor(score, atoms, spanner.start.tick, spanner.end.tick)
        else {
            continue;
        };
        let folded_mmrest_end = atom_ending_at_tick(atoms, score, spanner.end.tick)
            .is_some_and(|index| is_folded(&atoms[index]));
        let hairpin = HairpinAtom {
            id,
            crescendo: kind == scoretk_core::model::HairpinType::Crescendo,
            niente: detail.is_some_and(|h| h.niente),
            line,
            text,
            above: detail.is_some_and(|h| h.placement == Placement::Above),
            explicit: detail.is_some_and(|h| h.explicit_placement),
            start,
            end,
            snap_start: segment_at(score, spanner.start.tick),
            snap_end: (spanner.end.tick != spanner.start.tick)
                .then(|| segment_at(score, spanner.end.tick))
                .flatten(),
            folded_mmrest_end,
        };
        id += 1;
        for atom in atoms.iter_mut() {
            if atom_covers_span(atom, start.measure, end.measure) {
                atom.hairpins.push(hairpin.clone());
            }
        }
    }
}

/// Chord/rest or time-tick anchor for a spanner end at `tick`.
///
/// Port of `Spanner::startSegment` (`dom/spanner.cpp:1073-1095`): an active
/// chord/rest segment at the tick, else a `TimeTick` segment there (or one
/// created for the tick), else the first chord/rest segment after it.
pub(crate) fn start_anchor(score: &Score, tick: Tick) -> Option<HairpinAnchor> {
    for (ordinal, measure) in score.measures.iter().enumerate() {
        if tick < measure.start_tick || tick >= measure.end_tick() {
            continue;
        }
        let boundaries = crate::timetick::measure_boundaries(score, measure);
        if let Some((index, segment)) =
            measure
                .segments
                .iter()
                .enumerate()
                .find(|(index, segment)| {
                    segment.tick == tick
                        && match segment.kind {
                            SegmentType::ChordRest => {
                                boundaries.get(*index).copied().unwrap_or(false)
                            }
                            SegmentType::TimeTick => true,
                            _ => false,
                        }
                })
        {
            let time = (segment.kind == SegmentType::TimeTick)
                .then(|| crate::timetick::anchor_at_tick(measure, &boundaries, tick))
                .flatten();
            return Some(HairpinAnchor {
                measure: ordinal,
                segment: u16::try_from(index).ok(),
                time,
            });
        }
        if let Some(anchor) = crate::timetick::anchor_at_tick(measure, &boundaries, tick) {
            return Some(HairpinAnchor {
                measure: ordinal,
                segment: Some(anchor.reference),
                time: Some(anchor),
            });
        }
        if let Some(index) = measure
            .segments
            .iter()
            .enumerate()
            .find(|(index, segment)| {
                boundaries.get(*index).copied().unwrap_or(false)
                    && segment.kind == SegmentType::ChordRest
                    && segment.tick >= tick
            })
            .map(|(index, _)| index)
        {
            return Some(HairpinAnchor {
                measure: ordinal,
                segment: u16::try_from(index).ok(),
                time: None,
            });
        }
    }
    None
}

/// Start anchor resolved against the displayed atoms: a tick inside a folded
/// multi-measure rest attaches to the first rest of the folded measure
/// (`Spanner::startSegment`, `dom/spanner.cpp:1073-1095`, through
/// `Score::tick2segmentMM`, `dom/utils.cpp:143-171`).
pub(crate) fn start_anchor_in(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Tick,
) -> Option<HairpinAnchor> {
    if let Some(anchor) = folded_chord_anchor(score, atoms, tick) {
        return Some(anchor);
    }
    start_anchor(score, tick)
}

/// The chord/rest segment exactly at `tick`, where annotations sit.
fn segment_at(score: &Score, tick: Tick) -> Option<(usize, u16)> {
    let anchor = start_anchor(score, tick)?;
    let segment = anchor.segment?;
    (score.measures[anchor.measure].segments[usize::from(segment)].tick == tick)
        .then_some((anchor.measure, segment))
}

/// Legacy end anchor (`Hairpin::linePos`, `hairpin.cpp:802-825`) kept as the
/// fallback of the per-family resolvers in [`crate::folded_line_ends`]: a
/// line ending on a measure boundary ends on the bar line before it; an end
/// inside a folded rest resolves to the folded measure's first rest.
pub(crate) fn end_anchor_in(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Tick,
) -> Option<HairpinAnchor> {
    if let Some(index) = atom_ending_at_tick(atoms, score, tick) {
        return Some(HairpinAnchor {
            measure: atoms[index].ordinal,
            segment: None,
            time: None,
        });
    }
    start_anchor_in(score, atoms, tick)
}

/// Last chord/rest segment before `tick`, mapped onto the displayed atoms
/// (`Score::findChordRestEndingBeforeTickInStaff`, `dom/score.cpp:4588-4648`).
pub(crate) fn segment_before_in(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: Tick,
) -> Option<HairpinAnchor> {
    segment_before_anchor(score, atoms, tick)
}

/// What a drawn hairpin snapped to on its start side.
#[derive(Clone, Copy)]
pub(crate) enum SnapBefore {
    /// Index in the list of dynamics and expressions.
    Text(usize),
    /// [`HairpinAtom::id`] of the preceding hairpin.
    Hairpin(u32),
}

/// A hairpin drawn on the system.
pub(crate) struct DrawnHairpin {
    pub id: u32,
    pub above: bool,
    /// Its display items.
    pub items: Range<usize>,
    /// y of its axis.
    pub centre: i32,
    pub before: Option<SnapBefore>,
    /// Index of the dynamic or expression it snapped to at its end.
    pub after: Option<usize>,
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
    /// Where a line coming from the previous system starts
    /// (`System::firstNoteRestSegmentX(true)`).
    pub continuation_x: i32,
    /// Where a line going on to the next system stops
    /// (`System::endingXForOpenEndedLines()`).
    pub open_end: i32,
}

impl HairpinPage<'_> {
    /// x of an anchor on this system; `None` when it is on another one.
    pub(crate) fn x(&self, anchor: HairpinAnchor) -> Option<i32> {
        let index = atom_containing(self.atoms, anchor.measure)?;
        let measure = index;
        let left = self.measure_xs[measure];
        let grid = &self.grids[measure];
        if let Some(time) = anchor.time {
            return Some(crate::timetick::shared_x(grid, &time, left));
        }
        Some(match anchor.segment {
            Some(segment) => {
                let base = grid.bases.get(usize::from(segment)).copied().unwrap_or(0);
                shared_segment_x(base, segment, grid, left)
            }
            // A bar line segment starts at the left of its stroke.
            None => left + grid.end() - grid.bar,
        })
    }

    /// Where a line going on to the next system stops
    /// (`System::endingXForOpenEndedLines`).
    pub(crate) fn open_end_x(&self) -> i32 {
        self.open_end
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
) -> Vec<DrawnHairpin> {
    // `Hairpin::lineWidth` (`dom/hairpin.cpp:68`): `hairpinLineWidth` from
    // the score style (`tlayout.cpp:3017`).
    let line_width = page.spec.strokes.hairpin_line_width;
    let mut drawn = Vec::new();
    let mut hairpins: Vec<HairpinAtom> = Vec::new();
    for atom in page.atoms {
        for hairpin in &atom.hairpins {
            if !hairpins.iter().any(|h| h.id == hairpin.id) {
                hairpins.push(hairpin.clone());
            }
        }
    }
    hairpins.sort_by_key(|h| h.id);
    for hairpin in &hairpins {
        // `layoutSystemSLine`: the part of the hairpin on this system.
        let (Some(first), Some(last)) = (page.atoms.first(), page.atoms.last()) else {
            break;
        };
        let begins = begins_on_system(first, hairpin.start.measure);
        // The folded multi-measure rest ends this system while the resolved
        // end anchor (first chord/rest of the next atom) lies on the next
        // system. Measured against MuseScore 4.7.4: the single segment stays
        // on the system of the folded rest (`layoutSystemSLine` uses SINGLE
        // when `tick2() == etick`, `tlayout.cpp:6599-6617`), with the
        // one-spatium minimum of the wedge (`layoutHairpinSegment`), and
        // nothing is drawn on the following system (`:6662-6670` with
        // `len = max(0, p2.x - x1) <= 0`).
        let cross_mm_end = hairpin.folded_mmrest_end
            && hairpin.end.segment.is_some()
            && is_folded(last)
            && atom_last_measure(last).saturating_add(1) == hairpin.end.measure
            && !ends_on_system(last, hairpin.end.measure);
        if hairpin.folded_mmrest_end
            && !begins
            && hairpin.end.segment.is_some()
            && hairpin.end.measure == first.ordinal
        {
            continue;
        }
        let ends = ends_on_system(last, hairpin.end.measure) || cross_mm_end;
        let x = if begins {
            page.x(hairpin.start)
        } else {
            Some(page.continuation_x)
        };
        let end = if cross_mm_end {
            x
        } else if ends {
            page.end_x(hairpin.end)
        } else {
            Some(page.open_end_x())
        };
        let (Some(x), Some(end)) = (x, end) else {
            continue;
        };
        let above = hairpin.side_above(page.vocal_above);
        // `manageHairpinSnapping`: an expression wins over a dynamic at the
        // start, a dynamic over an expression at the end.
        let snapped = |at: Option<(usize, u16)>, dynamic: bool| {
            attached
                .iter()
                .enumerate()
                .filter(|(_, a)| Some(a.at) == at && a.below != above)
                .max_by_key(|(_, a)| a.dynamic == dynamic)
        };
        let before = snapped(hairpin.snap_start, false).filter(|_| begins);
        let after = snapped(hairpin.snap_end, true).filter(|_| ends);
        let (before_index, after_index) = (before.map(|a| a.0), after.map(|a| a.0));
        let (before, after) = (before.map(|a| a.1), after.map(|a| a.1));
        // `findElementToSnapBefore`: failing a text, the hairpin of the same
        // side ending where this one starts.
        let link = before_index.map(SnapBefore::Text).or_else(|| {
            let start = hairpin.snap_start.filter(|_| begins)?;
            hairpins
                .iter()
                .find(|h| {
                    h.id != hairpin.id
                        && h.snap_end == Some(start)
                        && h.side_above(page.vocal_above) == above
                })
                .map(|h| SnapBefore::Hairpin(h.id))
        });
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
        // `layoutHairpinSegment`: the wedge lies between the texts and is
        // never shorter than one spatium.
        let texts = WedgeTexts::new(
            hairpin.text.as_deref(),
            page.spec,
            (begins, ends),
            (x, end),
            page.staff_mag,
        );
        let (from, end, right) = match hairpin.line {
            Some(_) => (x, end, end),
            None => (texts.from, texts.to, texts.right),
        };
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
        let positions = page.spec.hairpin_positions;
        let sp = |spatia: f64| (spatia * f64::from(SP)) as i32;
        let line = match (&hairpin.line, above) {
            (None, true) => sp(positions.above),
            (None, false) => STAFF_HEIGHT + sp(positions.below),
            (Some(_), true) => sp(positions.line_above),
            (Some(_), false) => STAFF_HEIGHT + sp(positions.line_below),
        };
        let (start_half, end_half) = match (hairpin.crescendo, begins, ends) {
            (true, true, _) => (0, HALF_HEIGHT),
            (true, false, _) => (HALF_CONT_HEIGHT, HALF_HEIGHT),
            (false, _, true) => (HALF_HEIGHT, 0),
            (false, _, false) => (HALF_HEIGHT, HALF_CONT_HEIGHT),
        };
        // The circle sits on the pointed end, so only on the system that
        // holds it.
        let tip = hairpin.niente && if hairpin.crescendo { begins } else { ends };
        let radius = if tip { TIP_RADIUS } else { 0 };
        // `autoplaceSpannerSegment`: the segment's whole box is pushed away
        // from the staff until it clears the skyline by the minimum distance.
        let half = start_half.max(end_half).max(texts.half_height) + line_width / 2;
        let (ascent, descent) = hairpin.line.as_ref().map_or((half, half), |l| {
            l.extent(page.spec, line_width, begins, ends)
        });
        let line = if above {
            skyline
                .north()
                .min_at(x, right, 0)
                .map_or(line, |top| line.min(top - MIN_DISTANCE - descent))
        } else {
            skyline
                .south()
                .max_at(x, right, 0)
                .map_or(line, |bottom| line.max(bottom + MIN_DISTANCE + ascent))
        };
        let centre = page.y + line - line_width / 2;
        let measure = if begins {
            hairpin.start.measure
        } else {
            first.ordinal
        };
        out.set_measure(measure, page.part);
        out.set_note(None);
        let first_item = out.items.len();
        if let Some(text) = &hairpin.line {
            text.draw(
                out,
                page.spec,
                (x, end),
                page.y + line,
                (begins, ends),
                line_width,
                page.staff_mag,
            );
            drawn.push(DrawnHairpin {
                id: hairpin.id,
                above,
                items: first_item..out.items.len(),
                centre: page.y + line - text.optical_centre(page.spec, begins),
                before: link,
                after: after_index,
            });
            continue;
        }
        texts.draw(out, page.y + line);
        // Horizontal lengths of the tip follow the staff's spatium here;
        // the staff pass scales the vertical ones.
        let tip_width = staff_len(2 * radius, page.staff_mag);
        let (left, to) = if hairpin.crescendo {
            (from + tip_width, end)
        } else {
            (from, end - tip_width)
        };
        for side in [-1, 1] {
            out.push(DisplayItem::beam(
                ItemKind::Hairpin,
                left,
                centre + side * start_half,
                to,
                centre + side * end_half,
                line_width,
            ));
        }
        if tip {
            let middle = if hairpin.crescendo {
                from + tip_width / 2
            } else {
                end - tip_width / 2
            };
            push_circle(
                out,
                (middle, centre + line_width / 2),
                page.staff_mag,
                line_width,
            );
        }
        drawn.push(DrawnHairpin {
            id: hairpin.id,
            above,
            items: first_item..out.items.len(),
            centre: page.y + line,
            before: link,
            after: after_index,
        });
    }
    drawn
}

/// The `niente` circle (`drawEllipse` with the line's pen, `tdraw.cpp:1908`)
/// as four overlapping half rings, the display list having no circle.
fn push_circle(out: &mut DisplayList, centre: (i32, i32), mag: i32, width: i32) {
    // A cubic reaches 3/4 of its control height: 4/3 of the half axis.
    let outer = TIP_RADIUS + width / 2;
    let inner = TIP_RADIUS - width / 2;
    for (along, across) in [((1, 0), (0, 1)), ((0, 1), (1, 0))] {
        for side in [-1, 1] {
            // `u` runs along the chord, `v` bulges out of it.
            let point = |u: i32, v: i32| {
                let dx = along.0 * u + across.0 * side * v;
                let dy = along.1 * u + across.1 * side * v;
                (centre.0 + staff_len(dx, mag), centre.1 + dy)
            };
            let start = point(-TIP_RADIUS, 0);
            let end = point(TIP_RADIUS, 0);
            let (high, low) = (outer * 4 / 3, inner * 4 / 3);
            out.push(DisplayItem::curve(
                ItemKind::Hairpin,
                CurvePath {
                    start,
                    end,
                    c1: point(-outer, high),
                    c2: point(outer, high),
                    back1: point(-inner, low),
                    back2: point(inner, low),
                    stroke: 0,
                },
            ));
        }
    }
}
