// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` (`layoutArpeggio`),
// `arpeggiolayout.cpp`, the arpeggio part of `chordlayout.cpp`
// (`layoutPitched`) and `tdraw.cpp` (`draw(const Arpeggio*)`) of MuseScore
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

//! Arpeggios: their glyphs, their place before the chord and the room the
//! spacing keeps for them.
//!
//! The model carries no `<span>`, so each arpeggio covers its own chord.

use alloc::vec::Vec;

use scoretk_core::model::{ArpeggioType, StyleSettings};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed, GLYPHS};

use crate::atoms::{Atom, ChordAtom};
use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use crate::layout::staff_len;
use crate::strokes::Strokes;
use crate::style::{ACCIDENTAL_DISTANCE, HALF_SP, SP};

/// `arpeggioNoteDistance` in fixed staff spaces (`styledef.cpp:551`, 0.4 sp
/// in 4.7.4; 0.5 sp in the legacy v1-v302 styles).
pub(crate) fn note_distance(style: &StyleSettings) -> i32 {
    (style.arpeggio_note_distance_sp * SP as f64).round() as i32
}
/// `[ARPEGGIO][LEDGER_LINE]` 0.3 sp (`paddingtable.cpp:167`).
const LEDGER_DISTANCE: i32 = 307;
/// `arpeggioAccidentalDistance` 0.3 sp (`styledef.cpp:552`).
const ACCIDENTAL_GAP: i32 = 307;
/// `arpeggioAccidentalDistanceMin` 0.33 sp (`styledef.cpp:553`).
const ACCIDENTAL_GAP_MIN: i32 = 338;
/// `arpeggioLineWidth` 0.18 sp (`styledef.cpp:554`).
const LINE_WIDTH: i32 = 184;
/// `arpeggioHookLen` 0.8 sp (`styledef.cpp:555`).
const HOOK_LENGTH: i32 = 819;
/// Padding before an arpeggio: `BAR_LINE` 0.65 sp, `NOTE` 0.6 sp and the
/// table's default 0.1 sp after a rest (`paddingtable.cpp:58-133`).
pub(crate) const BAR_PADDING: i32 = 666;
pub(crate) const NOTE_PADDING: i32 = 614;
pub(crate) const REST_PADDING: i32 = 102;

const WIGGLE: &str = "wiggleArpeggiatoUp";
const ARROW: &str = "wiggleArpeggiatoUpArrow";

/// One drawn element, x from the arpeggio's left edge, y from the top line.
enum Part {
    /// A glyph of the line, turned by a quarter.
    Glyph {
        glyph: u16,
        x: i32,
        y: i32,
        sin: i32,
    },
    Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
}

struct Sign {
    /// Distance from the segment x to the left edge of the arpeggio.
    left: i32,
    parts: Vec<Part>,
}

/// The wiggle glyphs: `(width, top, bottom, parts)`, up positive.
struct Line {
    glyphs: Vec<u16>,
    /// Width of `symsBBox`, and its top and bottom above the baseline.
    width: i32,
    top: i32,
    bottom: i32,
    fill_advance: i32,
}

// Port of the `symbolLine` lambda of `TLayout::layoutArpeggio`
// (`tlayout.cpp:804-817`).
fn symbol_line(end: &str, length: i32) -> Option<Line> {
    let end = glyph_index(end)?;
    let fill = glyph_index(WIGGLE)?;
    let advance = |index: u16| units_to_fixed(GLYPHS[usize::from(index)].advance);
    let fill_advance = advance(fill).max(1);
    let rest = length - advance(end);
    // `lrint((w - w1) / w2)`.
    let count = (2 * rest + fill_advance)
        .div_euclid(2 * fill_advance)
        .max(0);
    let mut glyphs: Vec<u16> = (0..count).map(|_| fill).collect();
    glyphs.push(end);
    let bbox = |index: u16| GLYPHS[usize::from(index)].bbox.map(units_to_fixed);
    let x = bbox(glyphs[0])[0];
    let width = count * fill_advance + bbox(end)[2] - x;
    let top = glyphs.iter().map(|&g| bbox(g)[3]).max()?;
    let bottom = glyphs.iter().map(|&g| bbox(g)[1]).min()?;
    Some(Line {
        glyphs,
        width,
        top,
        bottom,
        fill_advance,
    })
}

