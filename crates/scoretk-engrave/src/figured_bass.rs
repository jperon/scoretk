// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`TLayout::layoutFiguredBassItem`, `layoutLines`, `layoutFiguredBass`) and
// `tdraw.cpp:1258-1323` of MuseScore Studio 4.7.4, Copyright (C) MuseScore
// Limited and others, modified (rewritten in Rust) in 2026.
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

//! Figured bass (`Annotation::FiguredBass`), drawn in the MScoreBC font.

use alloc::vec::Vec;

use scoretk_core::model::{FiguredBass, FiguredBassContLine, FiguredBassItem, FiguredBassModifier};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::{Atom, AtomKind, DirectionKind, MeasureAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{notation_text_em, staff_len, text_em, PageSpec, SharedMeasure};
use crate::style::SP;

const FONT_SIZE: f64 = 8.0;

const COMBINED: [&str; 30] = [
    "fb.digit.0.crossed",
    "fb.digit.1.crossed",
    "fb.digit.2.crossed",
    "fb.digit.3.crossed",
    "fb.digit.4.crossed",
    "fb.digit.5.crossed",
    "fb.digit.6.crossed",
    "fb.digit.7.crossed",
    "fb.digit.8.crossed",
    "fb.digit.9.crossed",
    "fb.digit.0.backslashed",
    "fb.digit.1.backslashed",
    "fb.digit.2.backslashed",
    "fb.digit.3.backslashed",
    "fb.digit.4.backslashed",
    "fb.digit.5.backslashed",
    "fb.digit.6.backslashed",
    "fb.digit.7.backslashed",
    "fb.digit.8.backslashed",
    "fb.digit.9.backslashed",
    "fb.digit.0.slashed",
    "fb.digit.1.slashed",
    "fb.digit.2.slashed",
    "fb.digit.3.slashed",
    "fb.digit.4.slashed",
    "fb.digit.5.slashed",
    "fb.digit.6.slashed",
    "fb.digit.7.slashed",
    "fb.digit.8.slashed",
    "fb.digit.9.slashed",
];

fn em(spec: &PageSpec) -> i32 {
    notation_text_em(
        spec,
        text_em(FONT_SIZE, spec.spatium_mm, true, spec.user_text_scale),
    )
}

fn paren_glyph(p: u8) -> Option<&'static str> {
    match p {
        1 => Some("fb.paren.left"),
        2 => Some("fb.paren.right"),
        3 => Some("fb.bracket.left"),
        4 => Some("fb.bracket.right"),
        _ => None,
    }
}

fn acc_glyph(m: FiguredBassModifier) -> Option<&'static str> {
    match m {
        FiguredBassModifier::DoubleFlat => Some("fb.doubleflat"),
        FiguredBassModifier::Flat => Some("fb.flat"),
        FiguredBassModifier::Natural => Some("fb.natural"),
        FiguredBassModifier::Sharp => Some("fb.sharp"),
        FiguredBassModifier::DoubleSharp => Some("fb.doublesharp"),
        FiguredBassModifier::Cross => Some("fb.cross"),
        FiguredBassModifier::Backslash => Some("fb.backslash"),
        FiguredBassModifier::Slash => Some("fb.slash"),
        FiguredBassModifier::None => None,
    }
}

fn digit_glyph(d: u8) -> &'static str {
    match d {
        0 => "fb.digit.0",
        1 => "fb.digit.1",
        2 => "fb.digit.2",
        3 => "fb.digit.3",
        4 => "fb.digit.4",
        5 => "fb.digit.5",
        6 => "fb.digit.6",
        7 => "fb.digit.7",
        8 => "fb.digit.8",
        9 => "fb.digit.9",
        _ => "fb.digit.0",
    }
}

