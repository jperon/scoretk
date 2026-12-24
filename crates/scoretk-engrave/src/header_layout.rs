// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/paddingtable.cpp:116-160`,
// `engraving/rendering/score/horizontalspacing.cpp:1183-1213, 1294-1362` et
// `engraving/style/styledef.cpp:144,174-183,253-254` de MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modifié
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

//! Distances of the clef/key/time header, read from the style.
//!
//! The padding table (`paddingtable.cpp:116-160`) gives the shape gap of
//! each pair of header elements; at the start of a system
//! `needsHeaderSpacingExceptions` (`horizontalspacing.cpp:1404-1417`)
//! replaces the gap to the following chord/rest or start-repeat bar line
//! with `systemHeaderDistance` (or `systemHeaderTimeSigDistance` after a
//! time signature), floored at 1.5 sp (`:1346-1362`).

use alloc::vec::Vec;

use scoretk_core::model::{ClefType, StyleSettings, TimeSigType};
use scoretk_smufl::{glyph, units_to_fixed};

use crate::atoms::{Atom, AtomKind};
use crate::key_layout::{self, KeyDistances, KeyLayout};
use crate::key_naturals::KeyNaturals;
use crate::layout::PageSpec;
use crate::style::SP;

/// Fixed-point header spacing values, all in 1/1024 staff space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeaderStyle {
    pub bar_width: i32,
    pub clef_left_margin: i32,
    pub keysig_left_margin: i32,
    pub timesig_left_margin: i32,
    pub clef_key_right_margin: i32,
    pub clef_key_distance: i32,
    pub clef_timesig_distance: i32,
    pub key_timesig_distance: i32,
    pub keysig_accidental_distance: i32,
    pub keysig_natural_distance: i32,
    pub system_header_distance: i32,
    pub system_header_time_sig_distance: i32,
}

impl HeaderStyle {
    fn fixed(value: f64) -> i32 {
        (value * SP as f64).round() as i32
    }

    pub(crate) fn from_style(style: &StyleSettings) -> Self {
        Self {
            bar_width: Self::fixed(style.bar_width_sp),
            clef_left_margin: Self::fixed(style.clef_left_margin_sp),
            keysig_left_margin: Self::fixed(style.keysig_left_margin_sp),
            timesig_left_margin: Self::fixed(style.timesig_left_margin_sp),
            clef_key_right_margin: Self::fixed(style.clef_key_right_margin_sp),
            clef_key_distance: Self::fixed(style.clef_key_distance_sp),
            clef_timesig_distance: Self::fixed(style.clef_timesig_distance_sp),
            key_timesig_distance: Self::fixed(style.key_timesig_distance_sp),
            keysig_accidental_distance: Self::fixed(style.keysig_accidental_distance_sp),
            keysig_natural_distance: Self::fixed(style.keysig_natural_distance_sp),
            system_header_distance: Self::fixed(style.system_header_distance_sp),
            system_header_time_sig_distance: Self::fixed(style.system_header_time_sig_distance_sp),
        }
    }

    pub(crate) fn from_page(spec: &PageSpec) -> Self {
        Self {
            bar_width: spec.bar_width,
            clef_left_margin: spec.clef_left_margin,
            keysig_left_margin: spec.keysig_left_margin,
            timesig_left_margin: spec.timesig_left_margin,
            clef_key_right_margin: spec.clef_key_right_margin,
            clef_key_distance: spec.clef_key_distance,
            clef_timesig_distance: spec.clef_timesig_distance,
            key_timesig_distance: spec.key_timesig_distance,
            keysig_accidental_distance: spec.keysig_accidental_distance,
            keysig_natural_distance: spec.keysig_natural_distance,
            system_header_distance: spec.system_header_distance,
            system_header_time_sig_distance: spec.system_header_time_sig_distance,
        }
    }

    pub(crate) fn key_distances(&self) -> KeyDistances {
        KeyDistances {
            accidental: self.keysig_accidental_distance,
            natural: self.keysig_natural_distance,
        }
    }

