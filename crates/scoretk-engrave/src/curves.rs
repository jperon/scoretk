// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/slurtielayout.cpp` of MuseScore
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

//! Ties and phrasing slurs, resolved against the compact atoms.
//!
//! The model keeps a tie as a pair of [`NoteId`] links between notes
//! (`engraving/dom/tie.h`) and a slur as a [`SpannerType::Slur`] spanner. The
//! page pass only knows atoms, so the curve endpoints travel with the measures
//! they span: [`attach`] resolves them once per staff, [`place_system`] turns
//! the part of each curve drawn on one system into a filled Bézier outline.
//! Shapes and thicknesses follow `SlurTieLayout::computeBezier` and
//! `computeMidThickness` (`slurtielayout.cpp:2638-2862`, `:3176-3204`).

use alloc::vec::Vec;

use scoretk_core::model::{NoteId, Placement, Score, SpannerNotation, SpannerType, Tick};

use crate::atoms::{Atom, MeasureAtom};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::identity::NoteIdentity;
use crate::style::{HALF_SP, SP};

/// SMuFL end width of a tie or slur (`tieEndWidth`/`slurEndWidth`,
/// `styledef.cpp:562,566`: 0.05 sp), in fixed staff spaces.
const END_WIDTH: i32 = 51;
/// SMuFL mid width (`tieMidWidth`/`slurMidWidth`, `styledef.cpp:563,567`:
/// 0.21 sp).
const MID_WIDTH: i32 = 215;
/// Shortest tie considered normal (`minTieLength`, `styledef.cpp:569`: 1 sp).
const MIN_TIE_LENGTH: i32 = SP;
/// Below this length the thickness tapers (`computeMidThickness`,
/// `slurtielayout.cpp:3190`: `shortTieLimit = 4`).
const SHORT_TIE_LIMIT: i32 = 4 * SP;

/// Which kind of curve an outline draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    Tie,
    Slur,
}

/// One end of a curve, in atom coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveEnd {
    /// 0-based measure ordinal (`MeasureAtom::ordinal`).
    pub measure: usize,
    /// Source segment index in the measure.
    pub segment: u16,
    /// Voice (0..3).
    pub voice: u8,
    /// Note identity for ties; `None` when the end anchors on a chord.
    pub note: Option<NoteIdentity>,
}

/// A tie or slur, stored in every measure it spans so a page can draw the
/// part of it belonging to any system without reading the score again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curve {
    /// Unique within one staff; de-duplicates the copies in spanned measures.
    pub id: u32,
    pub kind: CurveKind,
    pub start: CurveEnd,
    pub end: CurveEnd,
    /// Drawn above the notes (`true`) or below (`false`).
    pub up: bool,
}

/// A drawn note of the model, with the atom coordinates of its chord.
#[derive(Clone, Copy, Debug)]
pub struct NotePlace {
    pub note: NoteId,
    pub end: CurveEnd,
    pub stem_up: bool,
}

