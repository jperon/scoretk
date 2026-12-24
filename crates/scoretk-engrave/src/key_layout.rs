// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/tlayout.cpp:3367-3397`
// (`keySigAddLayout`) et `:3443-3606` (`TLayout::layoutKeySig`), de
// `engraving/dom/clef.cpp:48-92` (`ClefInfo::lines`) et de
// `engraving/style/styledef.cpp:253-254` de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Layout of a key signature: the glyph, staff line and x of every sign, and
//! the total width of the run.
//!
//! [`layout`] is the single source used to reserve room, to measure headers
//! and courtesy signs, and to draw the glyphs.

use alloc::vec::Vec;

use scoretk_core::model::ClefType;
use scoretk_smufl::{anchor, glyph, units_to_fixed};

use crate::clef::key_signature_lines;
use crate::key_naturals::KeyNaturals;
use crate::style::SP;

/// Style distances of the key-signature run, in 1/1024 staff space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyDistances {
    /// `Sid::keysigAccidentalDistance` (`styledef.cpp:253`, 0.3 sp).
    pub accidental: i32,
    /// `Sid::keysigNaturalDistance` (`styledef.cpp:254`, 0.4 sp).
    pub natural: i32,
}

/// One glyph of a key signature, relative to the first sign's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeySymbol {
    pub glyph: &'static str,
    /// Half-space line from the top staff line (`ClefInfo::lines`).
    pub line: i32,
    /// Glyph origin, in 1/1024 staff space from the signature origin.
    pub x: i32,
}

/// All signs of a key signature and its right ink edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyLayout {
    pub symbols: Vec<KeySymbol>,
    /// Right edge of the glyphs, in 1/1024 staff space from the origin.
    pub width: i32,
}

fn glyph_width(name: &str) -> i32 {
    glyph(name).map_or(SP, |g| units_to_fixed(g.bbox[2] - g.bbox[0]))
}

fn glyph_right(name: &str) -> i32 {
    glyph(name).map_or(SP, |g| units_to_fixed(g.bbox[2]))
}

/// Cut-out anchor of `name` in layout coordinates (y grows downward).
fn cutout(name: &str, anchor_name: &str) -> (i32, i32) {
    glyph(name)
        .and_then(|g| anchor(g, anchor_name))
        .map_or((0, 0), |(x, y)| (units_to_fixed(x), -units_to_fixed(y)))
}

/// Appends one sign with the `keySigAddLayout` spacing
/// (`tlayout.cpp:3367-3397`).
fn push(symbols: &mut Vec<KeySymbol>, name: &'static str, line: i32, distances: KeyDistances) {
    let x = if let Some(previous) = symbols.last() {
        let mut gap = distances.accidental;
        if previous.glyph != name {
            gap *= 2;
        } else if previous.glyph == "accidentalNatural" && name == "accidentalNatural" {
            gap = distances.natural;
        }
        let mut x = previous.x + glyph_width(previous.glyph) + gap;
        let is_ascending = line < previous.line;
        let (current_anchor, previous_anchor) = if is_ascending {
            ("cutOutSW", "cutOutNE")
        } else {
            ("cutOutNW", "cutOutSE")
        };
        let current = cutout(name, current_anchor);
        let previous_cutout = cutout(previous.glyph, previous_anchor);
        let current_y = line * SP / 2 + current.1;
        let previous_y = previous.line * SP / 2 + previous_cutout.1;
        if (is_ascending && current_y < previous_y) || (!is_ascending && current_y > previous_y) {
            x -= current.0;
        }
        x
    } else {
        0
    };
    symbols.push(KeySymbol {
        glyph: name,
        line,
        x,
    });
}

