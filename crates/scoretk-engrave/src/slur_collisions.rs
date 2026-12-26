// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/slurtielayout.cpp` de MuseScore Studio
// 4.7.4 (tag v4.7.4) (`computeBezier`, `avoidCollisions`, `getSegmentShapes`,
// `getSegmentShape`, `addMinClearanceToShapes`, `computeArcClearance`,
// `computeAdjustmentBalance`, `hasArticulationAbove`, `computeAdjustmentStep`,
// `adjustEndPoints`), Copyright (C) MuseScore Limited and others, modifié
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

//! Slur collision avoidance: port of `SlurTieLayout::avoidCollisions`
//! (`slurtielayout.cpp:933-1125`) and the slur branch of `computeBezier`
//! (`:2723-2863`).
//!
//! Coordinates inside the collision loop are staff spaces (`sp`), with
//! `spatium = 1.0`, and `f64` arithmetic using only `+ - * /` (square roots go
//! through a Newton loop) so results are identical on every target. Obstacles
//! are built from the display-list items already placed for the system: their
//! geometry is the same as `Segment::staffShape`, and the filters follow
//! `SlurTieLayout::getSegmentShape` (`slurtielayout.cpp:1173-1290`) and
//! `addMinClearanceToShapes` (`:1291-1320`).

use alloc::vec::Vec;

use crate::articulations::EventSigns;
use crate::atoms::{flag_name, Atom, AtomKind};
use crate::curves::{curve_widths, mid_thickness, Curve, CurveEnd, PlacedEvent};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::identity::NoteIdentity;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// Fixed-point units per staff space, as `f64`.
const SP_F: f64 = SP as f64;

// `SlurTieLayout::avoidCollisions` (`slurtielayout.cpp:971-989, 1041-1089`).
const MAX_ITER: usize = 30;
const SLUR_RECT_POINTS: usize = 20;
const SHAPE_PREFER_CENTER_FACTOR: f64 = 2.0;
const SLANT_REDUCTION_ANGLE: f64 = 5.0 * core::f64::consts::PI / 180.0;
const SLANT_REDUCTION_LENGTH: f64 = 8.0;
// `computeArcClearance` (`slurtielayout.cpp:1322-1332`).
const CLEARANCE_TO_LENGTH_RATIO: f64 = 0.04;
const MAX_CLEARANCE: f64 = 0.5;
const MIN_CLEARANCE: f64 = 0.1;
// `computeAdjustmentStep` (`slurtielayout.cpp:1387-1397`).
const LONG_SLUR_LIMIT: f64 = 16.0;
// `addMinClearanceToShapes` (`slurtielayout.cpp:1293-1295`).
const NOTE_CLEARANCE: f64 = 0.4;
const ARTICULATION_CLEARANCE: f64 = 0.20;
const ITEM_CLEARANCE: f64 = 0.1;
// `adjustEndPoints` (`slurtielayout.cpp:889-892`).
const STAFF_LINE_MARGIN: f64 = 0.175;
const STAFF_LINE_DISTANCE: f64 = 1.0;

/// A point in staff spaces.
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl core::ops::Add for Point {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl core::ops::AddAssign for Point {
    fn add_assign(&mut self, other: Self) {
        self.x += other.x;
        self.y += other.y;
    }
}

impl core::ops::Sub for Point {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl core::ops::SubAssign for Point {
    fn sub_assign(&mut self, other: Self) {
        self.x -= other.x;
        self.y -= other.y;
    }
}

impl core::ops::Mul<f64> for Point {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }
}

impl core::ops::Div<f64> for Point {
    type Output = Self;
    fn div(self, factor: f64) -> Self {
        Self::new(self.x / factor, self.y / factor)
    }
}

/// A normalized rectangle in staff spaces (`RectF`).
#[derive(Clone, Copy, Debug)]
struct Rect {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Rect {
    fn from_points(a: Point, b: Point) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        }
    }

    fn from_fixed(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left: f64::from(left) / SP_F,
            top: f64::from(top) / SP_F,
            right: f64::from(right) / SP_F,
            bottom: f64::from(bottom) / SP_F,
        }
    }

    /// `addMinClearanceToShapes`: expand on the slur's side.
    fn adjust_for_clearance(&mut self, up: bool, clearance: f64) {
        if up {
            self.top -= clearance;
        } else {
            self.bottom += clearance;
        }
    }
}

fn abs(x: f64) -> f64 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

/// `std::floor`, without the standard library.
fn floor(x: f64) -> f64 {
    let truncated = x as i64 as f64;
    if truncated > x {
        truncated - 1.0
    } else {
        truncated
    }
}

/// Deterministic `sqrt` using only `+ - * /` (Newton's method).
fn sqrt(value: f64) -> f64 {
    if value <= 0.0 {
        return 0.0;
    }
    let mut guess = value.max(1.0);
    for _ in 0..64 {
        let next = 0.5 * (guess + value / guess);
        if next == guess {
            return guess;
        }
        guess = next;
    }
    guess
}