/// Resolves the ties of one staff into [`Curve`]s and stores each one in every
/// measure it spans. `places` comes from the chord pass, which knows the
/// stable identity of each drawn note.
pub fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom], places: &[NotePlace]) {
    let mut curves: Vec<Curve> = Vec::new();
    for place in places {
        let Some(note) = score.notes.get(place.note.index()) else {
            continue;
        };
        let Some(target_id) = note.tie_forward else {
            continue;
        };
        if !note.tie_forward_visible {
            continue;
        }
        let Some(target) = places.iter().find(|other| other.note == target_id) else {
            continue;
        };
        if score
            .notes
            .get(target_id.index())
            .is_some_and(|note| !note.tie_back_visible)
        {
            continue;
        }
        curves.push(Curve {
            id: curves.len() as u32,
            kind: CurveKind::Tie,
            start: place.end,
            end: target.end,
            // A tie sits opposite its stem; `<up>` overrides (`tie_up`).
            up: note.tie_up.unwrap_or(!place.stem_up),
        });
    }
    // A slur is a spanner between two ticks of one track
    // (`engraving/dom/slur.h`). Its ends become segment anchors, and its
    // direction follows an explicit placement or the stems under it
    // (`SlurTieLayout::computeUp`, `slurtielayout.cpp:2570-2637`).
    for spanner in &score.spanners {
        if spanner.kind != SpannerType::Slur || !spanner.visible {
            continue;
        }
        if spanner.start.track.staff().index() != staff {
            continue;
        }
        let slur = match &spanner.notation {
            Some(SpannerNotation::Slur(slur)) => Some(slur),
            _ => None,
        };
        if slur.is_some_and(|slur| !slur.visible) {
            continue;
        }
        let voice = spanner.start.track.voice();
        let Some(start) = find_end(atoms, score, spanner.start.tick, voice) else {
            continue;
        };
        let Some(end) = find_end(atoms, score, spanner.end.tick, voice) else {
            continue;
        };
        let up = match slur.and_then(|slur| slur.placement) {
            Some(Placement::Above) => true,
            Some(Placement::Below) => false,
            _ => slur_direction(atoms, start, end),
        };
        curves.push(Curve {
            id: curves.len() as u32,
            kind: CurveKind::Slur,
            start,
            end,
            up,
        });
    }
    distribute(atoms, &curves);
}

/// Segment anchor of the chord at `tick` in `voice`.
fn find_end(atoms: &[MeasureAtom], score: &Score, tick: Tick, voice: u8) -> Option<CurveEnd> {
    let atom = atoms
        .iter()
        .find(|atom| {
            score
                .measures
                .get(atom.ordinal)
                .is_some_and(|measure| measure.start_tick <= tick && tick < measure.end_tick())
        })
        .or_else(|| {
            atoms.iter().rev().find(|atom| {
                score
                    .measures
                    .get(atom.ordinal)
                    .is_some_and(|measure| tick == measure.end_tick())
            })
        })?;
    let measure = score.measures.get(atom.ordinal)?;
    let relative = (tick - measure.start_tick).ticks(1920) as i32;
    let event = atom
        .events
        .iter()
        .filter(|event| event.voice == u32::from(voice) && event.chord.is_some())
        .min_by_key(|event| (event.tick - relative).abs())?;
    Some(CurveEnd {
        measure: atom.ordinal,
        segment: event.segment,
        voice,
        note: None,
    })
}

/// Default slur direction: with several voices sounding together the slur
/// follows its voice's direction (voices 1 and 3 above, 2 and 4 below, like
/// `\voiceOne`..`\voiceFour` in LilyPond). MuseScore's
/// `SlurTieLayout::computeUp` (`slurtielayout.cpp:2606-2623`) selects the
/// polyphony case the same way but forces every voice after the first one
/// below; the parity kept here leaves voice 3 above, like its stem
/// (`ChordLayout::computeUp`, `chordlayout.cpp:1584-1588`). Without
/// polyphony, the slur sits on the notehead side, i.e. opposite the majority
/// of the stems it covers; an even split falls back to the first chord.
fn slur_direction(atoms: &[MeasureAtom], start: CurveEnd, end: CurveEnd) -> bool {
    let first = start.measure.min(end.measure);
    let last = start.measure.max(end.measure);
    if polyphonic(atoms, first, last) {
        return u32::from(start.voice).is_multiple_of(2);
    }
    let mut up = 0;
    let mut down = 0;
    let mut first_stem_up = None;
    for atom in atoms {
        if atom.ordinal < first || atom.ordinal > last {
            continue;
        }
        for event in &atom.events {
            let Some(chord) = &event.chord else {
                continue;
            };
            if chord.grace {
                continue;
            }
            if first_stem_up.is_none()
                && atom.ordinal == start.measure
                && event.segment == start.segment
            {
                first_stem_up = Some(chord.stem_up);
            }
            if chord.stem_up {
                up += 1;
            } else {
                down += 1;
            }
        }
    }
    if down > up {
        true
    } else if up > down {
        false
    } else {
        !first_stem_up.unwrap_or(true)
    }
}