/// Builds the ordered list of MScoreBC glyph names for one item, and the
/// indices (in that list) delimiting the centred interval [x1, x2].
fn item_glyphs(item: &FiguredBassItem) -> (Vec<&'static str>, usize, usize) {
    let mut g: Vec<&'static str> = Vec::new();
    let mut x1_marker = 0usize;
    let mut x2_marker = 0usize;

    // parenth1
    if let Some(name) = paren_glyph(item.brackets[0]) {
        g.push(name);
    }
    // prefix
    let digit = item.digit;
    if let Some(prefix) = item.prefix {
        if digit.is_none() {
            x1_marker = g.len();
        }
        if let Some(name) = acc_glyph(prefix) {
            g.push(name);
        }
        if digit.is_none() {
            x2_marker = g.len();
        }
    }
    // parenth2
    if let Some(name) = paren_glyph(item.brackets[1]) {
        g.push(name);
    }
    // digit
    if let Some(d) = digit {
        x1_marker = g.len();
        let suffix = item.suffix.unwrap_or(FiguredBassModifier::None);
        let combining = d < 10
            && (suffix == FiguredBassModifier::Cross
                || suffix == FiguredBassModifier::Backslash
                || suffix == FiguredBassModifier::Slash)
            && item.brackets[2] == 0;
        if combining {
            // Use static combined names by direct match:
            let rank = match suffix {
                FiguredBassModifier::Cross => 0usize,
                FiguredBassModifier::Backslash => 1,
                FiguredBassModifier::Slash => 2,
                _ => 3,
            };
            let combined = if rank < 3 && (d as usize) < 10 {
                COMBINED[rank * 10 + d as usize]
            } else {
                digit_glyph(d)
            };
            g.push(combined);
        } else {
            // multi-digit
            let mut digits = Vec::new();
            let mut dd = d;
            loop {
                digits.insert(0, dd % 10);
                dd /= 10;
                if dd == 0 {
                    break;
                }
            }
            for dd in digits {
                g.push(digit_glyph(dd));
            }
        }
        x2_marker = g.len();
    }
    // parenth3
    if let Some(name) = paren_glyph(item.brackets[2]) {
        g.push(name);
    }
    // suffix non-combining
    let suffix = item.suffix.unwrap_or(FiguredBassModifier::None);
    let digit_none = item.digit.is_none();
    let parenth3 = item.brackets[2] != 0;
    let suffix_combining = suffix == FiguredBassModifier::Cross
        || suffix == FiguredBassModifier::Backslash
        || suffix == FiguredBassModifier::Slash;
    if suffix != FiguredBassModifier::None && (!suffix_combining || digit_none || parenth3) {
        if let Some(name) = acc_glyph(suffix) {
            g.push(name);
        }
    }
    // parenth4
    if let Some(name) = paren_glyph(item.brackets[3]) {
        g.push(name);
    }
    (g, x1_marker, x2_marker)
}

pub(crate) fn draws(fb: &FiguredBass) -> bool {
    fb.items.iter().any(|item| {
        let (g, _, _) = item_glyphs(item);
        !g.is_empty() || item.cont_line != FiguredBassContLine::None
    })
}

/// Horizontal layout of one `FiguredBassItem`, in full-size units: every
/// offset is reduced once, at placement, with `staff_len`.
struct Line {
    glyphs: Vec<&'static str>,
    advances: Vec<i32>,
    /// Middle of the `[x1, x2]` interval.
    centre: i32,
    text_width: i32,
}

impl Line {
    /// `ldata()->pos().x()`: from the segment to the text (`tlayout.cpp:2090`).
    /// The text follows the staff magnitude; `symWidth(noteheadBlack)` does
    /// not, as measured on a small staff in MuseScore 4.7.4.
    fn string_left(&self, staff_mag: i32) -> i32 {
        if self.glyphs.is_empty() {
            return 0;
        }
        let head = glyph("noteheadBlack")
            .map(|g| units_to_fixed(g.bbox[2]) / 2)
            .unwrap_or(SP / 2);
        head - staff_len(self.centre, staff_mag)
    }
}

fn mag_of(spec: &PageSpec) -> i32 {
    (em(spec) / 4).max(1)
}

fn line_layout(item: &FiguredBassItem, spec: &PageSpec) -> Line {
    let (glyphs, x1_marker, x2_marker) = item_glyphs(item);
    let mag = mag_of(spec);
    let advances: Vec<i32> = glyphs
        .iter()
        .map(|name| {
            glyph(name)
                .map(|g| units_to_fixed(g.advance) * mag / 1024)
                .unwrap_or(0)
        })
        .collect();
    let x1: i32 = advances.iter().take(x1_marker).sum();
    let x2: i32 = advances.iter().take(x2_marker).sum();
    Line {
        text_width: advances.iter().sum(),
        centre: (x1 + x2) / 2,
        glyphs,
        advances,
    }
}

/// MuseScore raster units (1/360 inch) in staff-space units: they do not
/// follow the staff magnitude.
fn raster(spec: &PageSpec, units: f64) -> i32 {
    (units * 25.4 / 360.0 / spec.spatium_mm * f64::from(SP)).round() as i32
}