fn to_fixed(value: f64) -> i32 {
    let scaled = value * SP_F;
    if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    }
}

/// One chord/rest event of the system, enough for the shape filters.
#[derive(Clone, Copy, Debug)]
struct EventInfo {
    measure: usize,
    segment: u16,
    tick: i32,
    voice: u32,
    staff_move: i8,
    is_chord: bool,
    is_rest: bool,
    id: NoteIdentity,
}

fn event_infos(events: &[(i32, &Atom)]) -> Vec<Option<EventInfo>> {
    events
        .iter()
        .map(|(_, atom)| {
            let is_chord = atom.chord.is_some() && matches!(atom.kind, AtomKind::Chord);
            let is_rest = matches!(atom.kind, AtomKind::Rest { .. });
            (is_chord || is_rest).then_some(EventInfo {
                measure: atom.id.measure as usize,
                segment: atom.segment,
                tick: atom.tick,
                voice: atom.voice,
                staff_move: atom.staff_move,
                is_chord,
                is_rest,
                id: atom.id,
            })
        })
        .collect()
}

/// The `ChordRest` anchored by one end of the slur (`find_event`), as an
/// index into the system's event list when the end lies on this system.
fn find_cr(infos: &[Option<EventInfo>], end: CurveEnd) -> Option<usize> {
    infos
        .iter()
        .enumerate()
        .filter_map(|(index, info)| {
            let info = info.as_ref()?;
            (info.measure == end.measure && info.voice == u32::from(end.voice)).then_some((
                index,
                (i32::from(info.segment) - i32::from(end.segment)).abs(),
            ))
        })
        .min_by_key(|&(_, distance)| distance)
        .map(|(index, _)| index)
}