fn box_of(name: &str) -> [i32; 4] {
    glyph(name).map_or([0; 4], |g| g.bbox.map(units_to_fixed))
}

/// Lays the arpeggio of a chord out: `up` is its stem direction, `lines` the
/// number of lines of its staff.
fn layout(
    chord: &ChordAtom,
    up: bool,
    kind: ArpeggioType,
    lines: i32,
    bracket_padding: i32,
    note_distance: i32,
    strokes: Strokes,
) -> Option<Sign> {
    let top_note = chord.notes.first()?;
    let bottom_note = chord.notes.last()?;
    let head = box_of(top_note.head);
    let head_height = head[3] - head[1];
    let upper = top_note.line * HALF_SP;
    // `ArpeggioLayout::computeHeight`.
    let height = (bottom_note.line - top_note.line) * HALF_SP + head_height;
    let bottom_line = (lines - 1) * 2;
    // `ArpeggioLayout::calcTop`: a top note on a space reaches higher.
    let top = if kind == ArpeggioType::Bracket {
        -LINE_WIDTH / 2
    } else if top_note.line <= 0 || top_note.line % 2 == 0 || top_note.line >= bottom_line {
        0
    } else if bottom_note.line % 2 == 1 && bottom_note.line < bottom_line {
        -2 * SP / 5
    } else {
        -SP / 4
    };
    let pos_y = upper - head_height / 2;

    let mut parts = Vec::new();
    let width;
    // `ArpeggioLayout::insetTop`/`insetBottom`, without the arrow.
    let mut inset_top = upper - head_height / 2;
    let mut inset_bottom = bottom_note.line * HALF_SP + head_height / 2;
    let inset;
    match kind {
        ArpeggioType::Bracket => {
            width = HOOK_LENGTH;
            inset = width - LINE_WIDTH / 2;
            // `calcBottom` and `TDraw::draw` (`tdraw.cpp:536-546`).
            let y1 = pos_y + top;
            let y2 = y1 + height + LINE_WIDTH;
            let half = LINE_WIDTH / 2;
            parts.push(Part::Rect {
                x: -half,
                y: y1 - half,
                w: LINE_WIDTH,
                h: y2 - y1 + LINE_WIDTH,
            });
            for y in [y1, y2] {
                parts.push(Part::Rect {
                    x: 0,
                    y: y - half,
                    w: width,
                    h: LINE_WIDTH,
                });
            }
        }
        ArpeggioType::Normal | ArpeggioType::Up | ArpeggioType::Down => {
            let down = kind == ArpeggioType::Down;
            let end = if kind == ArpeggioType::Normal {
                WIGGLE
            } else {
                ARROW
            };
            // `calcBottom`: `bottom - top` is the length of the line.
            let line = symbol_line(end, height - top)?;
            width = line.top - line.bottom;
            let wiggle = box_of(WIGGLE);
            inset = if kind == ArpeggioType::Normal {
                0
            } else {
                (width - (wiggle[3] - wiggle[1])) / 2
            };
            let arrow = box_of(ARROW);
            if kind == ArpeggioType::Up {
                inset_top += arrow[2] - arrow[0];
            } else if down {
                inset_bottom -= arrow[2] - arrow[0];
            }
            // `tdraw.cpp:518-531`: the line advances upwards, turned by
            // -90 degrees, or downwards, by +90 degrees.
            for (index, &symbol) in line.glyphs.iter().enumerate() {
                let along = index as i32 * line.fill_advance;
                let (x, y, sin) = if down {
                    (-line.bottom, pos_y + top + along, 1024)
                } else {
                    (line.top, pos_y + top + line.width - along, -1024)
                };
                parts.push(Part::Glyph {
                    glyph: symbol,
                    x,
                    y,
                    sin,
                });
            }
        }
    }

    // `ChordLayout::layoutPitched`: the gap to the heads, ledger lines or
    // accidentals of the chord.
    let mut reach = 0;
    let mut leftmost = (0, top_note.line);
    let mut accidentals: Vec<(i32, i32, i32)> = Vec::new();
    let shifts = crate::seconds::head_shifts(&chord.notes, up, 1024, strokes);
    for (note, head_x) in chord.notes.iter().zip(shifts) {
        reach = reach.max(-head_x);
        if head_x < leftmost.0 {
            leftmost = (head_x, note.line);
        }
        if let Some(name) = note.accidental {
            let layout =
                crate::accidental_glyph::layout(name, note.accidental_bracket, bracket_padding);
            let bbox = layout.bbox;
            let left = note.accidental_x.map_or_else(
                || head_x - (bbox.right - bbox.left) - ACCIDENTAL_DISTANCE + bbox.left.min(0),
                |origin| origin + bbox.left,
            );
            let y = note.line * HALF_SP;
            accidentals.push((left, y + bbox.top, y + bbox.bottom));
        }
    }
    let ledger = |line: i32| line > lines * 2 - 1 || line < -1;
    let on_ledger = if leftmost.0 == 0 {
        ledger(bottom_note.line) || ledger(top_note.line)
    } else {
        ledger(leftmost.1)
    };
    let mut gap = if on_ledger {
        LEDGER_DISTANCE + strokes.ledger_extension
    } else {
        note_distance
    };
    // `ArpeggioLayout::insetDistance`, from the furthest accidental.
    if let Some(&(left, accidental_top, accidental_bottom)) = accidentals.iter().min_by_key(|a| a.0)
    {
        reach = reach.max(-left + ACCIDENTAL_DISTANCE);
        let collides = (matches!(kind, ArpeggioType::Up | ArpeggioType::Bracket)
            && accidental_top <= inset_top)
            || (matches!(kind, ArpeggioType::Down | ArpeggioType::Bracket)
                && accidental_bottom >= inset_bottom);
        let inset = if collides {
            ACCIDENTAL_GAP - ACCIDENTAL_GAP_MIN
        } else {
            inset
        };
        gap = ACCIDENTAL_GAP - ACCIDENTAL_DISTANCE - inset;
    }

    Some(Sign {
        left: reach + width + gap,
        parts,
    })
}

