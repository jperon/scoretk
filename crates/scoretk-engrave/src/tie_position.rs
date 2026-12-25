// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/rendering/score/slurtielayout.cpp` (`calculateIsInside`,
// `computeDefaultStartOrEndPoint`, `noteOpticalCenterForTie`, `adjustX`,
// `adjustXforLedgerLines`, `adjustYforLedgerLines`, `adjustY`,
// `hasEndPointAboveNote`, `resolveVerticalTieCollisions`) and of
// `engraving/dom/tie.cpp` (`isOuterTieOfChord`, `hasTiedSecondInside`) of
// MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited and others,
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

//! Geometry of a tie: placement, optical anchors and the C++ adjustment
//! passes (`adjustX`, `adjustY`, ledger lines and vertical collisions).
//! Units are the engraver's fixed 1/1024 staff space (`SP`); y grows downward.

use alloc::vec::Vec;

use scoretk_core::model::{StyleSettings, TieDotsPlacement, TiePlacement};
use scoretk_smufl::{anchor, glyph, units_to_fixed};

use crate::curves::{Curve, CurveKind, PlacedEvent, PlacedNote};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::identity::NoteIdentity;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// Tie style values read by the geometry (`styledef.cpp:580-582`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TieStyle {
    pub single_note: TiePlacement,
    pub chord: TiePlacement,
    pub dots: TieDotsPlacement,
}

impl Default for TieStyle {
    fn default() -> Self {
        Self {
            single_note: TiePlacement::Outside,
            chord: TiePlacement::Outside,
            dots: TieDotsPlacement::Auto,
        }
    }
}

impl TieStyle {
    /// Reads the three tie style keys of a score.
    pub fn from_style(style: &StyleSettings) -> Self {
        Self {
            single_note: style.tie_placement_single_note,
            chord: style.tie_placement_chord,
            dots: style.tie_dots_placement,
        }
    }
}

/// `SlurTieLayout::calculateIsInside` (`slurtielayout.cpp:3126-3153`).
/// `start_notes` and `end_notes` are the note counts of the two chords;
/// `None` means the chord is absent.
pub fn calculate_is_inside(
    property: Option<TiePlacement>,
    style: &TieStyle,
    start_notes: Option<usize>,
    end_notes: Option<usize>,
) -> bool {
    if let Some(placement) = property {
        if placement != TiePlacement::Auto {
            return placement == TiePlacement::Inside;
        }
    }
    if start_notes.is_none() && end_notes.is_none() {
        return false;
    }
    let start_single = start_notes.is_some_and(|count| count <= 1);
    let end_single = end_notes.is_some_and(|count| count <= 1);
    let should_place_inside = match (start_notes, end_notes) {
        (Some(_), Some(_)) => start_single && end_single,
        (Some(_), None) => start_single,
        (None, Some(_)) => end_single,
        (None, None) => false,
    };
    if should_place_inside {
        style.single_note == TiePlacement::Inside
    } else {
        style.chord == TiePlacement::Inside
    }
}

/// Head width and height in fixed staff spaces (`Note::width`, `height`,
/// `dom/note.cpp`; `TLayout::layoutNote`, `tlayout.cpp:4038-4108`).
fn head_size(head: &str) -> (i32, i32) {
    glyph(head).map_or((SP, SP), |g| {
        (
            units_to_fixed(g.bbox[2] - g.bbox[0]),
            units_to_fixed(g.bbox[3] - g.bbox[1]),
        )
    })
}

/// `SlurTieLayout::noteOpticalCenterForTie` (`slurtielayout.cpp:1731-1748`).
fn optical_center(head: &str, up: bool) -> i32 {
    if head == "noteheadSlashHorizontalEnds" {
        // `HEAD_SLASH`: horizontal ends slash noteheads have no cut-out
        // anchors; the fallback is the head centre.
        let (width, _) = head_size(head);
        return width / 2;
    }
    let found = glyph(head);
    let left = found.and_then(|g| anchor(g, if up { "cutOutNW" } else { "cutOutSW" }));
    let right = found.and_then(|g| anchor(g, if up { "cutOutNE" } else { "cutOutSE" }));
    match (left, right) {
        (Some(l), Some(r)) if (l.0, l.1) != (0, 0) || (r.0, r.1) != (0, 0) => {
            (units_to_fixed(l.0) + units_to_fixed(r.0)) / 2
        }
        _ => {
            let (width, _) = head_size(head);
            width / 2
        }
    }
}

