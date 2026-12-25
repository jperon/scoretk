// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/measurelayout.cpp`
// (`MeasureLayout::setClefSegVisibility`, lignes 1751-1809) de MuseScore
// Studio 4.7.4, Copyright (C) MuseScore Limited and others, modifié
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

//! Whether an authored repeated clef is drawn.

use scoretk_core::model::Score;

/// Whether a repeated clef inside or at the end of a measure is drawn.
///
/// MuseScore's `MeasureLayout::setClefSegVisibility`
/// (`measurelayout.cpp:1751-1809`) never compares a clef with the previous
/// one: every authored `<Clef>` is drawn, even when it repeats the clef in
/// force. The project deliberately keeps suppressing the redundant clefs of
/// an imported MusicXML that rewrites `<attributes>` in every measure (commit
/// fed070f8, `empty_staff_headers.rs`), so the rule only applies to
/// partitions read by the MuseScore readers, which set
/// `Engraving::draw_repeated_clefs`; every other reader leaves it false.
pub(crate) fn draws_repeated_clef(score: &Score) -> bool {
    score.engraving.draw_repeated_clefs
}
