// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read400/tread.cpp` (`Box`, `HBox`) de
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

//! `<HBox>` of MuseScore 3.x (and adapted 2.x) files.

use scoretk_core::model::HorizontalFrame;

use super::xml::Node;

/// Reads an `<HBox>` standing before the model measure `measure`.
// Port of `TRead::readProperties(Box*)` and `TRead::read(HBox*)`.
pub(super) fn read_hbox(node: &Node, measure: usize) -> HorizontalFrame {
    let mut frame = HorizontalFrame {
        measure,
        ..HorizontalFrame::default()
    };
    for child in node.children() {
        let value = || child.trimmed_text().parse::<f64>().ok();
        match child.name() {
            "width" => frame.width = value().unwrap_or(frame.width),
            "topGap" => frame.top_gap = value().unwrap_or(frame.top_gap),
            "bottomGap" => frame.bottom_gap = value().unwrap_or(frame.bottom_gap),
            "createSystemHeader" => frame.create_system_header = child.trimmed_text() != "0",
            "LayoutBreak" => match child
                .child("subtype")
                .map(|subtype| subtype.trimmed_text())
                .unwrap_or_default()
                .as_ref()
            {
                "line" => frame.line_break = true,
                "page" => frame.page_break = true,
                "section" => frame.section_break = true,
                _ => {}
            },
            _ => {}
        }
    }
    frame
}
