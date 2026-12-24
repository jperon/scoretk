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

//! `<VBox>` and `<TBox>` of MuseScore 4.x and later files, for engraving.

use scoretk_core::model::{CreditJustify, FrameText, RichText, VerticalFrame, VerticalFrameKind};

use super::dom::Element;

/// Reads a `<VBox>` or `<TBox>` standing before the model measure `measure`.
// Port of `TRead::readProperties(Box*)` and `TRead::read(TBox*)`.
pub(super) fn read_frame(element: &Element, measure: usize) -> VerticalFrame {
    let mut frame = VerticalFrame {
        measure,
        ..VerticalFrame::default()
    };
    if element.name == "TBox" {
        frame.kind = VerticalFrameKind::Text;
        // `TBox::propertyDefault(BOX_HEIGHT)` is 1_sp (`dom/box.cpp:1052-1060`).
        frame.height = 1.0;
    }
    for child in &element.children {
        let value = || child.text().trim().parse::<f64>().ok();
        match child.name.as_str() {
            "height" => frame.height = value().unwrap_or(frame.height),
            "topGap" => frame.top_gap = value(),
            "bottomGap" => frame.bottom_gap = value(),
            "leftMargin" => frame.left_margin = value().unwrap_or(0.0),
            "topMargin" => frame.top_margin = value().unwrap_or(0.0),
            "rightMargin" => frame.right_margin = value().unwrap_or(0.0),
            "bottomMargin" => frame.bottom_margin = value().unwrap_or(0.0),
            "LayoutBreak" => match child.child("subtype").map(|subtype| subtype.text()) {
                Some("line") => frame.line_break = true,
                Some("page") => frame.page_break = true,
                Some("section") => frame.section_break = true,
                _ => {}
            },
            "Text" if frame.kind == VerticalFrameKind::Text => {
                let hidden = child.child("visible").and_then(Element::int) == Some(0);
                let text = RichText::from_markup(
                    child
                        .child("text")
                        .map_or("", |text| text.raw_inner.as_str()),
                );
                if hidden || text.is_empty() {
                    continue;
                }
                let justify = child
                    .child("align")
                    .and_then(|align| {
                        CreditJustify::from_name(align.text().split(',').next()?.trim())
                    })
                    .unwrap_or(CreditJustify::Left);
                let font_size = child
                    .child("size")
                    .and_then(|size| size.text().trim().parse().ok());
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
    use crate::container::MscVersion;
    use scoretk_core::model::VerticalFrameKind;

    #[test]
    fn reads_the_frames_of_a_4x_score() {
        let mscx = r#"<museScore version="4.00"><Score><Division>480</Division>
            <Part><Staff id="1"/></Part><Staff id="1">
            <VBox><height>8</height><bottomGap>1</bottomGap>
            <Text><style>title</style><text>T</text></Text></VBox>
            <TBox><Text><style>frame</style><align>center,top</align>
            <text>abc</text></Text></TBox>
            <Measure><voice><Rest><durationType>measure</durationType>
            <duration>4/4</duration></Rest></voice></Measure></Staff></Score></museScore>"#;
        let score = super::super::read(mscx.as_bytes(), MscVersion::from_raw(400)).expect("score");
        let frames = &score.engraving.vertical_frames;
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].height, frames[0].bottom_gap), (8.0, Some(1.0)));
        assert_eq!((frames[0].first_credit, frames[0].credit_count), (0, 1));
        assert_eq!(frames[1].kind, VerticalFrameKind::Text);
        assert_eq!(frames[1].texts[0].text.plain(), "abc");
        assert_eq!(score.engraving.tbox_texts.len(), 1);
    }
}
