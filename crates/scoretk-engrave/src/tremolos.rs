// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tremololayout.cpp`, the tremolo part
// of `stemlayout.cpp` (`calcMinStemLength`), `dom/tremolosinglechord.cpp`
// (`basePath`) and `tdraw.cpp` (the two tremolo `draw`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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
//! Tremolos: the bars through the stem of one chord, the stem length they ask
//! for, and the strokes between two chords, which are laid out as beams
//! (`plan_beams`).
//!
//! The model carries no visibility for a tremolo, so all are drawn.

use scoretk_core::model::{Tremolo, TremoloKind};
use scoretk_smufl::{anchor, glyph, glyph_index, units_to_fixed};

use crate::atoms::{flag_name, has_stem, Atom};
use crate::curves::isqrt;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{staff_len, BEAM_DIST};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// Half of `tremoloWidth` 1.2 sp (`styledef.cpp:699`).
const HALF_WIDTH: i32 = 614;
/// `tremoloLineWidth` 0.5 sp and `tremoloDistance` 0.8 sp
/// (`styledef.cpp:700-701`).
const LINE_WIDTH: i32 = 512;
const DISTANCE: i32 = 819;
/// `tremoloNoteSidePadding` 1.25 sp and `tremoloOutSidePadding` 0.5 sp
/// (`styledef.cpp:704-705`).
const NOTE_SIDE: i32 = 1280;
const OUT_SIDE: i32 = 512;

/// The tremolo of an atom: the sign and whether it joins two chords.
pub(crate) type Sign = Option<(Tremolo, bool)>;

fn single(sign: Sign) -> Option<Tremolo> {
    sign.and_then(|(tremolo, two_chord)| (!two_chord).then_some(tremolo))
}

fn buzz(tremolo: Tremolo) -> bool {
    tremolo.kind == TremoloKind::Unmeasured
}

/// Bars of a single-chord tremolo (`TremoloSingleChord::setTremoloType`,
/// `dom/tremolosinglechord.cpp`: one for `r8`, at most four).
fn bars(tremolo: Tremolo) -> i32 {
    if buzz(tremolo) {
        1
    } else {
        i32::from(tremolo.count.clamp(1, 4))
    }
}

/// `TremoloSingleChord::minHeight`.
fn min_height(bars: i32) -> i32 {
    (bars - 1) * DISTANCE + LINE_WIDTH
}

/// Strokes of a two-chord tremolo (`TremoloTwoChord::lines`).
pub(crate) fn strokes(sign: Sign) -> u8 {
    sign.map_or(0, |(tremolo, two_chord)| {
        if two_chord {
            tremolo.count.clamp(1, 4)
        } else {
            0
        }
    })
}

/// The tremolo part of `StemLayout::calcMinStemLength`
/// (`stemlayout.cpp:418-456`), in quarter spaces. `line` is the line of the
/// note on the stem-tip side.
fn min_stem(tremolo: Tremolo, up: bool, line: i32, duration: u8, beams: u8, beamed: bool) -> i32 {
    // `ceil(minHeight * 4)`, from tenths of a space; doubled for a buzz roll.
    let tenths = (bars(tremolo) - 1) * 8 + 5;
    let mut length = (tenths * 4 + 9) / 10 * if buzz(tremolo) { 2 } else { 1 };
    let line_qs = line * 2;
    let outside = if !up && line_qs < -2 {
        -line_qs
    } else if up && line_qs > 20 {
        line_qs - 16
    } else {
        0
    };
    length += 2 + outside.max(5);
    if beams > 0 && !beamed {
        if let Some(flag) = flag_name(duration, up).and_then(glyph) {
            let name = if up { "stemUpNW" } else { "stemDownSW" };
            let smufl = anchor(flag, name).map_or(0, |(_, y)| units_to_fixed(y));
            // `Hook::smuflAnchor` is y down, and counted downwards for a
            // down stem.
            let extent =
                units_to_fixed(flag.bbox[3] - flag.bbox[1]) + if up { -smufl } else { smufl };
            let hook = (extent * 4).div_euclid(SP) - 2;
            let mut cutout = if up { 5 } else { 7 };
            if beams >= 2 {
                cutout -= 2;
            }
            length += hook.min(11) - cutout;
        }
    }
    length
}

/// `StemLayout::stemOpticalAdjustment` (`stemlayout.cpp:399-412`) as
/// `calcDefaultStemLength` applies it (`:92-117`): with one or two
/// strokes, a stem that stays near the staff and would end on the middle
/// of a space between lines is a quarter space shorter.
fn optical_adjustment(lines: &[i32], up: bool, count: u8, length: i32) -> i32 {
    let tip_line = if up {
        lines.iter().min()
    } else {
        lines.iter().max()
    };
    let Some(&tip_line) = tip_line else {
        return 0;
    };
    // Quarter spaces from the top line; `minStaffOverlap` (`:185-206`).
    let (end, near) = if up {
        let end = tip_line * 2 - 14;
        (end, end > -3 && end <= 16 - 8)
    } else {
        let end = tip_line * 2 + 14;
        (end, (8..19).contains(&end))
    };
    let quarter = SP / 4;
    // Never below the minimum the length already had to honour.
    if count > 2 || !near || (end + 4).rem_euclid(4) != 2 || length < 14 * quarter {
        0
    } else {
        quarter
    }
}

