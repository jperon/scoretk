// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` (`layoutGlissando`,
// `layoutLine`, `layoutNoteAnchoredLine`) and `tdraw.cpp`
// (`draw(const GlissandoSegment*)`) of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust)
// in 2026.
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

//! Glissandos, straight or wavy, with their text.
//!
//! The line joins the middles of two note heads and is then cut back to
//! clear their chords. One broken by a system break shares its rise between
//! the two segments, so it is drawn once every system of the page is laid
//! out. The model has no note index: the line joins the first note of each chord.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{GlissandoType, LineStyle, Score, SpannerNotation, SpannerType, Tick};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::{Atom, MeasureAtom};
use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::hairpins::start_anchor;
use crate::identity::NoteIdentity;
use crate::layout::{staff_len, text_descent, text_ink_bounds, text_run_width};
use crate::style::SP;

/// `glissandoLineWidth` (0.15 sp, `styledef.cpp:1502`).
const LINE_WIDTH: i32 = SP * 15 / 100;
/// `lineNoteDist` (`layoutNoteAnchoredLine`): 0.25 sp.
const NOTE_DISTANCE: i32 = SP / 4;
/// `ledgerLineWidth` (0.16 sp) as `layoutNoteAnchoredLine` reads it, rounded
/// down to whole units of an `int`.
const LEDGER_WIDTH: i32 = SP * 16 / 100;
/// `glissandoDashLineLen` and `glissandoDashGapLen` (`styledef.cpp:1508-1509`),
/// in line widths.
const DASH: i32 = 5;
const GAP: i32 = 5;
/// `glissandoText` (`styledef.cpp:1503`).
const DEFAULT_TEXT: &str = "gliss.";
/// `glissandoFontSize` (`styledef.cpp:1488`), in points.
pub(crate) const FONT_SIZE: f64 = 8.0;
/// MuseScore draws `wiggleGlissando`, which Leland lacks: it falls back to
/// another font, not shipped here. Leland's trill wiggle stands in for it.
const WIGGLE: &str = "wiggleTrill";

/// One end of a glissando: the chord of a voice at a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub measure: usize,
    pub segment: u16,
    pub voice: u32,
}

/// One glissando, stored in the measures of its two notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlissandoAtom {
    /// Unique within one staff.
    pub id: u32,
    pub start: End,
    pub end: End,
    pub kind: GlissandoType,
    /// `None` when the text is hidden.
    pub text: Option<String>,
}

/// Stores the visible glissandos of one staff in their measures. One ending
/// on another staff is left out (`crate::omitted`).
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let end = |tick: Tick, voice: u8| {
        let anchor = start_anchor(score, tick)?;
        Some(End {
            measure: anchor.measure,
            segment: anchor.segment?,
            voice: u32::from(voice),
        })
    };
    let mut id = 0;
    for spanner in &score.spanners {
        if spanner.kind != SpannerType::Glissando
            || !spanner.visible
            || spanner.start.track.staff().index() != staff
            || spanner.end.track.staff().index() != staff
            || crate::measure_repeat::spanner_is_copied(score, spanner)
        {
            continue;
        }
        let notation = match &spanner.notation {
            Some(SpannerNotation::Glissando(glissando)) => Some(glissando),
            _ => None,
        };
        if notation.is_some_and(|glissando| !glissando.visible) {
            continue;
        }
        let (Some(start), Some(end)) = (
            end(spanner.start.tick, spanner.start.track.voice()),
            end(spanner.end.tick, spanner.end.track.voice()),
        ) else {
            continue;
        };
        // A file only writes a text other than the style's.
        let text = notation
            .filter(|glissando| glissando.show_text)
            .map(|glissando| {
                if glissando.text.is_empty() {
                    String::from(DEFAULT_TEXT)
                } else {
                    glissando.text.clone()
                }
            });
        let glissando = GlissandoAtom {
            id,
            start,
            end,
            kind: notation.map_or(GlissandoType::Straight(LineStyle::Solid), |g| g.kind),
            text,
        };
        id += 1;
        for atom in atoms.iter_mut() {
            if atom.ordinal == start.measure || atom.ordinal == end.measure {
                atom.glissandos.push(glissando.clone());
            }
        }
    }
}

/// A note a line ends on, as drawn.
#[derive(Clone, Copy, Debug)]
struct Head {
    /// Left side of the head and its width.
    x: i32,
    width: i32,
    /// Centre of the head, from the top line of the staff.
    y: i32,
    pitch: u8,
    line: i32,
    /// How far the chord reaches on the side the line leaves it.
    edge: i32,
    measure: usize,
    note: NoteIdentity,
}

