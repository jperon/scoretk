// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Text sizes of the `\\header` fields, shared by the reader and the writer.
//!
//! LilyPond sets its text at `11 pt × staff size / 20 pt`
//! (`layout-set-absolute-staff-size-in-module`, `scm/lily/paper.scm`), that is
//! 2.2 staff spaces, and `bookTitleMarkup` (`ly/titling-init.ly`) shifts it by
//! font-size steps of a sixth of an octave (`magstep`,
//! `scm/lily/lily-library.scm`).

/// Text size of a `\\header` field without markup, in staff spaces.
const TEXT_SIZE_SP: f64 = 2.2;

/// Font-size step and weight of a `\\header` field in `titling-init.ly`:
/// `\\huge \\larger \\larger \\bold` for the title, `\\large \\bold` for the
/// subtitle and the instrument, `\\smaller \\bold` for the subsubtitle, the
/// plain text font for the others.
pub fn header_style(field: &str) -> (i32, bool) {
    match field {
        "title" => (4, true),
        "subtitle" | "instrument" => (1, true),
        "subsubtitle" => (-1, true),
        _ => (0, false),
    }
}

/// Size in points (1/72 inch) of the text at font-size `step` on a staff whose
/// space is `spatium_mm`.
pub fn header_text_size_pt(step: i32, spatium_mm: f64) -> f64 {
    TEXT_SIZE_SP * (f64::from(step) / 6.0).exp2() * spatium_mm * 72.0 / 25.4
}
