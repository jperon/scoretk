// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/engraving/dom/clef.cpp:49-93` (`ClefInfo::clefTable`) et
// de `src/engraving/rendering/score/tlayout.cpp:1694-1724` (`TLayout::layout
// (Clef*)`) de MuseScore Studio, Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Vertical geometry of the fifteen `ClefType` glyphs: the staff line their
//! origin sits on, and the fourteen key-signature accidental lines.
//!
//! This is the `line` and `lines[14]` columns of `ClefInfo::clefTable`
//! (`engraving/dom/clef.cpp:51-92`), indexed by the pivot model's `ClefType`.
//! MuseScore only uses these numbers in `TLayout::layout(Clef*)` and
//! `TLayout::layout(KeySig*)`; keeping them in one table avoids the former
//! hardcoded treble row that moved every clef to the middle line.
//!
//! `lines` is in half-line steps from the top staff line (top line = 0,
//! bottom line = 8): the first seven entries are the sharp order, the last
//! seven the flat order. `tdraw.cpp:2106-2113` multiplies them by
//! `spatium * lineDistance / 2`, i.e. one half space on the default staff.

use scoretk_core::model::ClefType;

/// One row of `ClefInfo::clefTable` (`clef.cpp:49-93`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClefInfo {
    /// Line 1..5 from the bottom where the glyph origin sits
    /// (`clef.cpp:49` column `line`).
    pub line: i32,
    /// Seven sharp lines then seven flat lines, in half-space units from the
    /// top line (`clef.cpp:50` column `lines`).
    pub lines: [i8; 14],
}

// `clef.cpp:51-58`: the G family; G_1 is the one-line G clef.
const G: ClefInfo = ClefInfo {
    line: 2,
    lines: [0, 3, -1, 2, 5, 1, 4, 4, 1, 5, 2, 6, 3, 7],
};
const G1: ClefInfo = ClefInfo {
    line: 1,
    lines: [2, 5, 1, 4, 7, 3, 6, 6, 3, 7, 4, 8, 5, 9],
};

// `clef.cpp:60-64`.
const C1: ClefInfo = ClefInfo {
    line: 1,
    lines: [5, 1, 4, 0, 3, -1, 2, 2, 6, 3, 7, 4, 8, 5],
};
const C2: ClefInfo = ClefInfo {
    line: 2,
    lines: [3, 6, 2, 5, 1, 4, 0, 0, 4, 1, 5, 2, 6, 3],
};
const C3: ClefInfo = ClefInfo {
    line: 3,
    lines: [1, 4, 0, 3, 6, 2, 5, 5, 2, 6, 3, 7, 4, 8],
};
const C4: ClefInfo = ClefInfo {
    line: 4,
    lines: [6, 2, 5, 1, 4, 0, 3, 3, 0, 4, 1, 5, 2, 6],
};
const C5: ClefInfo = ClefInfo {
    line: 5,
    lines: [4, 0, 3, -1, 2, 5, 1, 1, 5, 2, 6, 3, 7, 4],
};

// `clef.cpp:73-81`: the F family; the baritone and sub-bass clefs are
// `F_B`/`F_C` (line 3 and line 5).
const F: ClefInfo = ClefInfo {
    line: 4,
    lines: [2, 5, 1, 4, 7, 3, 6, 6, 3, 7, 4, 8, 5, 9],
};
const F_BARITONE: ClefInfo = ClefInfo {
    line: 3,
    lines: [4, 0, 3, -1, 2, 5, 1, 1, 5, 2, 6, 3, 7, 4],
};
const F_SUBBASS: ClefInfo = ClefInfo {
    line: 5,
    lines: [0, 3, -1, 2, 5, 1, 4, 4, 1, 5, 2, 6, 3, 7],
};

/// The row of `clefTable` for a pivot-model `ClefType`.
///
/// The percussion and tablature rows exist in `clef.cpp:83-89` but are
/// overridden vertically by `TLayout::layout(Clef*)` (see [`origin_line`]);
/// their key-signature lines are the G row there.
pub(crate) fn info(clef: ClefType) -> ClefInfo {
    match clef {
        ClefType::G
        | ClefType::G8Vb
        | ClefType::G8Va
        | ClefType::G15Mb
        | ClefType::G15Ma
        | ClefType::Perc
        | ClefType::Perc2
        | ClefType::Tab
        | ClefType::Tab4
        | ClefType::TabSerif
        | ClefType::Tab4Serif
        | ClefType::Invalid => G,
        ClefType::G1 => G1,
        ClefType::C1 => C1,
        ClefType::C2 => C2,
        ClefType::C3 => C3,
        ClefType::C4 => C4,
        ClefType::C5 => C5,
        ClefType::F | ClefType::F8Vb | ClefType::F8Va | ClefType::F15Mb | ClefType::F15Ma => F,
        ClefType::FBaritone => F_BARITONE,
        ClefType::FSubbass => F_SUBBASS,
    }
}

/// The seven sharp then seven flat lines of `ClefInfo::lines(clef)`
/// (`clef.cpp:51-92`), in half-space steps from the top line.
pub(crate) fn key_signature_lines(clef: ClefType) -> [i8; 14] {
    info(clef).lines
}

/// Staff line (1..5 from the bottom) the clef glyph origin sits on.
///
/// // Port of `tlayout.cpp:1694-1724`: the table's `line` is used for pitched
/// clefs, while percussion and tablature clefs are centred on the staff
/// (`yoff = lineDist * (lines - 1) * .5`, i.e. line 3 of a five-line staff).
pub(crate) fn origin_line(clef: ClefType) -> i32 {
    match clef {
        ClefType::Perc
        | ClefType::Perc2
        | ClefType::Tab
        | ClefType::Tab4
        | ClefType::TabSerif
        | ClefType::Tab4Serif => 3,
        _ => info(clef).line,
    }
}

/// Vertical offset of the clef glyph origin from the top staff line, in fixed
/// 1/1024 staff spaces.
///
/// // Port of `tlayout.cpp:1696-1727`: `yoff = lineDist * (5 - line)` and
/// `pos.y = yoff * spatium`; `lineDist` is 1.0 on the five-line staff this
/// engraver lays out, so the offset is `(5 - line) * spatium`.
pub(crate) fn origin_offset(clef: ClefType, spatium: i32) -> i32 {
    (5 - origin_line(clef)) * spatium
}