/// `Note::hasAnotherStraightAboveOrBelow` (`dom/note.cpp:4061-4087`): a note
/// of the chord on the same x, on the requested side, widens the visual
/// inset of a tie.
fn has_another_straight(event: &PlacedEvent, note: &PlacedEventNote, up: bool) -> bool {
    for other in &event.notes {
        if other.id == note.id {
            continue;
        }
        if (other.x - note.x).abs() > HALF_SP {
            return false;
        }
        if (up && other.line < note.line) || (!up && other.line > note.line) {
            return true;
        }
    }
    false
}

/// A note of a placed chord, imported from `curves::PlacedEventNote`.
use crate::curves::PlacedEventNote;

fn placed_note(notes: &[(NoteIdentity, PlacedNote)], id: NoteIdentity) -> Option<&PlacedNote> {
    notes
        .iter()
        .find(|(other, _)| *other == id)
        .map(|(_, note)| note)
}

fn event_for_note(events: &[PlacedEvent], id: NoteIdentity) -> Option<&PlacedEvent> {
    events
        .iter()
        .find(|event| event.notes.iter().any(|note| note.id == id))
}

fn endpoint_line(event: &PlacedEvent, id: NoteIdentity) -> Option<i32> {
    event
        .notes
        .iter()
        .find(|note| note.id == id)
        .map(|note| note.line)
}

/// `Tie::isOuterTieOfChord` (`dom/tie.cpp:466-481`).
fn is_outer_of_chord(event: &PlacedEvent, id: NoteIdentity, up: bool, inside: bool) -> bool {
    if inside {
        return false;
    }
    let Some(line) = endpoint_line(event, id) else {
        return false;
    };
    let min = event
        .notes
        .iter()
        .map(|note| note.line)
        .min()
        .unwrap_or(line);
    let max = event
        .notes
        .iter()
        .map(|note| note.line)
        .max()
        .unwrap_or(line);
    (line == min && up) || (line == max && !up)
}

/// `Tie::hasTiedSecondInside` (`dom/tie.cpp:483-501`).
fn has_tied_second_inside(event: &PlacedEvent, line: i32, up: bool, curves: &[Curve]) -> bool {
    let target = if up { line + 1 } else { line - 1 };
    event.notes.iter().any(|note| {
        note.line == target
            && curves.iter().any(|curve| {
                curve.kind == CurveKind::Tie && curve.up == up && curve.start.note == Some(note.id)
            })
    })
}

/// One default tie endpoint in page coordinates.
fn default_point(
    note: &PlacedNote,
    event: &PlacedEvent,
    id: NoteIdentity,
    staff_y: i32,
    start: bool,
    inside: bool,
    up: bool,
) -> (i32, i32) {
    // `SlurTieLayout::computeDefaultStartOrEndPoint` (`:1683-1729`).
    let up_sign = if up { -1 } else { 1 };
    let (width, height) = head_size(note.head);
    let left_right_sign = if start { 1 } else { -1 };
    let base_x = if inside {
        if start {
            width
        } else {
            0
        }
    } else {
        optical_center(note.head, up)
    };
    let base_y = if inside { 0 } else { up_sign * height / 2 };
    let visual_inset = if inside || note.head == "noteheadSlashHorizontalEnds" {
        SP / 5
    } else if has_another_straight(event, &event_note(event, id), up) {
        9 * SP / 20
    } else {
        SP / 10
    };
    let visual_inset = visual_inset * left_right_sign;
    let y_offset = SP / 5 * up_sign;
    let y = staff_y + note.dy + note.line * HALF_SP + base_y + y_offset;
    (note.x + base_x + visual_inset, y)
}

