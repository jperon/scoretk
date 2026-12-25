// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of the bar line dimensions of `src/engraving/rendering/score/
// tlayout.cpp:979-1020` (`barLineWidth`) and `tdraw.cpp:715-870` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Stroke widths and gaps of the bar lines, from the score style.
//!
//! MuseScore reads them all from the style, so a file written by 3.x, whose
//! defaults differ (`data/styles/legacy-style-defaults-v*.mss`), has thinner
//! strokes and wider gaps than a 4.x one.

use scoretk_core::model::StyleSettings;

use crate::style::SP;

/// Bar line dimensions in 1/1024 staff spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarStyle {
    /// `Sid::barWidth`.
    pub thin: i32,
    /// `Sid::endBarWidth`.
    pub thick: i32,
    /// `Sid::doubleBarWidth`.
    pub double: i32,
    /// `Sid::doubleBarDistance`.
    pub double_distance: i32,
    /// `Sid::endBarDistance`.
    pub end_distance: i32,
    /// `Sid::repeatBarlineDotSeparation`.
    pub dot_distance: i32,
}

impl Default for BarStyle {
    fn default() -> Self {
        Self::from_style(&StyleSettings::default())
    }
}

impl BarStyle {
    /// Reads the six values from a score's [`StyleSettings`].
    pub fn from_style(style: &StyleSettings) -> Self {
        let fixed = |value: f64| (value * f64::from(SP)).round() as i32;
        Self {
            thin: fixed(style.bar_width_sp),
            thick: fixed(style.end_bar_width_sp),
            double: fixed(style.double_bar_width_sp),
            double_distance: fixed(style.double_bar_distance_sp),
            end_distance: fixed(style.end_bar_distance_sp),
            dot_distance: fixed(style.repeat_barline_dot_separation_sp),
        }
    }
}