    pub(crate) fn key_layout(
        &self,
        fifths: i8,
        previous: i8,
        naturals: KeyNaturals,
        clef: ClefType,
    ) -> KeyLayout {
        key_layout::layout(fifths, previous, naturals, clef, self.key_distances())
    }

    pub(crate) fn key_width(
        &self,
        fifths: i8,
        previous: i8,
        naturals: KeyNaturals,
        clef: ClefType,
    ) -> i32 {
        self.key_layout(fifths, previous, naturals, clef).width
    }
}

pub(crate) fn glyph_width(name: &str) -> i32 {
    glyph(name).map_or(SP, |g| units_to_fixed(g.bbox[2] - g.bbox[0]))
}

fn time_sig_digit(value: u8) -> &'static str {
    match value {
        0 => "timeSig0",
        1 => "timeSig1",
        2 => "timeSig2",
        3 => "timeSig3",
        4 => "timeSig4",
        5 => "timeSig5",
        6 => "timeSig6",
        7 => "timeSig7",
        8 => "timeSig8",
        _ => "timeSig9",
    }
}

fn decimal_digits(mut value: u32) -> Vec<u8> {
    if value == 0 {
        return alloc::vec![0];
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push((value % 10) as u8);
        value /= 10;
    }
    digits.reverse();
    digits
}

/// Ink width of a time signature, symbol or digits (`time_sig_rect`).
pub(crate) fn time_sig_width(kind: TimeSigType, numerator: u8, denominator: u8) -> i32 {
    crate::timesig::symbol_width(kind).unwrap_or_else(|| {
        crate::layout::time_sig_rect(u32::from(numerator))
            .0
            .max(crate::layout::time_sig_rect(u32::from(denominator)).0)
    })
}

/// `TLayout::layoutTimeSig` (`tlayout.cpp:6205`): `posX = -shape.bbox().left()`.
/// The glyph run is shifted left by its left bearing so the shape starts at
/// the segment x.
pub(crate) fn time_sig_left(kind: TimeSigType, numerator: u8, denominator: u8) -> i32 {
    let symbol = match kind {
        TimeSigType::FourFour => Some("timeSigCommon"),
        TimeSigType::AllaBreve => Some("timeSigCutCommon"),
        TimeSigType::CutBach => Some("timeSigCut2"),
        TimeSigType::CutTriple => Some("timeSigCut3"),
        TimeSigType::Normal => None,
    };
    if let Some(name) = symbol {
        return glyph(name).map_or(0, |g| units_to_fixed(g.bbox[0]));
    }
    let first = |value: u32| {
        let digits = decimal_digits(value);
        digits
            .first()
            .and_then(|digit| glyph(time_sig_digit(*digit)))
            .map_or(0, |g| units_to_fixed(g.bbox[0]))
    };
    first(u32::from(numerator)).min(first(u32::from(denominator)))
}

/// Right ink edge of one header element relative to its segment origin.
pub(crate) fn element_width(event: &Atom, style: &HeaderStyle) -> i32 {
    match event.kind {
        AtomKind::Clef { name, small, .. } => {
            glyph_width(name) * crate::courtesy::clef_mag(small) / 1024
        }
        AtomKind::KeySig {
            fifths,
            prev_fifths,
            naturals,
            clef,
        } => style.key_width(fifths, prev_fifths, naturals, clef),
        AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } => time_sig_width(time_type, numerator, denominator),
        _ => 0,
    }
}

/// Gap after a header element to the following chord/rest or start-repeat
/// bar line under `needsHeaderSpacingExceptions`
/// (`horizontalspacing.cpp:1346-1362`).
pub(crate) fn header_exception_gap(previous_is_time_sig: bool, style: &HeaderStyle) -> i32 {
    let distance = if previous_is_time_sig {
        style.system_header_time_sig_distance
    } else {
        style.system_header_distance
    };
    // `diff = w - f->minRight() - ns->minLeft()` below 1.5 sp raises w to
    // that minimum (`:1346, :1359-1362`); ns.minLeft is zero for the bar
    // line and near zero for a note head.
    distance.max(3 * SP / 2)
}