/// `Measure::hasVoices(staffIdx, tick, len)` (`measure.cpp:2360-2419`), the
/// test `SlurTieLayout::computeUp` consults: true when two voices of the
/// staff sound at the same time. Atom events carry their voice, tick and
/// duration, so this is the same overlap test as the stem direction.
fn polyphonic(atoms: &[MeasureAtom], first: usize, last: usize) -> bool {
    atoms
        .iter()
        .filter(|atom| atom.ordinal >= first && atom.ordinal <= last)
        .any(|atom| {
            let spans: Vec<(u32, i32, i32)> = atom
                .events
                .iter()
                .filter(|event| event.ticks > 0)
                .map(|event| (event.voice, event.tick, event.tick + event.ticks))
                .collect();
            spans.iter().enumerate().any(|(index, a)| {
                spans[index + 1..]
                    .iter()
                    .any(|b| a.0 != b.0 && a.1 < b.2 && b.1 < a.2)
            })
        })
}

/// Copies each curve into every measure between its two ends.
fn distribute(atoms: &mut [MeasureAtom], curves: &[Curve]) {
    for curve in curves {
        let first = curve.start.measure.min(curve.end.measure);
        let last = curve.start.measure.max(curve.end.measure);
        for atom in atoms.iter_mut() {
            if atom.ordinal >= first && atom.ordinal <= last {
                atom.curves.push(*curve);
            }
        }
    }
}

/// One note of a system, in page-local fixed coordinates.
#[derive(Clone, Copy, Debug)]
struct PlacedNote {
    x: i32,
    line: i32,
    head: &'static str,
}

/// One chord/rest event of a system, indexed like a slur end.
#[derive(Clone, Debug)]
struct PlacedEvent {
    measure: usize,
    segment: u16,
    voice: u32,
    x: i32,
    /// `(model note index, line, head)` of every drawn note.
    notes: Vec<(u32, i32, &'static str)>,
}

/// One curve end resolved to page coordinates.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    x: i32,
    line: i32,
    head: &'static str,
    inside: bool,
}