fn event_note(event: &PlacedEvent, id: NoteIdentity) -> PlacedEventNote {
    event
        .notes
        .iter()
        .find(|note| note.id == id)
        .copied()
        .unwrap_or(PlacedEventNote {
            id,
            line: 0,
            head: "noteheadBlack",
            x: 0,
        })
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// Rectangles of the chord's drawn items, filtered like the `Shape` of
/// `SlurTieLayout::adjustX` (`slurtielayout.cpp:2230-2272`).
#[allow(clippy::too_many_arguments)]
fn chord_shape(
    event: &PlacedEvent,
    endpoint: NoteIdentity,
    endpoint_line: i32,
    start: bool,
    up: bool,
    outer: bool,
    is_down_note: bool,
    style: &TieStyle,
    items: &[DisplayItem],
    list: &DisplayList,
) -> Vec<Rect> {
    let ignore_dot = start && (outer || style.dots == TieDotsPlacement::BeforeDots);
    let ignore_arpeggio = is_down_note && !up;
    let ignore_accidental = !start && outer;
    let mut rects = Vec::new();
    for item in items {
        if item.source.measure_ordinal() != Some(event.measure) {
            continue;
        }
        let belongs = event
            .notes
            .iter()
            .any(|note| item.source.same_chord(&note.id));
        if !belongs || item.skyline_ignored {
            continue;
        }
        match item.kind {
            ItemKind::Flag
            | ItemKind::StemSlash
            | ItemKind::LedgerLine
            | ItemKind::Lyrics
            | ItemKind::Harmony
            | ItemKind::FretDiagram
            | ItemKind::Beam
            | ItemKind::Tie
            | ItemKind::Slur => continue,
            ItemKind::Notehead if item.source.is_note(&endpoint) => continue,
            ItemKind::Dot if ignore_dot => continue,
            ItemKind::Arpeggio if ignore_arpeggio => continue,
            ItemKind::Accidental if ignore_accidental => {
                // `ignoreAccidental` (`slurtielayout.cpp:2241-2244`): an
                // accidental inward of an outer tie on the end chord.
                let line = event
                    .notes
                    .iter()
                    .find(|note| item.source.is_note(&note.id))
                    .map(|note| note.line);
                if let Some(line) = line {
                    let inward = if up {
                        line >= endpoint_line
                    } else {
                        line <= endpoint_line
                    };
                    if inward {
                        continue;
                    }
                }
            }
            _ => {}
        }
        if let Some((left, top, right, bottom)) = item.bbox(list) {
            rects.push(Rect {
                left,
                top,
                right,
                bottom,
            });
        }
    }
    rects
}

#[allow(clippy::too_many_arguments)]
fn adjust_x(
    event: &PlacedEvent,
    note_id: NoteIdentity,
    note: &PlacedNote,
    other_event: Option<&PlacedEvent>,
    tie: &Curve,
    start: bool,
    inside: bool,
    up: bool,
    staff_y: i32,
    style: &TieStyle,
    strokes: Strokes,
    curves: &[Curve],
    items: &[DisplayItem],
    list: &DisplayList,
    lines: i32,
    x: i32,
    y: i32,
) -> i32 {
    // `SlurTieLayout::adjustX` (`slurtielayout.cpp:2168-2276`).
    let padding = SP / 5 * if start { 1 } else { -1 };
    let is_grace = event.grace
        || other_event.is_some_and(|other| {
            other.grace && other.segment == event.segment && other.measure == event.measure
        });
    let _ = is_grace; // item coordinates are already translated by the layout
    let outer = is_outer_of_chord(event, note_id, up, inside);
    let line = note.line;
    let is_down_note = event
        .notes
        .iter()
        .map(|note| note.line)
        .max()
        .is_some_and(|max| line == max);

    let mut resulting_x = x;

    // `clearAllDots` (`:2203-2217`): dots placed after the tie.
    if start && style.dots == TieDotsPlacement::AfterDots && !outer && event.dots > 0 {
        let mut dots_right: Option<i32> = None;
        for item in items {
            if item.kind != ItemKind::Dot
                || item.source.measure_ordinal() != Some(event.measure)
                || !event
                    .notes
                    .iter()
                    .any(|note| item.source.same_chord(&note.id))
            {
                continue;
            }
            if let Some((_, _, right, _)) = item.bbox(list) {
                dots_right = Some(dots_right.map_or(right, |current| current.max(right)));
            }
        }
        if let Some(right) = dots_right {
            resulting_x = right + padding;
            return resulting_x;
        }
    }

    if outer {
        let other_tie = if start {
            curves.iter().find(|other| {
                other.id != tie.id
                    && other.kind == CurveKind::Tie
                    && other.end.note == Some(note_id)
            })
        } else {
            curves.iter().find(|other| {
                other.id != tie.id
                    && other.kind == CurveKind::Tie
                    && other.start.note == Some(note_id)
            })
        };
        if let Some(other) = other_tie {
            if other.up == up && !other.inside {
                resulting_x += SP / 10 * if start { 1 } else { -1 };
            }
        }
    }

    let chord_up = event.stem.is_some_and(|(stem_up, _)| stem_up);
    let avoid_stem = event.stem.is_some_and(|_| chord_up == up);
    if outer && !avoid_stem {
        return resulting_x;
    }

    let rects = chord_shape(
        event,
        note_id,
        line,
        start,
        up,
        outer,
        is_down_note,
        style,
        items,
        list,
    );
    let arc_side = 3 * SP / 10;
    let points_side = 3 * SP / 20;
    let y_below = y - if up { arc_side } else { points_side };
    let y_above = y + if up { points_side } else { arc_side };
    let mut edge: Option<i32> = None;
    for rect in &rects {
        if rect.bottom > y_below && rect.top < y_above {
            edge = Some(match edge {
                Some(current) if start => current.max(rect.right),
                Some(current) => current.min(rect.left),
                None => {
                    if start {
                        rect.right
                    } else {
                        rect.left
                    }
                }
            });
        }
    }
    if let Some(edge) = edge {
        let point_to_clear = edge + padding;
        resulting_x = if start {
            resulting_x.max(point_to_clear)
        } else {
            resulting_x.min(point_to_clear)
        };
    }

    if !inside {
        adjust_x_for_ledger_lines(
            event,
            note_id,
            line,
            start,
            up,
            staff_y,
            padding,
            line_endpoint_is_outer(event, line),
            &mut resulting_x,
            items,
            list,
            lines,
        );
    }
    let _ = strokes;
    resulting_x
}

fn line_endpoint_is_outer(event: &PlacedEvent, line: i32) -> bool {
    let min = event.notes.iter().map(|note| note.line).min();
    let max = event.notes.iter().map(|note| note.line).max();
    Some(line) == min || Some(line) == max
}

/// `SlurTieLayout::adjustXforLedgerLines` (`slurtielayout.cpp:2278-2320`).
#[allow(clippy::too_many_arguments)]
fn adjust_x_for_ledger_lines(
    event: &PlacedEvent,
    note_id: NoteIdentity,
    line: i32,
    start: bool,
    _up: bool,
    _staff_y: i32,
    padding: i32,
    is_outer_note: bool,
    resulting_x: &mut i32,
    items: &[DisplayItem],
    list: &DisplayList,
    lines: i32,
) {
    if is_outer_note {
        return;
    }
    let mut ledgers_above = false;
    let mut ledgers_below = false;
    fallback_ledgers(event, &mut ledgers_above, &mut ledgers_below);
    let is_odd_line = line % 2 != 0;
    let is_above_staff = line <= 0;
    let is_below_staff = line >= 2 * (lines - 1);
    let is_inside_staff = !is_above_staff && !is_below_staff;
    if is_odd_line
        || is_inside_staff
        || (is_above_staff && !ledgers_above)
        || (is_below_staff && !ledgers_below)
    {
        return;
    }
    let mut edge: Option<i32> = None;
    for item in items {
        if item.source.measure_ordinal() != Some(event.measure)
            || !item.source.is_note(&note_id)
            || item.skyline_ignored
        {
            continue;
        }
        if matches!(
            item.kind,
            ItemKind::Dot
                | ItemKind::LedgerLine
                | ItemKind::Stem
                | ItemKind::Flag
                | ItemKind::Beam
                | ItemKind::Tie
                | ItemKind::Slur
        ) {
            continue;
        }
        if let Some((left, _, right, _)) = item.bbox(list) {
            edge = Some(match edge {
                Some(current) if start => current.max(right),
                Some(current) => current.min(left),
                None => {
                    if start {
                        right
                    } else {
                        left
                    }
                }
            });
        }
    }
    if let Some(edge) = edge {
        let x_edge = edge + padding;
        *resulting_x = if start {
            (*resulting_x).max(x_edge)
        } else {
            (*resulting_x).min(x_edge)
        };
    }
}

fn fallback_ledgers(event: &PlacedEvent, above: &mut bool, below: &mut bool) {
    for note in &event.notes {
        for ledger in crate::grace::ledger_lines(note.line) {
            if ledger < 0 {
                *above = true;
            } else {
                *below = true;
            }
            if *above && *below {
                return;
            }
        }
    }
}

fn event_has_ledger_lines(event: &PlacedEvent) -> bool {
    event
        .notes
        .iter()
        .any(|note| crate::grace::ledger_lines(note.line).next().is_some())
}

/// `SlurTieLayout::adjustYforLedgerLines` (`slurtielayout.cpp:2322-2351`).
#[allow(clippy::too_many_arguments)]
fn adjust_y_for_ledger_lines(
    event: &PlacedEvent,
    up: bool,
    staff_y: i32,
    p1: &mut (i32, i32),
    p2: &mut (i32, i32),
) {
    if !event_has_ledger_lines(event) {
        return;
    }
    let up_sign = if up { -1 } else { 1 };
    let margin = 2 * SP / 5;
    let mut ledgers: Vec<i32> = Vec::new();
    for note in &event.notes {
        for ledger in crate::grace::ledger_lines(note.line) {
            if !ledgers.contains(&ledger) {
                ledgers.push(ledger);
            }
        }
    }
    for ledger in ledgers {
        let ledger_y = staff_y + event.dy + ledger * HALF_SP;
        let y_diff = up_sign * (ledger_y - p1.1);
        if y_diff > 0 && y_diff < margin {
            let shift = -up_sign * (margin - y_diff);
            p1.1 += shift;
            p2.1 += shift;
            break;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BBox {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// Box of the tie segment shape built by `SlurTieLayout::fillShape`
/// (`slurtielayout.cpp:3206-3231`): rectangles along the centre cubic,
/// widened to the local mid thickness.
fn shape_bbox(path: CurvePath, length: i32, mid_half: i32) -> BBox {
    let c1 = (
        (path.c1.0 + path.back1.0) / 2,
        (path.c1.1 + path.back1.1) / 2,
    );
    let c2 = (
        (path.c2.0 + path.back2.0) / 2,
        (path.c2.1 + path.back2.1) / 2,
    );
    let mut n = (5 * length + SP / 2) / SP;
    n = n.clamp(20, 50);
    let point = |t: i32| -> (i32, i32) {
        let t = i64::from(t);
        let mt = 1024 - t;
        let a = mt * mt * mt;
        let b = 3 * mt * mt * t;
        let c = 3 * mt * t * t;
        let d = t * t * t;
        let denom = 1024i64 * 1024 * 1024;
        let x = (a * i64::from(path.start.0)
            + b * i64::from(c1.0)
            + c * i64::from(c2.0)
            + d * i64::from(path.end.0))
            / denom;
        let y = (a * i64::from(path.start.1)
            + b * i64::from(c1.1)
            + c * i64::from(c2.1)
            + d * i64::from(path.end.1))
            / denom;
        (x as i32, y as i32)
    };
    let mut prev = path.start;
    let mut bbox = BBox {
        left: path.start.0.min(path.end.0),
        top: path.start.1.min(path.end.1),
        right: path.start.0.max(path.end.0),
        bottom: path.start.1.max(path.end.1),
    };
    let thickness = 2 * mid_half;
    for i in 1..=n {
        let t = i * 1024 / n;
        let p = point(t);
        let (left, right) = (prev.0.min(p.0), prev.0.max(p.0));
        let (mut top, mut bottom) = (prev.1.min(p.1), prev.1.max(p.1));
        let factor = 1024 - 2 * (512 - t).abs();
        let approx = factor * thickness / 1024;
        if bottom - top < approx {
            let adjust = (approx - (bottom - top)) / 2;
            top -= adjust;
            bottom += adjust;
        }
        bbox.left = bbox.left.min(left);
        bbox.right = bbox.right.max(right);
        bbox.top = bbox.top.min(top);
        bbox.bottom = bbox.bottom.max(bottom);
        prev = p;
    }
    bbox
}

fn build_path(
    start: (i32, i32),
    end: (i32, i32),
    up: bool,
    shoulder: i32,
    strokes: Strokes,
) -> (CurvePath, i32, i32) {
    let path = crate::curves::shape(CurveKind::Tie, start, end, up, 0, shoulder, false, strokes);
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let length = crate::curves::isqrt(
        (i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64,
    ) as i32;
    let length = length.max(1);
    let mid_half = crate::curves::mid_thickness(length, CurveKind::Tie, strokes);
    (path, length, mid_half)
}

fn floor_div(value: i32, divisor: i32) -> i32 {
    value.div_euclid(divisor)
}

fn ceil_div(value: i32, divisor: i32) -> i32 {
    -(-value).div_euclid(divisor)
}

fn round_div(value: i64, divisor: i64) -> i64 {
    if value >= 0 {
        (value + divisor / 2) / divisor
    } else {
        -((-value + divisor / 2) / divisor)
    }
}

/// `SlurTieLayout::adjustY` (`slurtielayout.cpp:2353-2463`).
#[allow(clippy::too_many_arguments)]
fn adjust_y(
    start_note: Option<(&PlacedNote, &PlacedEvent, NoteIdentity)>,
    end_note: Option<(&PlacedNote, &PlacedEvent, NoteIdentity)>,
    start_x: i32,
    end_x: i32,
    up: bool,
    inside: bool,
    outer_start: bool,
    outer_end: bool,
    tied_second_inside: bool,
    staff_y: i32,
    lines: i32,
    strokes: Strokes,
    p1: &mut (i32, i32),
    p2: &mut (i32, i32),
    shoulder: &mut i32,
) -> CurvePath {
    let up_sign = if up { -1 } else { 1 };
    let half_line_corr = strokes.staff_line_width / 2 * up_sign;
    let limit_bad = 3 * SP / 20; // 0.15 sp

    // 1. Bad endpoint protrusion (`:2382-2397`).
    let end_point_y = p1.1 - staff_y;
    let closest = if up {
        floor_div(end_point_y, SP)
    } else {
        ceil_div(end_point_y, SP)
    };
    let inside_staff = closest >= 0 && closest < lines;
    let inside_ledgers = !inside_staff && !outer_start;
    let line_y = closest * SP - half_line_corr;
    let protrusion = (end_point_y - line_y).abs();
    if protrusion < limit_bad && (inside_staff || inside_ledgers) {
        let corrected = staff_y + closest * SP + half_line_corr + limit_bad * up_sign;
        p1.1 = corrected;
        p2.1 = corrected;
    }

    // 2. Bad arc protrusion (`:2402-2462`).
    let (mut path, length, mid_half) = build_path(*p1, *p2, up, *shoulder, strokes);
    let bbox = shape_bbox(path, length, mid_half);
    let tie_length = bbox.right - bbox.left;
    let tie_height = bbox.bottom - bbox.top;
    let mid_thickness = 2 * mid_half;
    let top_rel = bbox.top - staff_y;
    let bottom_rel = bbox.bottom - staff_y;
    let y_outer = if up { top_rel } else { bottom_rel };
    let y_inner = y_outer - mid_thickness * up_sign;
    let y_mid = (y_outer + y_inner) / 2;
    let closest_arc = round_div(i64::from(y_mid), i64::from(SP)) as i32;
    if closest_arc < 0 || closest_arc >= lines {
        return path;
    }
    let arc_line = closest_arc * SP - half_line_corr;
    let arc_line_inner = closest_arc * SP + half_line_corr;
    let outward_margin = -up_sign * (y_outer - arc_line);
    let inward_margin = up_sign * (y_inner - arc_line_inner);
    let limit = if tie_length < 3 * SP {
        SP / 10
    } else {
        3 * SP / 20
    };
    let increase_arc = outward_margin - limit / 2 < inward_margin;
    let mut correct_outwards = inward_margin < limit && increase_arc;
    let correct_inwards = outward_margin < limit && !increase_arc;
    if !correct_inwards && !correct_outwards {
        return path;
    }

    let is_small = tie_length < 2 * SP && tie_height < 7 * SP / 10;
    if is_small {
        let has_endpoint_above = {
            let start_above =
                start_note.is_some_and(|(note, _, _)| start_x < note.x + head_size(note.head).0);
            let end_above = end_note.is_some_and(|(note, _, _)| end_x > note.x);
            start_above || end_above
        };
        if !inside && !outer_start && !outer_end && !tied_second_inside && !has_endpoint_above {
            let y_correction = -up_sign * (limit - outward_margin);
            p1.1 += y_correction;
            p2.1 += y_correction;
            *shoulder = 0;
            let (rebuilt, _, _) = build_path(*p1, *p2, up, 0, strokes);
            return rebuilt;
        } else {
            correct_outwards = true;
        }
    }

    let mut arc_correction = if correct_outwards {
        limit - inward_margin
    } else {
        limit - outward_margin
    };
    let max_correction = 3 * tie_height / 4;
    let rest = (arc_correction - max_correction).max(0);
    if arc_correction > max_correction {
        arc_correction = max_correction;
    }
    if correct_outwards {
        if rest > 0 {
            let shift = rest * up_sign;
            p1.1 += shift;
            p2.1 += shift;
        }
        let raw = -arc_correction;
        *shoulder = raw;
        let (rebuilt, _, _) = build_path(*p1, *p2, up, raw, strokes);
        path = rebuilt;
    } else if correct_inwards {
        let raw = arc_correction;
        *shoulder = raw;
        let (rebuilt, _, _) = build_path(*p1, *p2, up, raw, strokes);
        path = rebuilt;
    }
    path
}

/// Intermediate state of a tie segment after the initial layout passes.
#[derive(Clone, Debug)]
pub(crate) struct TieWork {
    pub path: CurvePath,
    group: Option<(usize, bool)>,
    line: i32,
    up: bool,
    staff_y: i32,
    start: (i32, i32),
    end: (i32, i32),
    shoulder: i32,
    length: i32,
    mid_half: i32,
    strokes: Strokes,
}

impl TieWork {
    fn rebuild(&mut self) {
        let (path, length, mid_half) =
            build_path(self.start, self.end, self.up, self.shoulder, self.strokes);
        self.path = path;
        self.length = length;
        self.mid_half = mid_half;
    }

    fn relative_bbox(&self) -> BBox {
        let bbox = shape_bbox(self.path, self.length, self.mid_half);
        BBox {
            left: bbox.left,
            top: bbox.top - self.staff_y,
            right: bbox.right,
            bottom: bbox.bottom - self.staff_y,
        }
    }
}

/// `SlurTieLayout::resolveVerticalTieCollisions` (`slurtielayout.cpp:2487-2560`).
pub(crate) fn resolve_vertical_collisions(works: &mut [TieWork], lines: i32) {
    // Group by source chord and direction (forward ties at the start chord,
    // backward ties at the end chord). `PlacedEvent::index` is unique in the
    // system, so (index, forward) identifies the chord group.
    let mut keys: Vec<(usize, bool)> = Vec::new();
    for work in works.iter() {
        if let Some(key) = work.group {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    for key in keys {
        let indices: Vec<usize> = works
            .iter()
            .enumerate()
            .filter(|(_, work)| work.group == Some(key))
            .map(|(index, _)| index)
            .collect();
        if indices.len() < 2 {
            continue;
        }
        let mut downward: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&index| !works[index].up)
            .collect();
        let mut upward: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&index| works[index].up)
            .collect();
        // C++ walks `chord->notes()` from bottom to top (ascending pitch):
        // `downwardTies` is filled with push_front (top to bottom, ascending
        // line), `upwardTies` with push_back (bottom to top, descending line).
        downward.sort_by_key(|&index| works[index].line);
        upward.sort_by_key(|&index| core::cmp::Reverse(works[index].line));

        let fix_pair = |works: &mut [TieWork], this_index: usize, next_index: usize| {
            let up = works[this_index].up;
            let up_sign = if up { -1 } else { 1 };
            let margin = 3 * SP / 20;
            let this_bbox = works[this_index].relative_bbox();
            let next_bbox = works[next_index].relative_bbox();
            let this_outer = if up { this_bbox.top } else { this_bbox.bottom };
            let next_inner = (if up { next_bbox.top } else { next_bbox.bottom })
                - up_sign * 2 * works[next_index].mid_half;
            let collision = up_sign * (next_inner - this_outer) < margin;
            if !collision {
                return;
            }
            let mut y_mid = (this_outer + next_inner) / 2;
            let half_line_dist = SP / 2;
            let mid_line = round_div(i64::from(y_mid), i64::from(half_line_dist));
            let inside_staff = mid_line >= -1 && mid_line <= i64::from(2 * (lines - 1) + 1);
            if inside_staff {
                y_mid = (mid_line * i64::from(half_line_dist)) as i32;
            }
            let this_correction = y_mid - up_sign * margin / 2 - this_outer;
            let next_correction = y_mid + up_sign * margin / 2 - next_inner;
            works[this_index].shoulder -= up_sign * this_correction;
            works[next_index].shoulder -= up_sign * next_correction;
            works[this_index].rebuild();
            works[next_index].rebuild();
        };
        for pair in upward.windows(2) {
            fix_pair(works, pair[0], pair[1]);
        }
        for pair in downward.windows(2) {
            fix_pair(works, pair[0], pair[1]);
        }
    }
}

/// Computes one tie segment on a system.
///
/// `start_inside`/`end_inside` say whether each end belongs to the system;
/// `open_start`/`open_end` are the system's open-line abscissas
/// (`crate::open_ends`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_tie(
    curve: &Curve,
    start_inside: bool,
    end_inside: bool,
    open_start: i32,
    open_end: i32,
    staff_y: i32,
    lines: i32,
    style: &TieStyle,
    strokes: Strokes,
    placed_notes: &[(NoteIdentity, PlacedNote)],
    placed_events: &[PlacedEvent],
    items: &[DisplayItem],
    list: &DisplayList,
    curves: &[Curve],
) -> Option<TieWork> {
    if !start_inside && !end_inside {
        return None;
    }
    let up = curve.up;
    let inside = curve.inside;
    let start_id = curve.start.note?;
    let end_id = curve.end.note?;
    let start_note = placed_note(placed_notes, start_id);
    let end_note = placed_note(placed_notes, end_id);
    let start_event = event_for_note(placed_events, start_id);
    let end_event = event_for_note(placed_events, end_id);

    let single = start_inside && end_inside;
    let begin = start_inside && !end_inside;

    let mut p1;
    let mut p2;
    if single {
        let sn = start_note?;
        let en = end_note?;
        let se = start_event?;
        let ee = end_event?;
        p1 = default_point(sn, se, start_id, staff_y, true, inside, up);
        p2 = default_point(en, ee, end_id, staff_y, false, inside, up);
    } else if begin {
        let sn = start_note?;
        let se = start_event?;
        p1 = default_point(sn, se, start_id, staff_y, true, inside, up);
        p2 = (open_end, p1.1);
    } else {
        let en = end_note?;
        let ee = end_event?;
        p2 = default_point(en, ee, end_id, staff_y, false, inside, up);
        p1 = (open_start, p2.1);
    }

    // `forceHorizontal` (`slurtielayout.cpp:2152-2166`).
    if let (Some(sn), Some(en)) = (start_note, end_note) {
        if sn.line == en.line && sn.dy == en.dy {
            let outer_y = if up { p1.1.min(p2.1) } else { p1.1.max(p2.1) };
            if single {
                p1.1 = outer_y;
                p2.1 = outer_y;
            }
        }
    }

    // `adjustX` (`slurtielayout.cpp:2168-2276`): BEGIN adjusts the start
    // only, END the end only, SINGLE both.
    let mut outer_start = false;
    let mut outer_end = false;
    if start_inside {
        if let (Some(sn), Some(se)) = (start_note, start_event) {
            outer_start = is_outer_of_chord(se, start_id, up, inside);
            p1.0 = adjust_x(
                se, start_id, sn, end_event, curve, true, inside, up, staff_y, style, strokes,
                curves, items, list, lines, p1.0, p1.1,
            );
        }
    }
    if end_inside {
        if let (Some(en), Some(ee)) = (end_note, end_event) {
            outer_end = is_outer_of_chord(ee, end_id, up, inside);
            p2.0 = adjust_x(
                ee,
                end_id,
                en,
                start_event,
                curve,
                false,
                inside,
                up,
                staff_y,
                style,
                strokes,
                curves,
                items,
                list,
                lines,
                p2.0,
                p2.1,
            );
        }
    }

    // `adjustYforLedgerLines` (`:2322-2351`): start note for SINGLE/BEGIN,
    // end note for END.
    if let Some((se, sn)) = if start_inside {
        start_event.map(|event| (event, start_note))
    } else {
        end_event.map(|event| (event, end_note))
    } {
        if sn.is_some() {
            adjust_y_for_ledger_lines(se, up, staff_y, &mut p1, &mut p2);
        }
    }

    let tied_second_inside = start_event.is_some_and(|event| {
        start_note.is_some_and(|note| has_tied_second_inside(event, note.line, up, curves))
    });
    let mut shoulder = 0;
    let path = adjust_y(
        start_note
            .zip(start_event)
            .map(|(note, event)| (note, event, start_id)),
        end_note
            .zip(end_event)
            .map(|(note, event)| (note, event, end_id)),
        p1.0,
        p2.0,
        up,
        inside,
        outer_start,
        outer_end,
        tied_second_inside,
        staff_y,
        lines,
        strokes,
        &mut p1,
        &mut p2,
        &mut shoulder,
    );

    // `SlurTieLayout::computeBezier` (`slurtielayout.cpp:2642-2648`): a tie
    // whose end is not to the right of its start (or has zero horizontal
    // length after rotation) has no path.
    if p2.0 <= p1.0 {
        return None;
    }
    let group = if start_inside {
        start_event.map(|event| (event.index, true))
    } else {
        end_event.map(|event| (event.index, false))
    };
    let line = if start_inside {
        start_note.map_or(0, |note| note.line)
    } else {
        end_note.map_or(0, |note| note.line)
    };
    let dx = p2.0 - p1.0;
    let dy = p2.1 - p1.1;
    let length = crate::curves::isqrt(
        (i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64,
    ) as i32;
    let length = length.max(1);
    let mid_half = crate::curves::mid_thickness(length, CurveKind::Tie, strokes);
    Some(TieWork {
        path,
        group,
        line,
        up,
        staff_y,
        start: p1,
        end: p2,
        shoulder,
        length,
        mid_half,
        strokes,
    })
}