/// The measures of one staff in one system.
pub(crate) struct StaffSystem<'a> {
    pub atoms: &'a [MeasureAtom],
    pub events: &'a [(i32, &'a Atom)],
    pub event_offsets: &'a [usize],
    pub grids: &'a [SharedMeasure],
    pub measure_xs: &'a [i32],
}

impl StaffSystem<'_> {
    fn events_of(&self, measure: usize) -> &[(i32, &Atom)] {
        let start = self.event_offsets[measure];
        &self.events[start..start + self.atoms[measure].events.len()]
    }

    fn length(&self, measure: usize) -> i32 {
        self.atoms[measure]
            .events
            .iter()
            .map(|a| a.tick + a.ticks)
            .max()
            .unwrap_or(0)
    }

    /// The measure holding the tick `end` counted from the start of `measure`
    /// (`tick2measure(nextTick - eps)`, `tlayout.cpp:2133`), and the tick in
    /// it. Clamped to the system: cross-system lines are not ported.
    fn end_of(&self, mut measure: usize, mut end: i32) -> (usize, i32) {
        while end > self.length(measure) && measure + 1 < self.atoms.len() {
            end -= self.length(measure);
            measure += 1;
        }
        (measure, end)
    }

    /// `FiguredBass::nextFiguredBass` (`figuredbass.cpp:804-830`).
    fn next_figured_bass(&self, measure: usize, end: i32) -> Option<(usize, usize)> {
        let (mut measure, mut tick) = self.end_of(measure, end);
        if tick >= self.length(measure) && measure + 1 < self.atoms.len() {
            tick -= self.length(measure);
            measure += 1;
        }
        self.atoms[measure]
            .directions
            .iter()
            .position(|d| matches!(&d.kind, DirectionKind::FiguredBass(_, t) if *t == tick))
            .map(|index| (measure, index))
    }

    /// The printed length and the duration length of a line, from the segment
    /// of the figured bass (`layoutLines`, `tlayout.cpp:2114-2210`).
    fn line_lengths(
        &self,
        measure: usize,
        end: i32,
        x: i32,
        staff_mag: i32,
        spec: &PageSpec,
    ) -> (i32, i32) {
        let (measure, end) = self.end_of(measure, end);
        let events = self.events_of(measure);
        let printed = events
            .iter()
            .filter(|(_, a)| {
                a.tick < end && matches!(a.kind, AtomKind::Chord | AtomKind::Rest { .. })
            })
            .max_by_key(|(xx, a)| (a.tick, *xx))
            .map_or(staff_len(3 * SP, staff_mag), |(last, _)| {
                last - x + staff_len(SP * 3 / 2, staff_mag)
            });
        let next_x = events
            .iter()
            .filter(|(_, a)| a.tick >= end)
            .map(|(xx, _)| *xx)
            .min()
            .unwrap_or(self.measure_xs[measure] + self.grids[measure].end());
        (printed, next_x - x - raster(spec, 4.0))
    }
}

/// One figured bass whose text is placed; its lines wait for its neighbours.
pub(crate) struct Placed {
    pub measure: usize,
    pub direction: usize,
    /// Segment x, user offset included.
    pub x: i32,
    /// Top of the first line, autoplace and user offset included.
    pub top: i32,
}

/// Draws the text of a figured bass at `x`, `y` being the top staff line, and
/// returns its shape: one box per item, as wide as its text or its line
/// (`layoutFiguredBassItem`, `tlayout.cpp:2095-2112`), and the top of the
/// first one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_text(
    out: &mut DisplayList,
    system: &StaffSystem,
    fb: &FiguredBass,
    measure: usize,
    tick: i32,
    x: i32,
    y: i32,
    below: bool,
    staff_mag: i32,
    spec: &PageSpec,
) -> (Vec<(i32, i32, i32, i32)>, i32) {
    let emv = em(spec);
    let mag = mag_of(spec);
    let top = if below { y + 6 * SP } else { y - 6 * SP };
    let end = tick + fb.ticks.ticks(1920) as i32;
    let (_, duration) = system.line_lengths(measure, end, x, staff_mag, spec);
    let mut boxes = Vec::with_capacity(fb.items.len());
    for (ord, item) in fb.items.iter().enumerate() {
        let line = line_layout(item, spec);
        let item_y = top + ord as i32 * emv;
        let baseline = item_y + emv * 820 / 1024;
        let left = x + line.string_left(staff_mag);
        let mut pen = 0;
        for (name, advance) in line.glyphs.iter().zip(&line.advances) {
            if let Some(index) = glyph_index(name) {
                out.push(DisplayItem::glyph_mag(
                    ItemKind::FiguredBass,
                    index,
                    left + staff_len(pen, staff_mag),
                    baseline,
                    mag,
                ));
            }
            pen += advance;
        }
        let mut width = staff_len(line.text_width, staff_mag);
        if item.cont_line != FiguredBassContLine::None {
            width = width.max(duration);
        }
        boxes.push((left, item_y, left + width, item_y + emv));
    }
    (boxes, top)
}

