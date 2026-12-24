// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read410/tread.cpp:2113-2200` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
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

//! `<HBox>` of MuseScore 4.x/5.x files.

use scoretk_core::model::HorizontalFrame;

use super::dom::Element;

/// Reads an `<HBox>` standing before the model measure `measure`.
// Port of `TRead::read(HBox*)`, `TRead::readProperties(HBox*)` and
// `TRead::readProperties(Box*)`.
pub(super) fn read_hbox(element: &Element, measure: usize) -> HorizontalFrame {
    let number = |name: &str| {
        element
            .child(name)
            .and_then(|child| child.text().trim().parse::<f64>().ok())
    };
    let defaults = HorizontalFrame::default();
    let mut frame = HorizontalFrame {
        measure,
        width: number("width").unwrap_or(defaults.width),
        top_gap: number("topGap").unwrap_or(defaults.top_gap),
        bottom_gap: number("bottomGap").unwrap_or(defaults.bottom_gap),
        create_system_header: element
            .child("createSystemHeader")
            .is_none_or(|child| child.text().trim() != "0"),
        ..defaults
    };
    for layout_break in element.children_named("LayoutBreak") {
        match layout_break
            .child("subtype")
            .map(|subtype| subtype.text())
            .unwrap_or_default()
            .trim()
        {
            "line" => frame.line_break = true,
            "page" => frame.page_break = true,
            "section" => frame.section_break = true,
            _ => {}
        }
    }
    frame
}