/// [`crate::atoms::stem_length`] of a chord that may carry a tremolo. A
/// two-chord tremolo counts its strokes as beams (`StemLayout::calcBeamCount`,
/// `stemlayout.cpp:514-518`) and takes the flag away (`chord.cpp:1067-1069`).
pub(crate) fn stem_length(
    sign: Sign,
    lines: &[i32],
    heads: &[&str],
    up: bool,
    duration: u8,
    beams: u8,
    beamed: bool,
) -> i32 {
    let strokes = strokes(sign);
    if strokes > 0 {
        let count = beams + strokes;
        let length = crate::atoms::stem_length(lines, heads, up, duration, count, true);
        return length - optical_adjustment(lines, up, count, length);
    }
    let tip_line = if up {
        lines.iter().min()
    } else {
        lines.iter().max()
    };
    let minimum = match (single(sign), tip_line) {
        (Some(tremolo), Some(&line)) => min_stem(tremolo, up, line, duration, beams, beamed),
        _ => 0,
    };
    crate::atoms::stem_length_at_least(lines, heads, up, duration, beams, beamed, minimum)
}

/// How far right of the segment x the bars of an up-stem chord reach
/// (they are part of the chord shape, `chordlayout.cpp:3396-3398`).
pub(crate) fn right_extent(sign: Sign, up: bool, head_width: i32, strokes: Strokes) -> Option<i32> {
    single(sign)?;
    up.then_some(head_width - strokes.stem_width / 2 + HALF_WIDTH)
}

/// Whether the strokes of a two-chord tremolo can be drawn: chords with beams
/// of their own, or moved to another staff, are not handled.
pub(crate) fn pair_drawable(duration: u8, staff_move: i8) -> bool {
    duration <= 4 && staff_move == 0
}

/// The second chord of the two-chord tremolo starting at `first`.
pub(crate) fn pair(events: &[(i32, &Atom)], first: usize) -> Option<usize> {
    let drawable =
        |index: usize, kind: TremoloKind| {
            let event = events[index].1;
            event.chord.as_ref().is_some_and(|chord| {
                !event.grace && pair_drawable(chord.duration, event.staff_move)
            }) && matches!(event.tremolo, Some((tremolo, true)) if tremolo.kind == kind)
        };
    if !drawable(first, TremoloKind::Start) {
        return None;
    }
    let start = events[first].1;
    let second = (first + 1..events.len()).find(|&index| {
        let event = events[index].1;
        event.voice == start.voice && !event.grace && event.chord.is_some()
    })?;
    (events[second].1.measure == start.measure && drawable(second, TremoloKind::Stop))
        .then_some(second)
}

/// The x of an end of the strokes, from the chord's segment x
/// (`BeamTremoloLayout::chordBeamAnchorX`, `beamtremololayout.cpp:1293-1342`).
pub(crate) fn anchor_x(event: &Atom, up: bool, start: bool, strokes: Strokes) -> i32 {
    let Some(chord) = event.chord.as_ref() else {
        return 0;
    };
    let width = chord
        .notes
        .first()
        .and_then(|note| glyph(note.head))
        .map_or(SP, |g| units_to_fixed(g.bbox[2] - g.bbox[0]));
    let position = if up { width } else { 0 };
    match (has_stem(chord.duration), start, up) {
        (true, true, true) => position - strokes.stem_width,
        (true, false, false) => position + strokes.stem_width,
        _ => position,
    }
}

/// One stroke: its two ends on the centre line, and its vertical thickness.
pub(crate) struct Stroke {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub width: i32,
}

/// `TremoloLayout::createBeamSegments` (`tremololayout.cpp:327-398`) and the
/// thickness of `TDraw::draw(TremoloTwoChord*)`: `(x1, y1)`-`(x2, y2)` is the
/// line of the anchors. The strokes are inset from the stems.
pub(crate) fn pair_strokes(
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    up: bool,
    count: u8,
    strokes: Strokes,
) -> impl Iterator<Item = Stroke> {
    // `stemGapSp` 1 sp, down to 0.4 sp on a short tremolo.
    let short = 3 * SP / 5 - (x2 - x1 - 2 * SP);
    let gap = if short > 0 {
        (SP - short / 2).max(2 * SP / 5)
    } else {
        SP
    };
    let (dx, dy) = (i64::from(x2 - x1).max(1), i64::from(y2 - y1));
    let rise = (i64::from(gap) * dy / dx) as i32;
    // `beamWidth / cos(atan(d))`, the slope held to pi/6.
    let held = if count > 1 {
        dy.abs().min(dx * 536 / 1024)
    } else {
        dy.abs()
    };
    let square = (dx * dx + held * held) as u64;
    let width = (i64::from(strokes.beam_width) * isqrt(square) as i64 / dx) as i32;
    (0..i32::from(count)).map(move |level| {
        let offset = if up { level } else { -level } * BEAM_DIST;
        Stroke {
            x1: x1 + gap,
            y1: y1 + rise + offset,
            x2: x2 - gap,
            y2: y2 - rise + offset,
            width,
        }
    })
}