/// The part of a glissando found on one system.
#[derive(Clone, Debug)]
pub(crate) struct Half {
    staff: usize,
    part: usize,
    system: usize,
    glissando: GlissandoAtom,
    start: Option<Head>,
    end: Option<Head>,
    /// Top line of the staff.
    y: i32,
    mag: i32,
    /// `endingXForOpenEndedLines` and `firstNoteRestSegmentX`.
    open_end: i32,
    continuation: i32,
}

/// Where the glissandos of one staff of a system are measured, once its
/// items are placed and scaled.
pub(crate) struct StaffLines<'a> {
    pub atoms: &'a [MeasureAtom],
    pub events: &'a [(i32, &'a Atom)],
    /// Items of the staff.
    pub items: core::ops::Range<usize>,
    pub staff: usize,
    pub part: usize,
    pub system: usize,
    pub y: i32,
    pub mag: i32,
    pub open_end: i32,
    pub continuation: i32,
}

/// Records the glissando ends of one staff of a system.
pub(crate) fn collect(out: &DisplayList, staff: &StaffLines<'_>, halves: &mut Vec<Half>) {
    let mut found: Vec<&GlissandoAtom> = Vec::new();
    for atom in staff.atoms {
        for glissando in &atom.glissandos {
            if !found.iter().any(|known| known.id == glissando.id) {
                found.push(glissando);
            }
        }
    }
    for glissando in found {
        let pitches = |at: End| {
            event(staff, at)
                .and_then(|event| event.chord.as_ref())
                .and_then(|chord| chord.notes.first())
                .map(|note| (note.spelling.1, note.line))
        };
        let (start_pitch, end_pitch) = (pitches(glissando.start), pitches(glissando.end));
        // `upDown`, unknown when the other note is on another system.
        let rise = |from: u8, to: u8| i32::from(to > from) - i32::from(to < from);
        let other = |at: End| {
            staff_pitch(staff.atoms, at).or_else(|| {
                halves
                    .iter()
                    .find(|half| half.staff == staff.staff && half.glissando.id == glissando.id)
                    .and_then(|half| half.start.map(|head| head.pitch))
            })
        };
        let up_down = match (start_pitch, end_pitch) {
            (Some(from), Some(to)) => rise(from.0, to.0),
            (None, Some(to)) => other(glissando.start).map_or(0, |from| rise(from, to.0)),
            _ => 0,
        };
        let start = head(out, staff, glissando.start, |shape, top, bottom| {
            shape
                .iter()
                .filter(|b| b.3 > top && b.1 < bottom)
                .map(|b| b.2)
                .max()
        });
        let end = head(out, staff, glissando.end, |shape, top, bottom| {
            // Only the half of the head the line comes to.
            let middle = (top + bottom) / 2;
            let ledger = staff_len(LEDGER_WIDTH, staff.mag);
            let (top, bottom) = match up_down {
                1 => (middle - ledger, bottom),
                -1 => (top, middle + ledger),
                _ => (top, bottom),
            };
            shape
                .iter()
                .filter(|b| b.3 > top && b.1 < bottom)
                .map(|b| b.0)
                .min()
        });
        if start.is_some() || end.is_some() {
            halves.push(Half {
                staff: staff.staff,
                part: staff.part,
                system: staff.system,
                glissando: glissando.clone(),
                start,
                end,
                y: staff.y,
                mag: staff.mag,
                open_end: staff.open_end,
                continuation: staff.continuation,
            });
        }
    }
}

fn event<'a>(staff: &StaffLines<'a>, at: End) -> Option<&'a Atom> {
    let mut events = staff.events.iter();
    for atom in staff.atoms {
        for _ in &atom.events {
            let &(_, event) = events.next()?;
            // Header events share the first segment.
            if atom.ordinal == at.measure
                && event.segment == at.segment
                && event.voice == at.voice
                && event.chord.is_some()
            {
                return Some(event);
            }
        }
    }
    None
}

fn staff_pitch(atoms: &[MeasureAtom], at: End) -> Option<u8> {
    atoms
        .iter()
        .filter(|atom| atom.ordinal == at.measure)
        .flat_map(|atom| &atom.events)
        .filter(|event| event.segment == at.segment && event.voice == at.voice)
        .find_map(|event| event.chord.as_ref())?
        .notes
        .first()
        .map(|note| note.spelling.1)
}