/// Header → chord/rest gap including the chord/rest shape's left extent
/// (accidentals, ledger lines) and the matching padding
/// (`paddingtable.cpp:116-160`, `horizontalspacing.cpp:1330-1362`).
pub(crate) fn header_to_chord_gap(
    previous_is_time: bool,
    previous_is_key: bool,
    shape_left: i32,
    has_accidental: bool,
    style: &HeaderStyle,
) -> i32 {
    let mut gap = header_exception_gap(previous_is_time, style);
    if shape_left < 0 {
        let padding = if has_accidental {
            if previous_is_time {
                4 * SP / 5 // TIMESIG → ACCIDENTAL (`paddingtable.cpp:153`)
            } else if previous_is_key {
                8 * SP / 5 // KEYSIG → ACCIDENTAL (`paddingtable.cpp:146`)
            } else {
                3 * SP / 5 // CLEF → ACCIDENTAL (`paddingtable.cpp:118`)
            }
        } else if previous_is_time {
            27 * SP / 20 // TIMESIG → NOTE/REST (`paddingtable.cpp:150`)
        } else if previous_is_key {
            7 * SP / 4 // KEYSIG → NOTE/REST (`paddingtable.cpp:144`)
        } else {
            style.clef_key_right_margin // CLEF → NOTE/REST (`paddingtable.cpp:116`)
        };
        gap = gap.max(-shape_left + padding);
        // `diff < absoluteMinHeaderDist` floor (`horizontalspacing.cpp:1359-1362`).
        gap = gap.max(shape_left + 3 * SP / 2);
    }
    gap
}

/// Padding between a key signature and the next element, per
/// `paddingtable.cpp:146-156`: note/rest 1.75 sp, accidental 1.6 sp,
/// clef/keysig/timesig/barline 1.0 sp, arpeggio 1.35 sp.
pub(crate) fn after_key_gap(next: NextElement, style: &HeaderStyle) -> i32 {
    match next {
        NextElement::NoteOrRest => SP * 7 / 4,
        NextElement::Accidental => SP * 8 / 5,
        NextElement::Clef => SP,
        NextElement::KeySig => SP,
        NextElement::TimeSig => style.key_timesig_distance,
        NextElement::BarLine => SP,
        NextElement::Arpeggio => SP * 27 / 20,
        NextElement::Other => SP / 10,
    }
}

/// Padding after a clef inside a measure, per `paddingtable.cpp:116-125`.
pub(crate) fn after_clef_gap(next: NextElement, style: &HeaderStyle) -> i32 {
    match next {
        NextElement::NoteOrRest => style.clef_key_right_margin,
        NextElement::Accidental => 3 * SP / 5,
        NextElement::Clef => 3 * SP / 4,
        NextElement::KeySig => style.clef_key_distance,
        NextElement::TimeSig => style.clef_timesig_distance,
        NextElement::Arpeggio => 13 * SP / 20,
        NextElement::Other => SP / 10,
        NextElement::BarLine => SP / 2,
    }
}

/// Padding after a time signature inside a measure,
/// `paddingtable.cpp:150-160`.
pub(crate) fn after_time_gap(next: NextElement, style: &HeaderStyle) -> i32 {
    match next {
        NextElement::NoteOrRest => SP * 27 / 20,
        NextElement::Accidental => 4 * SP / 5,
        NextElement::Clef => SP,
        NextElement::KeySig => style.key_timesig_distance,
        NextElement::TimeSig => SP,
        NextElement::BarLine => SP / 2,
        NextElement::Arpeggio => SP * 27 / 20,
        NextElement::Other => SP / 10,
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NextElement {
    NoteOrRest,
    Accidental,
    Clef,
    KeySig,
    TimeSig,
    BarLine,
    Arpeggio,
    Other,
}
