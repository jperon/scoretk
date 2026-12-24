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

use crate::atoms::Atom;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{notation_text_em, text_em, PageSpec};
use crate::style::SP;

const FONT_SIZE: f64 = 8.0;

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
            let combined = match (d, suffix) {
                (0, FiguredBassModifier::Cross) => "fb.digit.0.crossed",
                (1, FiguredBassModifier::Cross) => "fb.digit.1.crossed",
                (2, FiguredBassModifier::Cross) => "fb.digit.2.crossed",
                (3, FiguredBassModifier::Cross) => "fb.digit.3.crossed",
                (4, FiguredBassModifier::Cross) => "fb.digit.4.crossed",
                (5, FiguredBassModifier::Cross) => "fb.digit.5.crossed",
                (6, FiguredBassModifier::Cross) => "fb.digit.6.crossed",
                (7, FiguredBassModifier::Cross) => "fb.digit.7.crossed",
                (8, FiguredBassModifier::Cross) => "fb.digit.8.crossed",
                (9, FiguredBassModifier::Cross) => "fb.digit.9.crossed",
                (0, FiguredBassModifier::Backslash) => "fb.digit.0.backslashed",
                (1, FiguredBassModifier::Backslash) => "fb.digit.1.backslashed",
                (2, FiguredBassModifier::Backslash) => "fb.digit.2.backslashed",
                (3, FiguredBassModifier::Backslash) => "fb.digit.3.backslashed",
                (4, FiguredBassModifier::Backslash) => "fb.digit.4.backslashed",
                (5, FiguredBassModifier::Backslash) => "fb.digit.5.backslashed",
                (6, FiguredBassModifier::Backslash) => "fb.digit.6.backslashed",
                (7, FiguredBassModifier::Backslash) => "fb.digit.7.backslashed",
                (8, FiguredBassModifier::Backslash) => "fb.digit.8.backslashed",
                (9, FiguredBassModifier::Backslash) => "fb.digit.9.backslashed",
                (0, FiguredBassModifier::Slash) => "fb.digit.0.slashed",
                (1, FiguredBassModifier::Slash) => "fb.digit.1.slashed",
                (2, FiguredBassModifier::Slash) => "fb.digit.2.slashed",
                (3, FiguredBassModifier::Slash) => "fb.digit.3.slashed",
                (4, FiguredBassModifier::Slash) => "fb.digit.4.slashed",
                (5, FiguredBassModifier::Slash) => "fb.digit.5.slashed",
                (6, FiguredBassModifier::Slash) => "fb.digit.6.slashed",
                (7, FiguredBassModifier::Slash) => "fb.digit.7.slashed",
                (8, FiguredBassModifier::Slash) => "fb.digit.8.slashed",
                (9, FiguredBassModifier::Slash) => "fb.digit.9.slashed",
                _ => digit_glyph(d),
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
    if x1_marker == 0 && !g.is_empty() {
        // no digit and no prefix? interval empty; center whole? C++: if no text x=0.
        x1_marker = 0;
        x2_marker = 0;
    }
    (g, x1_marker, x2_marker)
}

pub(crate) fn draws(fb: &FiguredBass) -> bool {
    fb.items.iter().any(|item| {
        let (g, _, _) = item_glyphs(item);
        !g.is_empty() || item.cont_line != FiguredBassContLine::None
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn place(
    out: &mut DisplayList,
    fb: &FiguredBass,
    x: i32,
    y: i32,
    below: bool,
    spec: &PageSpec,
    events: &[(i32, &Atom)],
    segment: u16,
    measure: usize,
    grids: &[crate::layout::SharedMeasure],
    measure_x: i32,
    staff_mag: i32,
) {
    let emv = em(spec);
    let mag = emv * staff_mag / 4096;
    let mag = mag.max(1);
    let base_y = if below { y + 6 * SP } else { y - 6 * SP };
    // start tick of this figured bass
    let start_tick = events
        .iter()
        .find(|(_, a)| a.segment as usize == 0 || true)
        .map(|(_, a)| a.tick)
        .unwrap_or(0);
    // better: find by segment? DirectionAtom segment not passed. We'll just use first event tick?
    let _ = start_tick;

    for (item_index, item) in fb.items.iter().enumerate() {
        let (glyphs, x1_marker, x2_marker) = item_glyphs(item);
        // advance widths
        let mut advances: Vec<i32> = Vec::with_capacity(glyphs.len());
        for name in &glyphs {
            let adv = glyph(name)
                .map(|g| units_to_fixed(g.advance) * mag / 1024)
                .unwrap_or(0);
            advances.push(adv);
        }
        let total_width: i32 = advances.iter().sum();
        // x1/x2 widths
        let x1w: i32 = advances.iter().take(x1_marker).sum();
        let x2w: i32 = advances.iter().take(x2_marker).sum();
        let notehead_centre = scoretk_smufl::glyph("noteheadBlack")
            .map(|g| units_to_fixed(g.bbox[2]) / 2)
            .unwrap_or(SP / 2);
        let interval_centre = (x1w + x2w) / 2;
        let string_left = notehead_centre - interval_centre;
        // if no glyphs, x=0
        let string_left = if glyphs.is_empty() { 0 } else { string_left };

        let item_y = base_y + (item_index as i32) * emv;
        let ascent = emv * 820 / 1024;
        let baseline = item_y + ascent;

        // draw glyphs
        let mut pen = x + string_left;
        for (i, name) in glyphs.iter().enumerate() {
            if let Some(idx) = glyph_index(name) {
                out.push(DisplayItem::glyph_mag(
                    ItemKind::FiguredBass,
                    idx,
                    pen,
                    baseline,
                    mag,
                ));
            }
            pen += advances[i];
        }

        // cont line
        if item.cont_line != FiguredBassContLine::None {
            let text_width = total_width;
            let mut line_start = text_width;
            if text_width > 0 {
                line_start += (SP * 3) / 16; // 0.1875 sp
            }
            // line end: find next segment x at end tick
            let start_tick = events
                .iter()
                .find(|(_, a)| a.segment == segment)
                .map(|(_, a)| a.tick)
                .unwrap_or(0);
            let fb_ticks = fb.ticks.ticks(1920) as i32;
            let end_tick = start_tick + fb_ticks;
            let end_x_abs = events
                .iter()
                .filter(|(_, a)| a.tick >= end_tick)
                .map(|(xx, _)| *xx)
                .min()
                .unwrap_or_else(|| measure_x + grids.get(measure).map(|g| g.end()).unwrap_or(0));
            let mut line_end = end_x_abs - x;
            if line_end - line_start < 1 {
                line_end = 0;
            }
            if line_end > 0 {
                let h = emv * 875 / 1000;
                let thickness = SP * 3 / 32; // 0.09375 sp
                out.push(DisplayItem::rect(
                    ItemKind::FiguredBass,
                    x + string_left + line_start,
                    item_y + h,
                    line_end - line_start,
                    thickness,
                ));
            }
        }
    }
}
