// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read206/read206.cpp` (`readStyle206`) et
// `engraving/compat/pageformat.cpp` (`readPageFormat206`) de MuseScore Studio,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! The `<Style>` elements that 2.x and older files write in their own way.

use scoretk_core::model::StyleSettings;

use super::xml::Node;

/// `<page-width>` and friends are in half points (`value * 0.5 / PPI` inches).
const UNITS_PER_INCH: f64 = 144.0;

/// Applies `node` if it is read differently before 3.x. Returns false for the
/// elements the common reader handles.
pub(crate) fn apply(style: &mut StyleSettings, node: &Node) -> bool {
    match node.name() {
        "page-layout" => apply_page_layout(style, node),
        // A bare distance, where 3.x writes a point.
        "lyricsDistance" => {
            let y = node.trimmed_text();
            style.set_value("lyricsPosBelow", &format!("0,{y}"));
        }
        // "No longer meaningful since it is now measured from skyline".
        "lyricsMinBottomDistance" => {}
        _ => return false,
    }
    true
}

fn inches(node: &Node) -> Option<f64> {
    node.trimmed_text()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v / UNITS_PER_INCH)
}

fn apply_page_layout(style: &mut StyleSettings, layout: &Node) {
    // The model keeps both side margins; MuseScore derives the printable width.
    let mut two_sided = style.page_two_sided;
    for child in layout.children() {
        match child.name() {
            "page-width" => {
                if let Some(v) = inches(child).filter(|v| *v > 0.0) {
                    style.page_width_in = v;
                }
            }
            "page-height" => {
                if let Some(v) = inches(child).filter(|v| *v > 0.0) {
                    style.page_height_in = v;
                }
            }
            "page-margins" => {
                let side = child.attr("type").unwrap_or("both");
                two_sided = matches!(side, "odd" | "even");
                let value = |name: &str| child.child(name).and_then(inches).unwrap_or(0.0);
                let left = value("left-margin");
                let right = value("right-margin");
                let top = value("top-margin");
                let bottom = value("bottom-margin");
                if matches!(side, "odd" | "both") {
                    style.page_odd_left_margin_in = left;
                    style.page_odd_right_margin_in = right;
                    style.page_odd_top_margin_in = top;
                    style.page_odd_bottom_margin_in = bottom;
                }
                if matches!(side, "even" | "both") {
                    style.page_even_left_margin_in = left;
                    style.page_even_right_margin_in = right;
                    style.page_even_top_margin_in = top;
                    style.page_even_bottom_margin_in = bottom;
                }
            }
            _ => {}
        }
    }
    style.page_two_sided = two_sided;
    let odd = style.page_width_in - style.page_odd_left_margin_in - style.page_odd_right_margin_in;
    let even =
        style.page_width_in - style.page_even_left_margin_in - style.page_even_right_margin_in;
    if odd.min(even) > 0.0 {
        style.page_printable_width_in = odd.min(even);
    }
}