/// Draws the continuation lines and their closing parentheses
/// (`TDraw::draw(FiguredBassItem*)`, `tdraw.cpp:1278-1323`), once every
/// figured bass of the system has its final position.
pub(crate) fn place_lines(
    out: &mut DisplayList,
    system: &StaffSystem,
    placed: &[Placed],
    part: usize,
    staff_mag: i32,
    spec: &PageSpec,
) {
    let emv = em(spec);
    let mag = mag_of(spec);
    let scaled = |value| staff_len(value, staff_mag);
    // `scale_staff_range` reduces the width of a rectangle afterwards.
    let unscaled = |value: i32| (value * 1024 + staff_mag - 1) / staff_mag.max(1);
    for this in placed {
        let atom = &system.atoms[this.measure];
        let DirectionKind::FiguredBass(fb, tick) = &atom.directions[this.direction].kind else {
            continue;
        };
        out.set_measure(atom.ordinal, part);
        out.set_note(None);
        let end = tick + fb.ticks.ticks(1920) as i32;
        let (printed, duration) = system.line_lengths(this.measure, end, this.x, staff_mag, spec);
        let next = system
            .next_figured_bass(this.measure, end)
            .and_then(|at| placed.iter().find(|p| (p.measure, p.direction) == at));
        for (ord, item) in fb.items.iter().enumerate() {
            let line = line_layout(item, spec);
            let item_y = this.top + ord as i32 * emv;
            let item_x = this.x + line.string_left(staff_mag);
            let text_width = scaled(line.text_width);
            // Where the line ends, from the segment; 0 for no line.
            let mut line_end = 0;
            if item.cont_line != FiguredBassContLine::None {
                let start = if line.text_width > 0 {
                    scaled(line.text_width + SP * 3 / 16)
                } else {
                    0
                };
                if printed > start {
                    line_end = printed;
                }
                if item.cont_line == FiguredBassContLine::Extended && item.brackets[4] == 0 {
                    if let Some(next) = next {
                        line_end = next_line_x(system, next, item_y, spec, staff_mag)
                            .map_or(duration, |next_x| next_x - item_x + scaled(SP / 8));
                    }
                }
                let from = item_x + start;
                let to = this.x + line_end;
                if line_end > 0 && to > from {
                    let thickness = SP * 3 / 32;
                    out.push(DisplayItem::rect(
                        ItemKind::FiguredBass,
                        from,
                        item_y + emv * 875 / 1000 - thickness / 2,
                        unscaled(to - from),
                        thickness,
                    ));
                }
            }
            if let Some(index) = paren_glyph(item.brackets[4]).and_then(glyph_index) {
                let px = if line_end > 0 { line_end } else { text_width };
                out.push(DisplayItem::glyph_mag(
                    ItemKind::FiguredBass,
                    index,
                    item_x + px,
                    item_y + emv * 820 / 1024,
                    mag,
                ));
            }
        }
    }
}

/// `FiguredBass::additionalContLineX` (`figuredbass.cpp:840-857`): the x of a
/// line of `next` that has no signs and sits at the height `y`.
fn next_line_x(
    system: &StaffSystem,
    next: &Placed,
    y: i32,
    spec: &PageSpec,
    staff_mag: i32,
) -> Option<i32> {
    let DirectionKind::FiguredBass(fb, _) =
        &system.atoms[next.measure].directions[next.direction].kind
    else {
        return None;
    };
    let emv = em(spec);
    fb.items.iter().enumerate().find_map(|(ord, item)| {
        let bare = item.cont_line != FiguredBassContLine::None
            && item.digit.is_none()
            && item.prefix.is_none()
            && item.suffix.is_none()
            && item.brackets[3] == 0;
        let level = (next.top + ord as i32 * emv - y).abs() <= raster(spec, 0.05);
        (bare && level).then(|| next.x + line_layout(item, spec).string_left(staff_mag))
    })
}