/// The range of segment indices `getSegmentShapes` walks over
/// (`slurtielayout.cpp:1131-1164`): from the slur's begin (`startCR` or the
/// system's first chordrest) to its end (`endCR` or the end of the system).
fn segment_range(
    infos: &[Option<EventInfo>],
    events_len: usize,
    first_measure: usize,
    start_inside: bool,
    end_inside: bool,
    start_cr: Option<usize>,
    end_cr: Option<usize>,
) -> (usize, usize) {
    let start_bound = if start_inside {
        start_cr
            .map(|index| {
                let info = infos[index].unwrap();
                let key = (info.measure, info.segment);
                infos
                    .iter()
                    .enumerate()
                    .filter_map(|(i, other)| {
                        let other = other.as_ref()?;
                        (other.measure == key.0 && other.segment == key.1).then_some(i)
                    })
                    .min()
                    .unwrap_or(index)
            })
            .unwrap_or(0)
    } else {
        // `system->firstMeasure()->findFirstR(SegmentType::ChordRest,
        // Fraction(0, 0))` (`slurtielayout.cpp:1148`).
        infos
            .iter()
            .enumerate()
            .filter_map(|(index, info)| {
                let info = info.as_ref()?;
                (info.measure == first_measure && (info.is_chord || info.is_rest)).then_some(index)
            })
            .min()
            .unwrap_or(0)
    };
    let end_bound = if end_inside {
        end_cr
            .map(|index| {
                let info = infos[index].unwrap();
                let key = (info.measure, info.segment);
                infos
                    .iter()
                    .enumerate()
                    .filter_map(|(i, other)| {
                        let other = other.as_ref()?;
                        (other.measure == key.0 && other.segment == key.1).then_some(i)
                    })
                    .max()
                    .unwrap_or(index)
            })
            .unwrap_or_else(|| events_len.saturating_sub(1))
    } else {
        // `slurSeg->system()->lastMeasure()->last()` (`slurtielayout.cpp:1161`).
        events_len.saturating_sub(1)
    };
    if start_bound <= end_bound {
        (start_bound, end_bound)
    } else {
        (end_bound, start_bound)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoxCategory {
    Notehead,
    Accidental,
    NoteDot,
    RestDot,
    Stem,
    Flag,
    Rest,
    Tremolo,
}

/// `Shape::clearsVertically`: `a` is located below `this`.
/// (`shape.cpp:289-301`; `intersects` at `shape.h:210-217`.)
fn clears_vertically(above: &[Rect], below: &[Rect]) -> bool {
    for r1 in below {
        for r2 in above {
            if r1.left == r1.right || r2.left == r2.right {
                continue;
            }
            if r1.right > r2.left
                && r1.left < r2.right
                && r1.top.min(r1.bottom) <= r2.top.max(r2.bottom)
            {
                return false;
            }
        }
    }
    true
}

/// Builds the `Shape` of `getSegmentShapes` + `addMinClearanceToShapes`
/// (`slurtielayout.cpp:1124-1320`) from the items already drawn.
#[allow(clippy::too_many_arguments)]
fn segment_shapes(
    items: &[DisplayItem],
    list: &DisplayList,
    events: &[(i32, &Atom)],
    placed_events: &[PlacedEvent],
    signs: &[EventSigns],
    staff_index: usize,
    staff_top_fixed: i32,
    curve: &Curve,
    up: bool,
    first_measure: usize,
    start_inside: bool,
    end_inside: bool,
    strokes: Strokes,
) -> Vec<Rect> {
    let infos = event_infos(events);
    let start_cr = find_cr(&infos, curve.start);
    let end_cr = find_cr(&infos, curve.end);
    let (start_bound, end_bound) = segment_range(
        &infos,
        events.len(),
        first_measure,
        start_inside,
        end_inside,
        start_cr,
        end_cr,
    );
    let start_key = start_cr.and_then(|i| infos[i]);
    let end_key = end_cr.and_then(|i| infos[i]);
    let start_voice = u32::from(curve.start.voice);

    // `getSegmentShape` removes decorative items and all items owned by
    // `startCR` (except its notes' dots/accidentals, whose parent is the
    // Note) and articulations of `endCR` (`slurtielayout.cpp:1219-1286`),
    // then `addMinClearanceToShapes` pads the survivors (`:1291-1320`).
    let filter_and_clear = |category: BoxCategory, ev: usize, mut rect: Rect| -> Option<Rect> {
        let info = infos[ev]?;
        let is_start = Some(ev) == start_cr;
        let is_end = Some(ev) == end_cr;
        // `item == startCR || parent == startCR` (`slurtielayout.cpp:1238-1239`).
        // A rest's shape item is the ChordRest itself; a note, stem or hook
        // has the Chord as direct parent.
        let direct_chord_parent = matches!(
            category,
            BoxCategory::Notehead | BoxCategory::Stem | BoxCategory::Flag | BoxCategory::Tremolo
        );
        if (category == BoxCategory::Rest && is_start) || (direct_chord_parent && is_start) {
            return None;
        }
        // The rest's dot has the Rest as parent (`slurtielayout.cpp:1255`).
        if category == BoxCategory::RestDot && is_start {
            return None;
        }
        // Items on the start/end tick in another voice
        // (`slurtielayout.cpp:1253-1261`).
        let on_foreign_voice = |other: Option<EventInfo>| {
            other.is_some_and(|other| {
                other.measure == info.measure
                    && other.tick == info.tick
                    && other.voice != info.voice
            })
        };
        if on_foreign_voice(start_key) || on_foreign_voice(end_key) {
            return None;
        }
        // Voices on the inside of the slur (`slurtielayout.cpp:1262-1268`).
        if info.staff_move == 0
            && ((!up && info.voice > start_voice) || (up && info.voice < start_voice))
        {
            return None;
        }
        // `addMinClearanceToShapes`: skip adding clearance to items whose
        // direct parent is the start or end ChordRest
        // (`slurtielayout.cpp:1298-1300`); the shape element itself stays.
        let parent_is_end = is_end
            && matches!(
                category,
                BoxCategory::Notehead
                    | BoxCategory::Stem
                    | BoxCategory::Flag
                    | BoxCategory::Tremolo
                    | BoxCategory::RestDot
            );
        if !parent_is_end {
            let clearance = match category {
                BoxCategory::Notehead => NOTE_CLEARANCE,
                _ => ITEM_CLEARANCE,
            };
            rect.adjust_for_clearance(up, clearance);
        }
        Some(rect)
    };
    let mut shapes: Vec<Rect> = Vec::new();

    // Articulations and ornaments, from the placed signs (their own glyph
    // shape, including an accent's three boxes and ornament accidentals).
    // The signs of `startCR` and `endCR` are removed above by the parent rule
    // (`slurtielayout.cpp:1239, 1251` for start; `:1241` for end).
    for (index, placed) in signs.iter().enumerate() {
        if index < start_bound || index > end_bound {
            continue;
        }
        if Some(index) == start_cr || Some(index) == end_cr {
            continue;
        }
        // `Segment::createShape` keys the shape on `vStaffIdx()`: an element
        // moved to another staff belongs to that staff's shape, not this one.
        if infos
            .get(index)
            .and_then(|info| *info)
            .is_some_and(|info| info.staff_move != 0)
        {
            continue;
        }
        for (left, top, right, bottom) in placed.boxes() {
            let mut rect = Rect::from_fixed(left, top, right, bottom);
            rect.adjust_for_clearance(up, ARTICULATION_CLEARANCE);
            shapes.push(rect);
        }
    }

    // Display-list items in the segment range; the sign items themselves are
    // skipped because they are added from `EventSigns` above.
    let sign_ranges: Vec<(usize, usize)> =
        signs.iter().flat_map(|signs| signs.item_ranges()).collect();
    for (index, item) in items.iter().enumerate() {
        if sign_ranges
            .iter()
            .any(|&(start, end)| index >= start && index < end)
        {
            continue;
        }
        let Some((left0, _, right0, _)) = item.bbox(list) else {
            continue;
        };
        let centre = (left0 + right0) / 2;
        // Normally the compact source identity names one event; synthetic
        // display lists may share identities or carry no placement at all, so
        // disambiguate by the nearest event x.
        let source_measure = item.source.measure_ordinal();
        let source_staff = item.source.staff();
        let ev = if item.source.has_note() && source_staff == Some(staff_index) {
            let Some(measure) = source_measure else {
                continue;
            };
            infos
                .iter()
                .enumerate()
                .filter_map(|(index, info)| {
                    let info = info.as_ref()?;
                    (info.measure == measure && item.source.same_chord(&info.id))
                        .then_some((index, (events[index].0 - centre).abs()))
                })
                .min_by_key(|&(_, distance)| distance)
                .map(|(index, _)| index)
        } else if source_measure.is_none() && source_staff.is_none() {
            infos
                .iter()
                .enumerate()
                .filter_map(|(index, info)| {
                    let info = info.as_ref()?;
                    (info.is_chord || info.is_rest)
                        .then_some((index, (events[index].0 - centre).abs()))
                })
                .min_by_key(|&(_, distance)| distance)
                .map(|(index, _)| index)
        } else {
            None
        };
        let Some(ev) = ev else {
            continue;
        };
        if ev < start_bound || ev > end_bound {
            continue;
        }
        let Some(info) = infos[ev] else {
            continue;
        };
        // `Segment::createShape` (`segment.cpp:2584-2592`) files a moved chord
        // in its visual staff's shape (`vStaffIdx()`), not in its own staff's.
        if info.staff_move != 0 {
            continue;
        }
        let category = match item.kind {
            ItemKind::Notehead if info.is_chord => BoxCategory::Notehead,
            ItemKind::Accidental if info.is_chord => BoxCategory::Accidental,
            ItemKind::Stem if info.is_chord => BoxCategory::Stem,
            ItemKind::Flag if info.is_chord => BoxCategory::Flag,
            ItemKind::Dot if info.is_rest => BoxCategory::RestDot,
            ItemKind::Dot if info.is_chord => BoxCategory::NoteDot,
            ItemKind::Rest if info.is_rest => BoxCategory::Rest,
            ItemKind::TremoloSingleChord | ItemKind::TremoloTwoChord if info.is_chord => {
                BoxCategory::Tremolo
            }
            _ => continue,
        };
        // `getSegmentShape` removes text, lyric, ledger-line and other items
        // (`slurtielayout.cpp:1239-1252`); only the categories above are in
        // `ChordRest::shape` + the explicitly added tremolo shape.
        if category == BoxCategory::Accidental {
            // Ornament accidentals are part of `EventSigns`; a note accidental
            // has the Note as parent, never the ChordRest.
            // `(item->isAccidental() && parent->isOrnament())`
            // (`slurtielayout.cpp:1244-1249`) is handled by skipping signs of
            // start/end above and by the sign ranges.
        }
        let Some((left, mut top, right, mut bottom)) = item.bbox(list) else {
            continue;
        };
        if category == BoxCategory::Stem {
            // The box of a beamed stem reaches the outer edge of its beam
            // (`beamCorrection`, `tlayout.cpp:5210`), half a beam past the
            // drawn line; `extendStem` files that box in the segment's shape.
            let beamed = placed_events
                .iter()
                .find(|placed| placed.index == ev && placed.beam.is_some() && !placed.grace);
            match beamed.and_then(|placed| placed.stem) {
                Some((true, _)) => top -= strokes.beam_width / 2,
                Some((false, _)) => bottom += strokes.beam_width / 2,
                None => {}
            }
        }
        if let Some(rect) =
            filter_and_clear(category, ev, Rect::from_fixed(left, top, right, bottom))
        {
            shapes.push(rect);
        }
    }

    // Direct `place_system` unit scenes draw no measure into the display list;
    // synthesize the chord shape from the atoms so noteheads and stems still
    // take part in the collision test.
    if items.is_empty() {
        for ev in start_bound..=end_bound.min(events.len().saturating_sub(1)) {
            let Some(info) = infos[ev] else {
                continue;
            };
            if !info.is_chord || info.staff_move != 0 {
                continue;
            }
            let Some(chord) = events[ev].1.chord.as_ref() else {
                continue;
            };
            let event_x = events[ev].0;
            let up_stem = chord.stem_up;
            let stem_len = chord.stem_len;
            let top = chord.notes.iter().map(|note| note.line).min();
            let bottom = chord.notes.iter().map(|note| note.line).max();
            for note in &chord.notes {
                let Some(glyph) = scoretk_smufl::glyph(note.head) else {
                    continue;
                };
                let at = |units: i16| i32::from(units) * 1024 / 250;
                let y = staff_top_fixed + note.line * HALF_SP;
                let left = event_x;
                let right = event_x + at(glyph.bbox[2] - glyph.bbox[0]);
                let box_top = y - at(glyph.bbox[3]);
                let box_bottom = y - at(glyph.bbox[1]);
                if let Some(rect) = filter_and_clear(
                    BoxCategory::Notehead,
                    ev,
                    Rect::from_fixed(left, box_top, right, box_bottom),
                ) {
                    shapes.push(rect);
                }
            }
            if let (Some(top_line), Some(bottom_line)) = (top, bottom) {
                if crate::atoms::has_stem(chord.duration) {
                    let anchor_head = if up_stem {
                        chord.notes.first()
                    } else {
                        chord.notes.last()
                    };
                    let head = anchor_head.map_or("noteheadBlack", |note| note.head);
                    let head_glyph = scoretk_smufl::glyph(head);
                    let head_left = head_glyph.map_or(0, |g| i32::from(g.bbox[0]) * 1024 / 250);
                    let anchor_x = crate::layout::stem_anchor_x(head, up_stem);
                    let anchor_line = if up_stem { bottom_line } else { top_line };
                    let ny = staff_top_fixed + anchor_line * HALF_SP;
                    let stem_x = event_x - head_left + strokes.stem_left(anchor_x, up_stem);
                    let anchor_y = crate::layout::stem_anchor_offset(
                        head,
                        up_stem,
                        crate::grace::intrinsic_mag(chord),
                    );
                    let (sy, ey) = if up_stem {
                        (ny - stem_len, ny + anchor_y)
                    } else {
                        (ny + anchor_y, ny + stem_len)
                    };
                    if let Some(rect) = filter_and_clear(
                        BoxCategory::Stem,
                        ev,
                        Rect::from_fixed(
                            stem_x,
                            sy.min(ey),
                            stem_x + strokes.stem_width,
                            sy.max(ey),
                        ),
                    ) {
                        shapes.push(rect);
                    }
                    if events[ev].1.beam_mode == scoretk_core::model::BeamMode::Auto {
                        if let Some(name) = flag_name(chord.duration, up_stem) {
                            if let Some(glyph) = scoretk_smufl::glyph(name) {
                                let at = |units: i16| i32::from(units) * 1024 / 250;
                                let flag_y = if up_stem { sy } else { ey };
                                let left = stem_x + at(glyph.bbox[0]);
                                let right = stem_x + at(glyph.bbox[2]);
                                let box_top = flag_y - at(glyph.bbox[3]);
                                let box_bottom = flag_y - at(glyph.bbox[1]);
                                if let Some(rect) = filter_and_clear(
                                    BoxCategory::Flag,
                                    ev,
                                    Rect::from_fixed(left, box_top, right, box_bottom),
                                ) {
                                    shapes.push(rect);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    shapes
}

/// `SlurTieLayout::adjustEndPoints` (`slurtielayout.cpp:888-931`), in staff
/// spaces with the staff top at `staff_top`.
fn adjust_endpoints(
    pp1: &mut Point,
    pp2: &mut Point,
    staff_top: f64,
    lines: i32,
    up: bool,
    strokes: Strokes,
) -> bool {
    let lw = STAFF_LINE_DISTANCE;
    let staff_line_margin =
        STAFF_LINE_MARGIN + 0.5 * (f64::from(strokes.staff_line_width) / SP_F) * (1.0 / lw);
    let adjust_point = |ysp: f64| -> f64 {
        let offset = ysp - floor(ysp);
        let mut adjust = 0.0;
        if up {
            if offset < staff_line_margin {
                adjust = -(offset + staff_line_margin);
            } else if offset > 1.0 - staff_line_margin {
                adjust = -(offset - (1.0 - staff_line_margin));
            }
        } else {
            if offset < staff_line_margin {
                adjust = staff_line_margin - offset;
            }
            if offset > 1.0 - staff_line_margin {
                adjust = (1.0 - offset) + staff_line_margin;
            }
        }
        adjust
    };
    let mut changed = false;
    let y1sp = (pp1.y - staff_top) / lw;
    if y1sp > -staff_line_margin && y1sp < f64::from(lines - 1) + staff_line_margin {
        let adjust = adjust_point(y1sp);
        if adjust != 0.0 {
            pp1.y += adjust * lw;
            changed = true;
        }
    }
    let y2sp = (pp2.y - staff_top) / lw;
    if y2sp > -staff_line_margin && y2sp < f64::from(lines - 1) + staff_line_margin {
        let adjust = adjust_point(y2sp);
        if adjust != 0.0 {
            pp2.y += adjust * lw;
            changed = true;
        }
    }
    changed
}

/// `SlurTieLayout::computeArcClearance` (`slurtielayout.cpp:1322-1332`).
fn compute_arc_clearance(slur_length: f64, cos_angle: f64) -> f64 {
    let clearance = CLEARANCE_TO_LENGTH_RATIO * slur_length * cos_angle * cos_angle;
    clearance.clamp(MIN_CLEARANCE, MAX_CLEARANCE)
}

/// `SlurTieLayout::computeAdjustmentStep` (`slurtielayout.cpp:1387-1397`).
fn adjustment_step(up_sign: f64, slur_length: f64) -> f64 {
    let mut step = up_sign * 0.30;
    if slur_length > LONG_SLUR_LIMIT {
        step *= slur_length / LONG_SLUR_LIMIT;
        step = step.min(1.5);
    }
    step
}

fn cubic_point(p0: Point, p1: Point, p2: Point, p3: Point, t: f64) -> Point {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let b = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    Point::new(
        a * p0.x + b * p1.x + c * p2.x + d * p3.x,
        a * p0.y + b * p1.y + c * p2.y + d * p3.y,
    )
}

/// Solves the collision problem for one slur segment.
///
/// Returns `None` when neither `adjustEndPoints` nor `avoidCollisions` moved
/// anything: the caller then keeps its existing outline byte-for-byte. When
/// an adjustment happened, returns the new outline built as in
/// `computeBezier` (`slurtielayout.cpp:2817-2858`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve(
    items: &[DisplayItem],
    list: &DisplayList,
    events: &[(i32, &Atom)],
    placed_events: &[PlacedEvent],
    signs: &[EventSigns],
    staff_index: usize,
    staff_top_fixed: i32,
    lines: i32,
    first_measure: usize,
    curve: &Curve,
    start_fixed: (i32, i32),
    end_fixed: (i32, i32),
    start_inside: bool,
    end_inside: bool,
    cross_staff: bool,
    over_beams: bool,
    strokes: Strokes,
) -> Option<CurvePath> {
    let up = curve.up;
    let staff_top = f64::from(staff_top_fixed) / SP_F;

    // `SlurTieLayout::computeBezier` (`slurtielayout.cpp:2737-2750`).
    let mut pp1 = Point::new(
        f64::from(start_fixed.0) / SP_F,
        f64::from(start_fixed.1) / SP_F,
    );
    let mut pp2 = Point::new(f64::from(end_fixed.0) / SP_F, f64::from(end_fixed.1) / SP_F);
    let mut changed = adjust_endpoints(&mut pp1, &mut pp2, staff_top, lines, up, strokes);

    let dx = pp2.x - pp1.x;
    let dy = pp2.y - pp1.y;
    let length = sqrt(dx * dx + dy * dy);
    if length <= 0.0 {
        return None;
    }
    let cos_angle = dx / length;
    let sin_angle = dy / length;
    let up_sign = if up { -1.0 } else { 1.0 };

    let shapes = segment_shapes(
        items,
        list,
        events,
        placed_events,
        signs,
        staff_index,
        staff_top_fixed,
        curve,
        up,
        first_measure,
        start_inside,
        end_inside,
        strokes,
    );

    // Local coordinates: origin at pp1, x axis from pp1 to pp2
    // (`slurtielayout.cpp:2752-2768`). The rotation is expressed with the
    // unit vector.
    let to_local = |p: Point| -> Point {
        let v = p - pp1;
        Point::new(
            cos_angle * v.x + sin_angle * v.y,
            -sin_angle * v.x + cos_angle * v.y,
        )
    };
    let mut p2 = to_local(pp2);

    // Default Bezier (`computeBezier`, `slurtielayout.cpp:2777-2802`).
    let d = length;
    let shoulder_w = if d < 2.0 {
        0.60
    } else if d < 10.0 {
        0.5
    } else if d < 18.0 {
        0.6
    } else {
        0.7
    };
    let mut shoulder_h = sqrt((d / 4.0).max(0.0));
    if over_beams {
        shoulder_h *= 0.75;
    }
    if !up {
        shoulder_h = -shoulder_h;
    }
    let c = p2.x;
    let c1 = (c - c * shoulder_w) * 0.5;
    let c2 = c1 + c * shoulder_w;
    let mut p3 = Point::new(c1, -shoulder_h);
    let mut p4 = Point::new(c2, -shoulder_h);

    let mut had_collision = false;
    let mut last_transl = pp1;
    if !shapes.is_empty() {
        let slur_length = abs(p2.x);
        let arc_clearance = -up_sign * compute_arc_clearance(slur_length, cos_angle);

        // `computeAdjustmentBalance` (`slurtielayout.cpp:1334-1362`).
        let infos = event_infos(events);
        let start_cr = find_cr(&infos, curve.start);
        let end_cr = find_cr(&infos, curve.end);
        let has_articulation_above = |index: Option<usize>| -> bool {
            index
                .and_then(|index| signs.get(index))
                .is_some_and(|signs| signs.has_articulation_above(up))
        };
        let left_balance = if start_inside {
            if !end_inside || has_articulation_above(start_cr) || cross_staff {
                0.1
            } else {
                0.4
            }
        } else {
            0.9
        };
        let right_balance = if end_inside {
            if !start_inside || has_articulation_above(end_cr) || cross_staff {
                0.1
            } else {
                0.4
            }
        } else {
            0.9
        };

        let step = adjustment_step(up_sign, slur_length);

        let mut iter = 0usize;
        loop {
            let mut collision = (false, false, false);
            // `toSystemCoordinates` is reset with the current `pp1` at the top
            // of each iteration (`slurtielayout.cpp:994-998`).
            let transl = pp1;
            last_transl = transl;
            let to_system = |p: Point| -> Point {
                Point::new(
                    transl.x + cos_angle * p.x - sin_angle * p.y,
                    transl.y + sin_angle * p.x + cos_angle * p.y,
                )
            };
            let from_system = |p: Point| -> Point {
                let v = p - transl;
                Point::new(
                    cos_angle * v.x + sin_angle * v.y,
                    -sin_angle * v.x + cos_angle * v.y,
                )
            };

            // 19 rectangles along the clearance curve
            // (`slurtielayout.cpp:1002-1017`).
            let bezier_c1 = p3 + Point::new(0.0, arc_clearance);
            let bezier_c2 = p4 + Point::new(0.0, arc_clearance);
            let origin = Point::new(0.0, 0.0);
            let mut rects: Vec<Rect> = Vec::with_capacity(SLUR_RECT_POINTS - 1);
            for i in 0..SLUR_RECT_POINTS - 1 {
                let t1 = i as f64 / SLUR_RECT_POINTS as f64;
                let t2 = (i + 1) as f64 / SLUR_RECT_POINTS as f64;
                let c1p = cubic_point(origin, bezier_c1, bezier_c2, p2, t1);
                let c2p = cubic_point(origin, bezier_c1, bezier_c2, p2, t2);
                rects.push(Rect::from_points(to_system(c1p), to_system(c2p)));
            }
            let sections = rects.len() / 3;
            for (i, rect) in rects.iter().enumerate() {
                let left_section = i < sections;
                let mid_section = i >= sections && i < 2 * sections;
                let right_section = i >= 2 * sections;
                if (left_section && collision.0)
                    || (mid_section && collision.1)
                    || (right_section && collision.2)
                {
                    continue;
                }
                let single = [*rect];
                let clear = if up {
                    clears_vertically(&single, &shapes)
                } else {
                    clears_vertically(&shapes, &single)
                };
                if !clear {
                    if left_section {
                        collision.0 = true;
                    }
                    if mid_section {
                        collision.1 = true;
                    }
                    if right_section {
                        collision.2 = true;
                    }
                }
            }
            if collision.0 || collision.1 || collision.2 {
                had_collision = true;
            }

            if iter.is_multiple_of(2) {
                if collision.0 {
                    let shape_left_step = (1.0 - left_balance) * step / SHAPE_PREFER_CENTER_FACTOR;
                    p3 += Point::new(-abs(shape_left_step), shape_left_step);
                    p4 += Point::new(abs(shape_left_step), shape_left_step) / 2.0;
                }
                if collision.1 {
                    let shape_left_step = (1.0 - left_balance) * step;
                    let shape_right_step = (1.0 - right_balance) * step;
                    let both = (shape_left_step + shape_right_step) / 2.0;
                    p3 += Point::new(0.0, both);
                    p4 += Point::new(0.0, both);
                }
                if collision.2 {
                    let shape_right_step =
                        (1.0 - right_balance) * step / SHAPE_PREFER_CENTER_FACTOR;
                    p4 += Point::new(abs(shape_right_step), shape_right_step);
                    p3 += Point::new(-abs(shape_right_step), shape_right_step) / 2.0;
                }
            } else {
                let p2_sys = to_system(p2);
                let cur_slant = (p2_sys.y - pp1.y) / (p2_sys.x - pp1.x);
                if collision.0 || collision.1 || sin_angle < -cos_angle {
                    let mut end_point_left_step = left_balance * step;
                    if !collision.0
                        && collision.1
                        && abs(cur_slant) > SLANT_REDUCTION_ANGLE
                        && slur_length > SLANT_REDUCTION_LENGTH
                    {
                        let ratio = abs(cur_slant) / SLANT_REDUCTION_ANGLE;
                        let left_is_outer = (up && cur_slant > 0.0) || (!up && cur_slant < 0.0);
                        end_point_left_step *= if left_is_outer { 1.0 / ratio } else { ratio };
                    }
                    let step_x = sin_angle * end_point_left_step;
                    let step_y = cos_angle * end_point_left_step;
                    let pp1_delta = Point::new(step_x, step_y);
                    pp1 += Point::new(0.0, end_point_left_step);
                    p3 += pp1_delta * ((p2.x - p3.x) / p2.x);
                    p4 += pp1_delta * ((p2.x - p4.x) / p2.x);
                    p2 -= pp1_delta;
                    p3 -= pp1_delta;
                    p4 -= pp1_delta;
                }
                if collision.2 || collision.1 || sin_angle > cos_angle {
                    let mut end_point_right_step = right_balance * step;
                    if !collision.2
                        && collision.1
                        && abs(cur_slant) > SLANT_REDUCTION_ANGLE
                        && slur_length > SLANT_REDUCTION_LENGTH
                    {
                        let ratio = abs(cur_slant) / SLANT_REDUCTION_ANGLE;
                        let right_is_outer = (up && cur_slant < 0.0) || (!up && cur_slant > 0.0);
                        end_point_right_step *= if right_is_outer { 1.0 / ratio } else { ratio };
                    }
                    let step_x = sin_angle * end_point_right_step;
                    let step_y = cos_angle * end_point_right_step;
                    let p2_delta = Point::new(step_x, step_y);
                    p2 += p2_delta;
                    p3 += p2_delta * (p3.x / p2.x);
                    p4 += p2_delta * (p4.x / p2.x);
                }
            }

            // Non-ugliness rules (`slurtielayout.cpp:1082-1107`).
            let max_relative_height = abs(p2.x);
            if up {
                p3.y = p3.y.max(-max_relative_height);
                p4.y = p4.y.max(-max_relative_height);
            } else {
                p3.y = p3.y.min(max_relative_height);
                p4.y = p4.y.min(max_relative_height);
            }
            let p3_sys = to_system(p3);
            let p4_sys = to_system(p4);
            let p2_sys = to_system(p2);
            let clamp = |p: Point, low: f64, high: f64| Point::new(p.x.max(low).min(high), p.y);
            let p3_sys = clamp(p3_sys, pp1.x, p2_sys.x);
            let p4_sys = clamp(p4_sys, pp1.x, p2_sys.x);
            p3 = from_system(p3_sys);
            p4 = from_system(p4_sys);

            iter += 1;
            if !(collision.0 || collision.1 || collision.2) || iter >= MAX_ITER {
                break;
            }
        }
    }

    if !changed && !had_collision {
        return None;
    }
    changed = true;
    let _ = changed;

    // `computeBezier` after `avoidCollisions` (`slurtielayout.cpp:2811-2858`).
    let old_start = pp1;
    let mut end_system = Point::new(
        last_transl.x + cos_angle * p2.x - sin_angle * p2.y,
        last_transl.y + sin_angle * p2.x + cos_angle * p2.y,
    );
    let mut start_adjusted = old_start;
    adjust_endpoints(
        &mut start_adjusted,
        &mut end_system,
        staff_top,
        lines,
        up,
        strokes,
    );
    let difference = {
        let v = start_adjusted - old_start;
        Point::new(
            cos_angle * v.x + sin_angle * v.y,
            -sin_angle * v.x + cos_angle * v.y,
        )
    };
    pp1 = start_adjusted;
    pp2 = end_system;
    p3 -= difference;
    p4 -= difference;
    // Recompute local coordinates with the final start point.
    let to_local = |p: Point| -> Point {
        let v = p - pp1;
        Point::new(
            cos_angle * v.x + sin_angle * v.y,
            -sin_angle * v.x + cos_angle * v.y,
        )
    };
    let to_system = |p: Point| -> Point {
        Point::new(
            pp1.x + cos_angle * p.x - sin_angle * p.y,
            pp1.y + sin_angle * p.x + cos_angle * p.y,
        )
    };
    p2 = to_local(pp2);

    let length_fixed = (p2.x * SP_F).round() as i32;
    let thick = f64::from(mid_thickness(length_fixed.max(0), curve.kind, strokes)) / SP_F;
    let thick_local = Point::new(0.0, thick);
    let c1 = to_system(p3 - thick_local);
    let c2 = to_system(p4 - thick_local);
    let back1 = to_system(p3 + thick_local);
    let back2 = to_system(p4 + thick_local);
    let end = to_system(p2);
    Some(CurvePath {
        start: (to_fixed(pp1.x), to_fixed(pp1.y)),
        end: (to_fixed(end.x), to_fixed(end.y)),
        c1: (to_fixed(c1.x), to_fixed(c1.y)),
        c2: (to_fixed(c2.x), to_fixed(c2.y)),
        back1: (to_fixed(back1.x), to_fixed(back1.y)),
        back2: (to_fixed(back2.x), to_fixed(back2.y)),
        stroke: curve_widths(curve.kind, strokes).0,
    })
}
