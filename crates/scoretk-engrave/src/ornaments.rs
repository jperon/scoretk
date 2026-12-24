// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp` (`layoutOrnament`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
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

//! What is proper to chord ornaments: their symbol and the small accidentals
//! above and below it. An ornament is an articulation in MuseScore, so the
//! placement itself is that of `articulations.rs`.

use scoretk_core::model::{Ornament, OrnamentType, Placement};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed};

use crate::atoms::accidental_name;
use crate::grace::scaled;
use crate::style::SP;

/// `ornamentAccidentalMag` (`tlayout.cpp:4190`), in percent.
const ACCIDENTAL_MAG_PERCENT: i32 = 60;
/// `vertMargin` 0.35 sp (`tlayout.cpp:4189`).
pub(crate) const ACCIDENTAL_MARGIN: i32 = SP * 35 / 100;

/// The magnitude of an ornament's accidental under the magnitude `mag`.
pub(crate) const fn accidental_mag(mag: i32) -> i32 {
    mag * ACCIDENTAL_MAG_PERCENT / 100
}

/// The SMuFL symbol of an ornament, `None` when the music font has none for it
/// (the prall variants and the slide of MuseScore are not in Leland).
pub(crate) fn glyph_name(kind: &OrnamentType) -> Option<&'static str> {
    use OrnamentType as T;
    let name = match kind {
        T::TrillMark => "ornamentTrill",
        T::Turn => "ornamentTurn",
        T::InvertedTurn => "ornamentTurnInverted",
        T::TurnSlash => "ornamentTurnSlash",
        T::VerticalTurn => "ornamentTurnUp",
        T::InvertedVerticalTurn => "ornamentTurnUpS",
        T::Mordent => "ornamentMordent",
        T::InvertedMordent => "ornamentShortTrill",
        T::InvertedMordentLong => "ornamentTremblement",
        T::Haydn => "ornamentHaydn",
        T::Other(name) if name.starts_with("ornament") => name,
        _ => return None,
    };
    glyph(name).map(|g| g.name)
}

/// The accidentals shown with an ornament, `[above, below]`.
pub(crate) fn accidental_names(ornament: &Ornament) -> [Option<&'static str>; 2] {
    [Placement::Above, Placement::Below].map(|side| {
        ornament
            .accidentals
            .iter()
            .find(|a| a.placement == side && a.accidental.visible)
            .and_then(|a| accidental_name(a.accidental.kind))
    })
}

/// One accidental of an ornament, its origin relative to the ornament's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SignAccidental {
    pub glyph: u16,
    pub x: i32,
    pub y: i32,
    /// Ink box, `(left, top, right, bottom)`.
    pub ink: (i32, i32, i32, i32),
}

/// Centres each accidental on the ornament symbol, `ACCIDENTAL_MARGIN` away
/// from it. `width`, `top` and `bottom` are the symbol's box around its
/// origin, `own` the magnitude of the chord.
///
/// // Port of `TLayout::layoutOrnament` (`tlayout.cpp:4192-4214`).
pub(crate) fn place_accidentals(
    names: [Option<&'static str>; 2],
    (width, top, bottom): (i32, i32, i32),
    own: i32,
) -> [Option<SignAccidental>; 2] {
    [0, 1].map(|side| {
        let name = names[side]?;
        let bbox = glyph(name)?.bbox;
        let at = |v| accidental_mag(scaled(units_to_fixed(v), own));
        let [left, low, right, high] = [at(bbox[0]), at(bbox[1]), at(bbox[2]), at(bbox[3])];
        let x = (width - (right - left)) / 2;
        let y = if side == 0 {
            top - ACCIDENTAL_MARGIN + low
        } else {
            bottom + ACCIDENTAL_MARGIN + high
        };
        Some(SignAccidental {
            glyph: glyph_index(name)?,
            x,
            y,
            ink: (x + left, y - high, x + right, y - low),
        })
    })
}