/// Draws the part of every curve that belongs to one system of one staff.
///
/// `atoms` is the system's slice of the staff atoms, `grids` its shared
/// horizontal grids, `events` the placed events (absolute x), `y` the top line
/// of the staff and `left`/`right` the system's horizontal bounds.
#[allow(clippy::too_many_arguments)]
pub fn place_system(
    out: &mut DisplayList,
    atoms: &[MeasureAtom],
    events: &[(i32, &Atom)],
    staff_y: i32,
    left: i32,
    right: i32,
    part: usize,
) {
    let Some(first_atom) = atoms.first() else {
        return;
    };
    let first_measure = first_atom.ordinal;
    let last_measure = atoms.last().map_or(first_measure, |atom| atom.ordinal);
    let mut curves: Vec<Curve> = Vec::new();
    for atom in atoms {
        for curve in &atom.curves {
            if !curves.iter().any(|known| known.id == curve.id) {
                curves.push(*curve);
            }
        }
    }
    if curves.is_empty() {
        return;
    }
    let mut placed_notes: Vec<(NoteIdentity, PlacedNote)> = Vec::new();
    let mut placed_events: Vec<PlacedEvent> = Vec::new();
    let mut event_index = 0;
    for atom in atoms {
        for event in &atom.events {
            let x = events
                .get(event_index)
                .map_or(left + event.x, |placed| placed.0);
            if let Some(chord) = &event.chord {
                let mut notes = Vec::with_capacity(chord.notes.len());
                for note in &chord.notes {
                    placed_notes.push((
                        note.id,
                        PlacedNote {
                            x,
                            line: note.line,
                            head: note.head,
                        },
                    ));
                    notes.push((note.id.note, note.line, note.head));
                }
                placed_events.push(PlacedEvent {
                    measure: atom.ordinal,
                    segment: event.segment,
                    voice: event.voice,
                    x,
                    notes,
                });
            }
            event_index += 1;
        }
    }
    for curve in &curves {
        place_curve(
            out,
            curve,
            first_measure,
            last_measure,
            left,
            right,
            staff_y,
            part,
            &placed_notes,
            &placed_events,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn place_curve(
    out: &mut DisplayList,
    curve: &Curve,
    first_measure: usize,
    last_measure: usize,
    left: i32,
    right: i32,
    staff_y: i32,
    part: usize,
    placed_notes: &[(NoteIdentity, PlacedNote)],
    placed_events: &[PlacedEvent],
) {
    let inside = |measure: usize| measure >= first_measure && measure <= last_measure;
    let start_inside = inside(curve.start.measure);
    let end_inside = inside(curve.end.measure);
    if !start_inside && !end_inside && curve.kind == CurveKind::Tie {
        return;
    }
    let edge = |measure: usize| {
        if measure < first_measure {
            left
        } else {
            right
        }
    };
    let mut start = resolve(
        curve.start,
        start_inside,
        edge(curve.start.measure),
        curve.up,
        placed_notes,
        placed_events,
    );
    let mut end = resolve(
        curve.end,
        end_inside,
        edge(curve.end.measure),
        curve.up,
        placed_notes,
        placed_events,
    );
    // A clipped end borrows the height of the drawn one, so a half tie stays
    // level with its note; a curve clipped on both sides uses the middle line.
    if !start.inside && end.inside {
        start.line = end.line;
    } else if start.inside && !end.inside {
        end.line = start.line;
    }
    // Slur ends sit on the noteheads themselves, on the curve's side; a tie
    // stays level with the head centres.
    let head_offset = match curve.kind {
        CurveKind::Tie => 0,
        CurveKind::Slur if curve.up => -HALF_SP,
        CurveKind::Slur => HALF_SP,
    };
    let start_y = staff_y + start.line * HALF_SP + head_offset;
    let end_y = staff_y + end.line * HALF_SP + head_offset;
    let start_x = if start.inside {
        start.x + head_right(start.head)
    } else {
        start.x
    };
    let end_x = if end.inside {
        end.x + head_left(end.head)
    } else {
        end.x
    };
    if end_x - start_x < SP / 4 {
        return;
    }
    let mut extra = 0;
    let mut outline = shape(
        curve.kind,
        (start_x, start_y),
        (end_x, end_y),
        curve.up,
        extra,
    );
    // Simple collision pass (`SlurTieLayout::avoidCollisions`,
    // `slurtielayout.cpp:2883`): raise the slur above the notes it crosses,
    // one shoulder step at a time instead of a full shape optimisation.
    if curve.kind == CurveKind::Slur {
        for _ in 0..3 {
            let raise = slur_clearance(&outline, curve.up, placed_notes, start_x, end_x, staff_y);
            if raise <= 0 {
                break;
            }
            extra += raise;
            outline = shape(
                curve.kind,
                (start_x, start_y),
                (end_x, end_y),
                curve.up,
                extra,
            );
        }
    }
    out.set_measure(curve.start.measure.clamp(first_measure, last_measure), part);
    out.set_note(None);
    out.push(DisplayItem::curve(
        match curve.kind {
            CurveKind::Tie => ItemKind::Tie,
            CurveKind::Slur => ItemKind::Slur,
        },
        outline,
    ));
}

/// How much the slur shoulder must rise to clear the notes under it.
fn slur_clearance(
    path: &CurvePath,
    up: bool,
    notes: &[(NoteIdentity, PlacedNote)],
    start_x: i32,
    end_x: i32,
    staff_y: i32,
) -> i32 {
    let midpoint = |a: (i32, i32), b: (i32, i32)| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    // Central cubic controls: the mean of the two thickened edges.
    let c1 = midpoint(path.c1, path.back1);
    let c2 = midpoint(path.c2, path.back2);
    let mut raise = 0;
    for (_, note) in notes {
        if note.x <= start_x + SP / 2 || note.x >= end_x - SP / 2 {
            continue;
        }
        let Some(y) = cubic_y_at(path.start, c1, c2, path.end, note.x) else {
            continue;
        };
        let line_y = staff_y + note.line * HALF_SP;
        let margin = SP / 2;
        let needed = if up {
            y - (line_y - HALF_SP - margin)
        } else {
            (line_y + HALF_SP + margin) - y
        };
        raise = raise.max(needed);
    }
    raise.max(0)
}

/// y of a cubic at the parameter whose x is closest to `target`.
fn cubic_y_at(
    p0: (i32, i32),
    p1: (i32, i32),
    p2: (i32, i32),
    p3: (i32, i32),
    target: i32,
) -> Option<i32> {
    let point = |t: i32| {
        let t = i64::from(t);
        let mt = 1024 - t;
        let a = mt * mt * mt;
        let b = 3 * mt * mt * t;
        let c = 3 * mt * t * t;
        let d = t * t * t;
        let denominator = 1024i64 * 1024 * 1024;
        let axis = |p0: i32, p1: i32, p2: i32, p3: i32| {
            ((a * i64::from(p0) + b * i64::from(p1) + c * i64::from(p2) + d * i64::from(p3))
                / denominator) as i32
        };
        (axis(p0.0, p1.0, p2.0, p3.0), axis(p0.1, p1.1, p2.1, p3.1))
    };
    let mut best: Option<(i32, i32)> = None;
    for step in 1..32 {
        let sample = point(step * 1024 / 32);
        let distance = (sample.0 - target).abs();
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, sample.1));
        }
    }
    best.filter(|(distance, _)| *distance < SP).map(|(_, y)| y)
}