/// The first note of the chord at `at` and the edge of its chord's shape that
/// `edge` picks among the boxes crossing the height of the head.
fn head(
    out: &DisplayList,
    staff: &StaffLines<'_>,
    at: End,
    edge: impl Fn(&[(i32, i32, i32, i32)], i32, i32) -> Option<i32>,
) -> Option<Head> {
    let event = event(staff, at)?;
    let note = event.chord.as_ref()?.notes.first()?;
    let items = &out.items[staff.items.clone()];
    let chord = |item: &DisplayItem| {
        item.source.measure_ordinal() == Some(at.measure) && item.source.same_chord(&note.id)
    };
    let bbox = items
        .iter()
        .find(|item| {
            item.kind == ItemKind::Notehead && chord(item) && item.source.is_note(&note.id)
        })?
        .bbox(out)?;
    let shape: Vec<_> = items
        .iter()
        .filter(|item| {
            matches!(
                item.kind,
                ItemKind::Notehead
                    | ItemKind::Stem
                    | ItemKind::Flag
                    | ItemKind::Dot
                    | ItemKind::LedgerLine
                    | ItemKind::Accidental
                    | ItemKind::Arpeggio
                    | ItemKind::TremoloSingleChord
                    | ItemKind::Articulation
                    | ItemKind::Ornament
            ) && chord(item)
        })
        .filter_map(|item| item.bbox(out))
        .collect();
    Some(Head {
        x: bbox.0,
        width: bbox.2 - bbox.0,
        y: (bbox.1 + bbox.3) / 2 - staff.y,
        pitch: note.spelling.1,
        line: note.line,
        edge: edge(&shape, bbox.1, bbox.3)?,
        measure: at.measure,
        note: note.id,
    })
}

/// A segment on its system: from `(x, y)` over `(w, h)`, `y` from the top
/// line of the staff.
#[derive(Clone, Copy)]
struct Segment {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// Draws every glissando of the page whose two notes are on it. Returns
/// nothing for one going on to another page.
pub(crate) fn place(out: &mut DisplayList, halves: &[Half], em: i32) {
    for first in halves {
        let Some(start) = first.start else {
            continue;
        };
        let Some(last) = halves.iter().find(|half| {
            half.end.is_some()
                && half.staff == first.staff
                && half.glissando.id == first.glissando.id
        }) else {
            continue;
        };
        let Some(end) = last.end else {
            continue;
        };
        for (half, segment) in segments(halves, first, start, last, end) {
            out.set_system(half.system);
            out.set_staff(half.system, half.staff, half.part);
            out.set_measure(start.measure, half.part);
            out.set_note(Some(start.note));
            draw(out, half, segment, em);
        }
        out.set_note(None);
    }
}

/// `TLayout::layoutLine` then `layoutNoteAnchoredLine`.
fn segments<'a>(
    halves: &'a [Half],
    first: &'a Half,
    start: Head,
    last: &'a Half,
    end: Head,
) -> Vec<(&'a Half, Segment)> {
    let up_down = i32::from(end.pitch > start.pitch) - i32::from(end.pitch < start.pitch);
    // Notes on the same line slant the line by a quarter space.
    let slant = if start.line == end.line {
        up_down * staff_len(SP / 4, first.mag)
    } else {
        0
    };
    let from = (start.x + start.width / 2, start.y + slant);
    let to = (end.x + end.width / 2, end.y - slant);
    let mut segments = Vec::new();
    if first.system == last.system {
        segments.push((
            first,
            Segment {
                x: from.0,
                y: from.1,
                w: to.0 - from.0,
                h: to.1 - from.1,
            },
        ));
    } else {
        let mut middle: Vec<&Half> = Vec::new();
        // Only the systems holding a note are recorded: a glissando never
        // crosses a system without one.
        middle.extend(
            halves
                .iter()
                .filter(|half| half.staff == first.staff && half.glissando.id == first.glissando.id)
                .filter(|half| half.system > first.system && half.system < last.system),
        );
        let mut widths = Vec::from([first.open_end - from.0]);
        widths.extend(middle.iter().map(|half| half.open_end - half.continuation));
        widths.push((to.0 - last.continuation).max(0));
        let total: i32 = widths.iter().sum();
        let rise = to.1 - from.1;
        let height =
            |x: i32| from.1 + (i64::from(rise) * i64::from(x) / i64::from(total.max(1))) as i32;
        let mut covered = 0;
        let systems = core::iter::once(first)
            .chain(middle.iter().copied())
            .chain(core::iter::once(last));
        for (half, &width) in systems.zip(&widths) {
            let x = if half.system == first.system {
                from.0
            } else if half.system == last.system {
                to.0 - width
            } else {
                half.continuation
            };
            let y = height(covered);
            covered += width;
            segments.push((
                half,
                Segment {
                    x,
                    y,
                    w: width,
                    h: height(covered) - y,
                },
            ));
        }
    }
    let distance = staff_len(NOTE_DISTANCE, first.mag);
    let along = |offset: i32, s: &Segment| {
        (i64::from(s.h) * i64::from(offset) / i64::from(s.w.max(1))) as i32
    };
    if let Some((_, s)) = segments.first_mut() {
        let cut = start.edge + distance - s.x;
        let drop = along(cut, s);
        (s.x, s.y, s.w, s.h) = (s.x + cut, s.y + drop, s.w - cut, s.h - drop);
    }
    if let Some((_, s)) = segments.last_mut() {
        let cut = end.edge - distance - to.0;
        let drop = along(cut, s);
        (s.w, s.h) = (s.w + cut, s.h + drop);
    }
    segments
}

