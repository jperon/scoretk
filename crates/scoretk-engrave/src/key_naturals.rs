// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/rendering/score/tlayout.cpp:3503-3606`
// (`TLayout::layoutKeySig`, naturals) and `engraving/style/styledef.cpp:711-712`
// of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Cancellation naturals at a key-signature change.
//!
//! Port of the naturals branch of `TLayout::layoutKeySig`
//! (`tlayout.cpp:3503-3606`) and of `keySigNaturals` /
//! `keySigShowNaturalsChangingSharpsFlats` (`styledef.cpp:711-712`,
//! `types.h:1013-1017`). Drawing, courtesy key width and measure width all
//! use the same [`Rule::plan`].

use scoretk_core::model::{KeySigNatural, StyleSettings};

use crate::style::KEYSIG_ACCIDENTAL_DISTANCE;

/// Ready-to-draw naturals before or after a new key signature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyNaturals {
    /// Bit `i` is set for the `i`-th accidental of the previous key, from
    /// the sharp or flat side according to that key's sign
    /// (`tlayout.cpp:3553-3571`).
    pub(crate) bits: u8,
    /// Naturals come before the new accidentals (`tlayout.cpp:3577-3584`).
    pub(crate) before: bool,
}

impl KeyNaturals {
    pub(crate) const NONE: Self = Self {
        bits: 0,
        before: false,
    };

    /// Number of natural glyphs to draw.
    pub(crate) const fn count(self) -> u8 {
        self.bits.count_ones() as u8
    }
}

/// Style inputs of the natural-cancellation rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    /// `Sid::keySigNaturals` (`styledef.cpp:711`).
    pub style: KeySigNatural,
    /// `Sid::keySigShowNaturalsChangingSharpsFlats` (`styledef.cpp:712`).
    pub show_changing: bool,
}

impl Rule {
    /// Reads both style values from a score's style.
    pub(crate) fn from_style(style: &StyleSettings) -> Self {
        Self {
            style: style.keysig_naturals,
            show_changing: style.keysig_show_naturals_changing_sharps_flats,
        }
    }

    /// Naturals to draw when going from `previous` fifths to `next` fifths.
    ///
    /// The caller has already checked the context: a courtesy key, a
    /// mid-measure key or a header with no announced courtesy key
    /// (`tlayout.cpp:3528-3534`). `next` is `t1` and `previous` is `t2` in
    /// the C++.
    pub(crate) fn plan(self, previous: i8, next: i8) -> KeyNaturals {
        // `tlayout.cpp:3532-3534`: with NONE, naturals appear only for a
        // change to C major / A minor (`t1 == 0`).
        if self.style == KeySigNatural::None && next != 0 {
            return KeyNaturals::NONE;
        }
        // `tlayout.cpp:3545-3547`: no previous accidentals, or a sign
        // change when the style forbids showing them.
        if previous == 0 {
            return KeyNaturals::NONE;
        }
        let same_accidentals = i32::from(next) * i32::from(previous) >= 0;
        if !same_accidentals && !self.show_changing {
            return KeyNaturals::NONE;
        }
        // `tlayout.cpp:3550-3570`: naturals of the previous key, minus the
        // ones still used by the new key when both have the same direction.
        let mut bits = key_accidentals(previous);
        if !((next > 0) ^ (previous > 0)) {
            bits &= !key_accidentals(next);
        }
        // `tlayout.cpp:3577-3584`: BEFORE, or any change of sign, puts the
        // naturals before the new accidentals; AFTER keeps them last when
        // the sign is unchanged.
        let before = self.style == KeySigNatural::Before || !same_accidentals;
        KeyNaturals { bits, before }
    }
}

/// `key2accidentals` (`tlayout.cpp:3549-3568`): the low `|key|` bits.
pub(crate) fn key_accidentals(key: i8) -> u8 {
    let count = key.unsigned_abs().min(7);
    if count == 0 {
        0
    } else {
        (1u8 << count) - 1
    }
}

/// Width of the key-signature glyph run (new accidentals and naturals) in
/// fixed staff spaces, using the same spacing as the old accidentals only
/// run (`keysigAccidentalDistance`).
pub(crate) fn key_width(next: i8, naturals: KeyNaturals) -> i32 {
    let mut glyphs = 0i32;
    let mut ink = 0i32;
    let accidentals = next.unsigned_abs().min(7) as i32;
    if accidentals > 0 {
        let name = if next > 0 {
            "accidentalSharp"
        } else {
            "accidentalFlat"
        };
        glyphs += accidentals;
        ink += accidentals * crate::atoms::glyph_width(name);
    }
    let natural_count = i32::from(naturals.count());
    if natural_count > 0 {
        glyphs += natural_count;
        ink += natural_count * crate::atoms::glyph_width("accidentalNatural");
    }
    if glyphs == 0 {
        0
    } else {
        ink + (glyphs - 1) * KEYSIG_ACCIDENTAL_DISTANCE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(style: KeySigNatural) -> Rule {
        Rule {
            style,
            show_changing: true,
        }
    }

    #[test]
    fn none_from_sharp_to_flat_draws_no_naturals() {
        let plan = rule(KeySigNatural::None).plan(1, -3);
        assert_eq!(plan, KeyNaturals::NONE);
    }

    #[test]
    fn none_to_c_draws_the_naturals_of_the_previous_key() {
        let plan = rule(KeySigNatural::None).plan(4, 0);
        assert_eq!(plan.bits, 0b1111);
        assert_eq!(plan.count(), 4);
        assert!(!plan.before);
        let flats = rule(KeySigNatural::None).plan(-3, 0);
        assert_eq!(flats.bits, 0b111);
        assert_eq!(flats.count(), 3);
    }

    #[test]
    fn before_puts_the_remaining_naturals_first() {
        let plan = rule(KeySigNatural::Before).plan(3, 1);
        assert_eq!(plan.bits, 0b110);
        assert_eq!(plan.count(), 2);
        assert!(plan.before);
    }

    #[test]
    fn after_keeps_the_naturals_last_for_the_same_sign() {
        let plan = rule(KeySigNatural::After).plan(3, 1);
        assert_eq!(plan.bits, 0b110);
        assert_eq!(plan.count(), 2);
        assert!(!plan.before);
    }

    #[test]
    fn after_still_puts_naturals_first_when_the_sign_changes() {
        let plan = rule(KeySigNatural::After).plan(4, -2);
        assert_eq!(plan.bits, 0b1111);
        assert_eq!(plan.count(), 4);
        assert!(plan.before);
    }
}