/// Draws the single-chord tremolos of one staff of a system
/// (`TremoloLayout::layoutOneNoteTremolo`, `tremololayout.cpp:116-198`).
#[allow(clippy::too_many_arguments)] // the staff's beam plan and place
pub(crate) fn place_system(
    out: &mut DisplayList,
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    beam_ends: &[Option<(bool, bool)>],
    y: i32,
    lines: i32,
    mag: i32,
    part: usize,
    strokes: Strokes,
) {
    for (index, &(x, event)) in events.iter().enumerate() {
        let (Some(tremolo), Some(chord)) = (single(event.tremolo), event.chord.as_ref()) else {
            continue;
        };
        let beam = stems.get(index).copied().flatten();
        let up = beam.map_or(chord.stem_up, |(up, _)| up);
        let (Some(top), Some(bottom)) = (chord.notes.first(), chord.notes.last()) else {
            continue;
        };
        let top_glyph = glyph(top.head);
        let head_left = top_glyph.map_or(0, |g| units_to_fixed(g.bbox[0]));
        let head_width = top_glyph.map_or(SP, |g| units_to_fixed(g.bbox[2] - g.bbox[0]));
        let count = bars(tremolo);
        let height = min_height(count);
        let beams = i32::from(event.beams);
        let beamed = beam_ends.get(index).is_some_and(Option::is_some);
        let (center, mut bar_y) = if has_stem(chord.duration) {
            let length = beam.map_or(chord.stem_len, |(_, length)| length);
            let (note, center) = if up {
                (
                    bottom,
                    -head_left + crate::layout::stem_anchor_x(top.head, true)
                        - strokes.stem_width / 2,
                )
            } else {
                (
                    top,
                    -head_left
                        + crate::layout::stem_anchor_x(bottom.head, false)
                        + strokes.stem_width / 2,
                )
            };
            let tip = note.line * HALF_SP + if up { -length } else { length };
            // Room for the flag or the beams at the stem tip.
            let taken = if beams > 0 && !beamed {
                let flag = if up { 3 * SP / 2 } else { SP };
                flag + if beams >= 2 { SP / 2 } else { 0 }
            } else if beams > 0 {
                beams * BEAM_DIST - SP / 4
            } else {
                0
            };
            let inward = OUT_SIDE + taken;
            let bar_y = if up {
                tip + inward
            } else {
                tip - inward - height
            };
            (center, bar_y)
        } else {
            // No stem: centred on the head, on the side a stem would take.
            let note = if up { top } else { bottom };
            let mirrored = crate::seconds::mirrored_heads(&chord.notes, up).contains(&true);
            let center = match (mirrored, up) {
                (false, _) => head_width / 2,
                (true, true) => head_width,
                (true, false) => 0,
            };
            // The bounding box of the sheared bars is one line taller.
            let reach = NOTE_SIDE + height + LINE_WIDTH - OUT_SIDE;
            let note_y = note.line * HALF_SP;
            let bar_y = if up {
                note_y - reach
            } else {
                note_y + reach - height
            };
            (center, bar_y)
        };
        if buzz(tremolo) && up {
            bar_y += SP / 2;
        }
        bar_y = if up {
            let reach = if buzz(tremolo) { 0 } else { height };
            bar_y.min((lines - 1) * SP - reach)
        } else {
            bar_y.max(0)
        };
        out.set_measure(event.measure, part);
        out.set_note(Some(event.id));
        let center = x + staff_len(center, mag);
        let bar_y = y + event.dy + bar_y;
        if buzz(tremolo) {
            if let Some(symbol) = glyph_index("buzzRoll") {
                out.push(DisplayItem::glyph(
                    ItemKind::TremoloSingleChord,
                    symbol,
                    center,
                    bar_y,
                ));
            }
        } else {
            // `basePath`: rectangles sheared so their right end is half a
            // line higher than their middle.
            let half = staff_len(HALF_WIDTH, mag);
            for bar in 0..count {
                let top = bar_y + bar * DISTANCE;
                out.push(DisplayItem::beam(
                    ItemKind::TremoloSingleChord,
                    center - half,
                    top + LINE_WIDTH / 2,
                    center + half,
                    top - LINE_WIDTH / 2,
                    LINE_WIDTH,
                ));
            }
        }
        out.set_note(None);
    }
}