/// How far left of the segment x the arpeggio of an event reaches.
pub(crate) fn extent(
    event: &Atom,
    bracket_padding: i32,
    note_distance: i32,
    strokes: Strokes,
) -> Option<i32> {
    let chord = event.chord.as_ref()?;
    layout(
        chord,
        chord.stem_up,
        event.arpeggio?,
        5,
        bracket_padding,
        note_distance,
        strokes,
    )
    .map(|sign| sign.left)
}

/// Draws the arpeggios of one staff of a system.
#[allow(clippy::too_many_arguments)] // page-local helper, same fields as layout
pub(crate) fn place_system(
    out: &mut DisplayList,
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    y: i32,
    lines: i32,
    mag: i32,
    part: usize,
    bracket_padding: i32,
    note_distance: i32,
    strokes: Strokes,
) {
    for (index, &(x, event)) in events.iter().enumerate() {
        let (Some(kind), Some(chord)) = (event.arpeggio, event.chord.as_ref()) else {
            continue;
        };
        let up = stems
            .get(index)
            .copied()
            .flatten()
            .map_or(chord.stem_up, |(up, _)| up);
        let Some(sign) = layout(
            chord,
            up,
            kind,
            lines,
            bracket_padding,
            note_distance,
            strokes,
        ) else {
            continue;
        };
        out.set_measure(event.measure, part);
        out.set_note(Some(event.id));
        let left = x - staff_len(sign.left, mag);
        let top = y + event.dy;
        for piece in sign.parts {
            match piece {
                Part::Glyph { glyph, x, y, sin } => out.push(DisplayItem {
                    geometry: Geometry::Rotated {
                        glyph,
                        x: left + staff_len(x, mag),
                        y: top + y,
                        mag: 1024,
                        cos: 0,
                        sin,
                    },
                    ..DisplayItem::glyph(ItemKind::Arpeggio, glyph, 0, 0)
                }),
                Part::Rect { x, y, w, h } => out.push(DisplayItem::rect(
                    ItemKind::Arpeggio,
                    left + staff_len(x, mag),
                    top + y,
                    w,
                    h,
                )),
            }
        }
        out.set_note(None);
    }
}