fn resolve(
    end: CurveEnd,
    inside: bool,
    edge: i32,
    up: bool,
    placed_notes: &[(NoteIdentity, PlacedNote)],
    placed_events: &[PlacedEvent],
) -> Anchor {
    if inside {
        if let Some(identity) = end.note {
            if let Some((_, note)) = placed_notes.iter().find(|(id, _)| *id == identity) {
                return Anchor {
                    x: note.x,
                    line: note.line,
                    head: note.head,
                    inside: true,
                };
            }
        }
        if let Some(event) = find_event(placed_events, end) {
            let note = event
                .notes
                .iter()
                .min_by_key(|(_, line, _)| if up { *line } else { -*line });
            if let Some(&(_, line, head)) = note {
                return Anchor {
                    x: event.x,
                    line,
                    head,
                    inside: true,
                };
            }
        }
    }
    Anchor {
        x: edge,
        line: 4,
        head: "noteheadBlack",
        inside: false,
    }
}

fn find_event(events: &[PlacedEvent], end: CurveEnd) -> Option<&PlacedEvent> {
    events
        .iter()
        .filter(|event| event.measure == end.measure && event.voice == u32::from(end.voice))
        .min_by_key(|event| (i32::from(event.segment) - i32::from(end.segment)).abs())
}

/// Right edge of a notehead relative to the glyph origin.
fn head_right(head: &str) -> i32 {
    scoretk_smufl::glyph(head).map_or(SP, |glyph| scoretk_smufl::units_to_fixed(glyph.bbox[2]))
}

/// Left edge of a notehead relative to the glyph origin.
fn head_left(head: &str) -> i32 {
    scoretk_smufl::glyph(head).map_or(0, |glyph| scoretk_smufl::units_to_fixed(glyph.bbox[0]))
}

