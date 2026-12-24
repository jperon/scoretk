// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read400/tread.cpp` (`Box`, `VBox`, `TBox`) de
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

//! `<VBox>` and `<TBox>` of MuseScore 3.x (and adapted 2.x) files, for
//! engraving.

use scoretk_core::model::{CreditJustify, FrameText, RichText, VerticalFrame, VerticalFrameKind};

use super::xml::Node;

/// Reads a `<VBox>` or `<TBox>` standing before the model measure `measure`.
// Port of `TRead::readProperties(Box*)` and `TRead::read(TBox*)`.
pub(super) fn read_frame(node: &Node, measure: usize) -> VerticalFrame {
    let mut frame = VerticalFrame {
        measure,
        ..VerticalFrame::default()
    };
    if node.name() == "TBox" {
        frame.kind = VerticalFrameKind::Text;
        // `TBox::propertyDefault(BOX_HEIGHT)` is 1_sp (`dom/box.cpp:1052-1060`).
        frame.height = 1.0;
    }
    for child in node.children() {
        let value = || child.trimmed_text().parse::<f64>().ok();
        match child.name() {
            "height" => frame.height = value().unwrap_or(frame.height),
            "topGap" => frame.top_gap = value(),
            "bottomGap" => frame.bottom_gap = value(),
            "leftMargin" => frame.left_margin = value().unwrap_or(0.0),
            "topMargin" => frame.top_margin = value().unwrap_or(0.0),
            "rightMargin" => frame.right_margin = value().unwrap_or(0.0),
            "bottomMargin" => frame.bottom_margin = value().unwrap_or(0.0),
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
            "Text" if frame.kind == VerticalFrameKind::Text => {
                let hidden = child.child("visible").and_then(Node::int_text) == Some(0);
                let markup = child
                    .child("text")
                    .map_or(String::new(), |text| text.inner_markup());
                let text = RichText::from_markup(&markup);
                if hidden || text.is_empty() {
                    continue;
                }
                let justify = child
                    .child("align")
                    .and_then(|align| {
                        let align = align.trimmed_text();
                        CreditJustify::from_name(align.split(',').next()?.trim())
                    })
                    .unwrap_or(CreditJustify::Left);
                // MuseScore 3.x `Frame` style is 12 pt (same default as
                // `read_tbox` in `read302/textlines.rs`).
                let font_size = child
                    .child("size")
                    .and_then(|size| size.trimmed_text().parse().ok())
                    .or(Some(12.0));
                frame.texts.push(FrameText {
                    text,
                    justify,
                    font_size,
                });
            }
            _ => {}
        }
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_text_frame() {
        let node = super::super::xml::parse(
            "<TBox><topGap>0.5</topGap><topMargin>1</topMargin>\
             <Text><style>Frame</style><text>abc</text></Text>\
             <LayoutBreak><subtype>page</subtype></LayoutBreak></TBox>",
        )
        .expect("XML");
        let frame = read_frame(&node, 3);
        assert_eq!(frame.kind, VerticalFrameKind::Text);
        assert_eq!(
            (frame.measure, frame.top_gap, frame.bottom_gap),
            (3, Some(0.5), None)
        );
        assert!(frame.page_break && !frame.line_break);
        assert_eq!(frame.top_margin, 1.0);
        assert_eq!(frame.texts[0].text.plain(), "abc");
    }
}