/// Layout of the key signature for `fifths`, with the cancellation naturals
/// planned for `previous` fifths (`TLayout::layoutKeySig`,
/// `tlayout.cpp:3443-3606`).
pub(crate) fn layout(
    fifths: i8,
    previous: i8,
    naturals: KeyNaturals,
    clef: ClefType,
    distances: KeyDistances,
) -> KeyLayout {
    let lines = key_signature_lines(clef);
    let mut symbols = Vec::new();
    let add_naturals = |symbols: &mut Vec<KeySymbol>| {
        let offset = if previous > 0 { 0 } else { 7 };
        for index in 0..7 {
            if naturals.bits & (1 << index) != 0 {
                push(
                    symbols,
                    "accidentalNatural",
                    i32::from(lines[offset + index]),
                    distances,
                );
            }
        }
    };
    let add_accidentals = |symbols: &mut Vec<KeySymbol>| {
        let count = fifths.unsigned_abs().min(7) as usize;
        if count == 0 {
            return;
        }
        let (name, offset) = if fifths > 0 {
            ("accidentalSharp", 0usize)
        } else {
            ("accidentalFlat", 7usize)
        };
        for index in 0..count {
            push(symbols, name, i32::from(lines[offset + index]), distances);
        }
    };
    if naturals.bits != 0 && naturals.before {
        add_naturals(&mut symbols);
        add_accidentals(&mut symbols);
    } else {
        add_accidentals(&mut symbols);
        if naturals.bits != 0 {
            add_naturals(&mut symbols);
        }
    }
    let width = symbols
        .iter()
        .map(|symbol| symbol.x + glyph_right(symbol.glyph))
        .max()
        .unwrap_or(0)
        .max(0);
    KeyLayout { symbols, width }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::{KeySigNatural, StyleSettings};

    fn distances() -> KeyDistances {
        crate::header_layout::HeaderStyle::from_style(&StyleSettings::for_version(4))
            .key_distances()
    }

    fn plan(style: KeySigNatural, previous: i8, next: i8) -> KeyNaturals {
        crate::key_naturals::Rule {
            style,
            show_changing: true,
        }
        .plan(previous, next)
    }

    fn xs(fifths: i8, previous: i8, naturals: KeyNaturals, clef: ClefType) -> Vec<i32> {
        layout(fifths, previous, naturals, clef, distances())
            .symbols
            .into_iter()
            .map(|s| s.x)
            .collect()
    }

    #[test]
    fn sharps_in_treble_and_bass_follow_the_cutouts() {
        // Four sharps in G then F clef: the second sign starts one glyph
        // width plus 0.3 sp minus the SMuFL cut-out
        // (`keySigAddLayout`, `tlayout.cpp:3367-3397`).
        let g = layout(4, 0, KeyNaturals::NONE, ClefType::G, distances());
        assert_eq!(g.symbols.len(), 4);
        assert_eq!(
            g.symbols.iter().map(|s| s.line).collect::<Vec<_>>(),
            [0, 3, -1, 2]
        );
        assert_eq!(g.symbols[1].x, 999 + 307 - 184);
        let f = layout(4, 0, KeyNaturals::NONE, ClefType::F, distances());
        assert_eq!(
            f.symbols.iter().map(|s| s.line).collect::<Vec<_>>(),
            [2, 5, 1, 4]
        );
        assert_eq!(f.symbols[1].x, 999 + 307 - 184);
        assert_ne!(g.width, 0);
        assert_eq!(f.width, g.width);
    }

    #[test]
    fn flats_in_treble_and_bass_keep_their_widths() {
        let g = layout(-3, 0, KeyNaturals::NONE, ClefType::G, distances());
        assert_eq!(
            g.symbols.iter().map(|s| s.line).collect::<Vec<_>>(),
            [4, 1, 5]
        );
        // Flat bbox width 203 units = 831 fixed; no SW/NW cut-out on flats.
        let flat = glyph_width("accidentalFlat");
        assert_eq!(g.symbols[1].x, flat + 307);
        let f = layout(-3, 0, KeyNaturals::NONE, ClefType::F, distances());
        assert_eq!(
            f.symbols.iter().map(|s| s.line).collect::<Vec<_>>(),
            [6, 3, 7]
        );
        assert_eq!(f.symbols[1].x, flat + 307);
    }

    #[test]
    fn naturals_alone_use_the_natural_distance() {
        // Four sharps returning to C: four naturals on the sharp lines, with
        // the 0.4 sp natural gap and the natural cut-out.
        let naturals = plan(KeySigNatural::None, 4, 0);
        let run = layout(0, 4, naturals, ClefType::G, distances());
        assert_eq!(run.symbols.len(), 4);
        assert!(run.symbols.iter().all(|s| s.glyph == "accidentalNatural"));
        let natural = glyph_width("accidentalNatural");
        // 0 -> 3 goes downward: no NW/SE cut-out, 0.4 sp natural gap.
        assert_eq!(run.symbols[1].x, natural + 410);
        // 3 -> -1 is ascending and subtracts the SW cut-out (139 units).
        assert_eq!(run.symbols[2].x, run.symbols[1].x + natural + 410 - 569);
    }

    #[test]
    fn naturals_before_flats_double_the_accidental_gap() {
        // G major to F major with BEFORE (the legacy 1.x default): one
        // natural (B) then one flat, different signs -> 0.6 sp gap.
        let naturals = plan(KeySigNatural::Before, 1, -1);
        assert_eq!(naturals.count(), 1);
        let run = layout(-1, 1, naturals, ClefType::G, distances());
        assert_eq!(run.symbols[0].glyph, "accidentalNatural");
        assert_eq!(run.symbols[1].glyph, "accidentalFlat");
        assert_eq!(
            run.symbols[1].x,
            run.symbols[0].x + glyph_width("accidentalNatural") + 2 * 307
        );
        // AFTER with the same sign change still puts naturals first
        // (`tlayout.cpp:3577-3584`).
        let after = plan(KeySigNatural::After, 1, -1);
        assert!(after.before);
    }

    #[test]
    fn a_courtesy_sign_uses_the_same_layout() {
        // Courtesy key of three flats after E major with a same-sign change:
        // the preserved sharps are cancelled first or last as the style says,
        // and the run is identical to any other key signature.
        let naturals = plan(KeySigNatural::Before, 4, -3);
        let run = layout(-3, 4, naturals, ClefType::G, distances());
        assert_eq!(run.symbols.len(), 7);
        assert!(run.symbols[..4]
            .iter()
            .all(|s| s.glyph == "accidentalNatural"));
        assert!(run.symbols[4..].iter().all(|s| s.glyph == "accidentalFlat"));
        assert_eq!(
            run.width,
            layout(-3, 4, naturals, ClefType::G, distances()).width
        );
    }

    #[test]
    fn a_mid_system_key_change_lays_out_its_naturals() {
        let naturals = plan(KeySigNatural::Before, -3, 2);
        let run = layout(2, -3, naturals, ClefType::F, distances());
        assert_eq!(run.symbols.len(), 5);
        assert_eq!(run.symbols[0].glyph, "accidentalNatural");
        assert_eq!(run.symbols[3].glyph, "accidentalSharp");
        assert_eq!(xs(2, -3, naturals, ClefType::F).len(), 5);
    }
}