/// Filled outline of a tie between two points.
///
/// Port of `SlurTieLayout::computeBezier` (`slurtielayout.cpp:2638-2720`):
/// shoulder height grows with the length, the two cubic controls sit at 20 %
/// and 80 % of the chord, and the thickness is applied on both sides in the
/// rotated frame. The rotation is done with integer unit vectors so the crate
/// stays `no_std` without `libm`.
fn shape(kind: CurveKind, start: (i32, i32), end: (i32, i32), up: bool, extra: i32) -> CurvePath {
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length =
        isqrt((i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64) as i32;
    let length = length.max(1);
    let (ux, uy) = (dx * 1024 / length, dy * 1024 / length);
    // Downward normal of the start→end direction.
    let (nx, ny) = (-uy, ux);
    let mut shoulder = match kind {
        CurveKind::Tie => tie_shoulder(length),
        CurveKind::Slur => slur_shoulder(length),
    };
    shoulder += extra;
    if up {
        shoulder = -shoulder;
    }
    let width = shoulder_width(kind, length);
    let first = (1024 - width) / 2;
    let second = first + width;
    let along = |fraction: i32| {
        (
            start.0 + dx * fraction / 1024,
            start.1 + dy * fraction / 1024,
        )
    };
    let normal = |height: i32| (nx * height / 1024, ny * height / 1024);
    let add = |a: (i32, i32), b: (i32, i32)| (a.0 + b.0, a.1 + b.1);
    let c1 = add(along(first), normal(shoulder));
    let c2 = add(along(second), normal(shoulder));
    let thickness = mid_thickness(length);
    let offset = normal(thickness);
    let sub = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0, a.1 - b.1);
    CurvePath {
        start,
        end,
        c1: sub(c1, offset),
        c2: sub(c2, offset),
        back1: add(c1, offset),
        back2: add(c2, offset),
    }
}

/// Shoulder height of a tie, in fixed staff spaces.
///
/// `minShoulderHeight + spatium * 0.3 * sqrt(|lengthSp - 1|)`, clamped to
/// `[tieMinShoulderHeight, tieMaxShoulderHeight]` = `[0.3, 2]` sp
/// (`slurtielayout.cpp:2660-2664`, `styledef.cpp:583-584`).
fn tie_shoulder(length: i32) -> i32 {
    let difference = (length - SP).unsigned_abs();
    let growth = 3 * isqrt(u64::from(difference) * SP as u64) as i32 / 10;
    (3 * SP / 10 + growth).clamp(3 * SP / 10, 2 * SP)
}

/// Shoulder height of a slur, in fixed staff spaces.
///
/// `sqrt(slurLengthSp / 4) * spatium` (`slurtielayout.cpp:2871-2873`), i.e.
/// `sqrt(length * spatium) / 2` in fixed units. Bounded so a system-wide slur
/// stays a curve and not a huge dome.
fn slur_shoulder(length: i32) -> i32 {
    let height = isqrt(length as u64 * SP as u64) as i32 / 2;
    height.clamp(2 * SP / 5, 4 * SP)
}

/// Horizontal fraction of the chord between the two cubic controls.
///
/// Ties use 0.6 (`slurtielayout.cpp:2670`); slurs follow
/// `slurtielayout.cpp:2784-2792` from the length in staff spaces.
fn shoulder_width(kind: CurveKind, length: i32) -> i32 {
    match kind {
        CurveKind::Tie => 614,
        CurveKind::Slur => {
            if length < 2 * SP {
                614
            } else if length < 10 * SP {
                512
            } else if length < 18 * SP {
                614
            } else {
                717
            }
        }
    }
}