/// `TDraw::draw(const GlissandoSegment*)`.
fn draw(out: &mut DisplayList, half: &Half, segment: Segment, em: i32) {
    let Segment { x, y, w, h } = segment;
    if w <= 0 {
        return;
    }
    let y = y + half.y;
    let square = |value: i32| i64::from(value).pow(2) as u64;
    let length = crate::curves::isqrt(square(w) + square(h)) as i32;
    let cos = (i64::from(w) * 1024 / i64::from(length)) as i32;
    let sin = (i64::from(h) * 1024 / i64::from(length)) as i32;
    // A point `along` the line and `below` it.
    let at = |along: i32, below: i32| {
        let (dx, dy) = crate::display::rotate((along, below), cos, sin);
        (x + dx, y + dy)
    };
    let width = staff_len(LINE_WIDTH, half.mag);
    match half.glissando.kind {
        GlissandoType::Straight(style) => {
            for (from, to) in strokes(style, length, width) {
                let (x1, y1) = at(from, 0);
                let (x2, y2) = at(to, 0);
                // The ends of a beam are upright: its height is that of the
                // slanted line.
                let thickness = (i64::from(width) * i64::from(length) / i64::from(w)) as i32;
                out.push(DisplayItem::beam(
                    ItemKind::GlissandoSegment,
                    x1,
                    y1 - thickness / 2,
                    x2,
                    y2 - thickness / 2,
                    thickness,
                ));
            }
        }
        GlissandoType::Wavy => {
            let (Some(index), Some(wiggle)) = (glyph_index(WIGGLE), glyph(WIGGLE)) else {
                return;
            };
            let [_, bottom, _, top] = wiggle.bbox.map(units_to_fixed);
            let advance = staff_len(units_to_fixed(wiggle.advance), half.mag);
            let count = length / advance.max(1);
            let lead = (length - count * advance) / 2;
            let drop = staff_len((top + bottom) / 2, half.mag);
            for i in 0..count {
                let (gx, gy) = at(lead + i * advance, drop);
                out.push(DisplayItem {
                    geometry: Geometry::Rotated {
                        glyph: index,
                        x: gx,
                        y: gy,
                        mag: half.mag,
                        cos,
                        sin,
                    },
                    ..DisplayItem::glyph(ItemKind::GlissandoSegment, index, 0, 0)
                });
            }
        }
    }
    let Some(text) = &half.glissando.text else {
        return;
    };
    let em = staff_len(em, half.mag);
    let (left, right) = text_ink_bounds(text, em, false, true);
    // Skipped when longer than the line.
    if right - left >= length {
        return;
    }
    let descender = text_descent(text, em, true);
    let raise = match half.glissando.kind {
        GlissandoType::Wavy => SP * 4 / 10,
        GlissandoType::Straight(_) => SP / 10,
    };
    let baseline = -(descender + staff_len(raise, half.mag));
    let mut pen = (length - (right - left)) / 2;
    let mut first = true;
    for codepoint in text.chars().filter_map(|c| u16::try_from(c).ok()) {
        // The glyphs stay upright, on a slanted baseline.
        let (tx, ty) = at(pen, baseline);
        let mut item = DisplayItem::text_styled(
            ItemKind::GlissandoSegment,
            codepoint,
            tx,
            ty,
            em,
            false,
            true,
        );
        if first {
            item.text_fragment_start = true;
            first = false;
        }
        out.push(item);
        pen += text_run_width(text_of(codepoint).as_str(), em, false, true);
    }
}

fn text_of(codepoint: u16) -> String {
    char::from_u32(u32::from(codepoint)).into_iter().collect()
}

/// The dashes of a line, as distances along it.
fn strokes(style: LineStyle, length: i32, width: i32) -> Vec<(i32, i32)> {
    let width = width.max(1);
    // `setDashAndGapLen`: dots are dashes of 0.01 with round caps.
    let (dash, gap, cap) = match style {
        LineStyle::Solid => return Vec::from([(0, length)]),
        LineStyle::Dashed => (DASH * width, GAP * width, 0),
        LineStyle::Dotted => (width / 100, width * 199 / 100, width / 2),
    };
    // `distributedDashPattern`.
    let pairs = (length / (dash + gap)).max(1);
    let gap = (length - dash * (pairs + 1)) / pairs;
    (0..=pairs)
        .map(|i| i * (dash + gap))
        .map(|from| ((from - cap).max(0), (from + dash + cap).min(length)))
        .collect()
}