/// Half the maximal thickness of the outline, in fixed staff spaces.
///
/// Port of `SlurTieLayout::computeMidThickness` (`slurtielayout.cpp:3176-
/// 3204`) with the 4.7.4 style widths: normal thickness `midWidth -
/// endWidth`, tapering linearly to `0.15 sp - endWidth` below 4 sp.
fn mid_thickness(length: i32) -> i32 {
    let normal = MID_WIDTH - END_WIDTH;
    let minimum = 3 * SP / 20 - END_WIDTH;
    if length >= SHORT_TIE_LIMIT {
        return normal;
    }
    // A = 1 / (short - min), B = normal - minimum, C = short*min - min*normal
    let span = SHORT_TIE_LIMIT - MIN_TIE_LENGTH;
    let b = normal - minimum;
    let c = SHORT_TIE_LIMIT * minimum - MIN_TIE_LENGTH * normal;
    (b * length + c) / span
}

fn isqrt(value: u64) -> u64 {
    if value < 2 {
        return value;
    }
    let mut root = value;
    let mut next = root.div_ceil(2);
    while next < root {
        root = next;
        next = (root + value / root) / 2;
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atoms::{AtomKind, ChordAtom};
    use alloc::vec;

    fn chord(voice: u32, tick: i32, ticks: i32, stem_up: bool) -> Atom {
        Atom {
            voice,
            tick,
            ticks,
            chord: Some(ChordAtom {
                duration: 5,
                dots: 0,
                grace: false,
                stem_up,
                stem_len: 0,
                notes: Vec::new(),
            }),
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        }
    }

    fn measure(ordinal: usize, events: Vec<Atom>) -> MeasureAtom {
        MeasureAtom {
            ordinal,
            events,
            ..MeasureAtom::default()
        }
    }

    fn end(measure: usize, voice: u8) -> CurveEnd {
        CurveEnd {
            measure,
            segment: 0,
            voice,
            note: None,
        }
    }

    #[test]
    fn polyphonic_slur_follows_the_voice_direction() {
        // Voice 1 (track 0) and voice 3 (track 2) go above, voices 2 and 4
        // below, like LilyPond's `\voiceOne`..`\voiceFour`; the polyphony
        // gate itself is `SlurTieLayout::computeUp`
        // (`slurtielayout.cpp:2606-2623`).
        let atoms = vec![measure(
            0,
            vec![
                chord(0, 0, 480, true),
                chord(1, 0, 480, false),
                chord(2, 480, 480, true),
                chord(3, 480, 480, false),
            ],
        )];
        // The stems alone split evenly, so each assertion exercises the
        // polyphony rule rather than the majority fallback.
        assert!(slur_direction(&atoms, end(0, 0), end(0, 0)), "voice 1");
        assert!(!slur_direction(&atoms, end(0, 1), end(0, 1)), "voice 2");
        assert!(slur_direction(&atoms, end(0, 2), end(0, 2)), "voice 3");
        assert!(!slur_direction(&atoms, end(0, 3), end(0, 3)), "voice 4");
    }

    #[test]
    fn monophonic_slur_stays_on_the_notehead_side() {
        // Without polyphony, the slur sits opposite the stems it covers.
        let up = vec![measure(0, vec![chord(0, 0, 480, true)])];
        assert!(!slur_direction(&up, end(0, 0), end(0, 0)));
        let down = vec![measure(0, vec![chord(0, 0, 480, false)])];
        assert!(slur_direction(&down, end(0, 0), end(0, 0)));
    }

    #[test]
    fn alternating_voices_are_not_polyphony() {
        // `Measure::hasVoices` needs two voices sounding together; two voices
        // that merely alternate in the measure keep the stem-majority rule.
        let atoms = vec![measure(
            0,
            vec![chord(0, 0, 240, true), chord(1, 240, 240, false)],
        )];
        assert!(!slur_direction(&atoms, end(0, 0), end(0, 0)));
    }

    #[test]
    fn integer_square_root_is_exact_on_squares() {
        for value in [0u64, 1, 4, 9, 1024 * 1024, 4_194_304] {
            let root = isqrt(value);
            assert!(root * root <= value && (root + 1) * (root + 1) > value);
        }
    }
}
