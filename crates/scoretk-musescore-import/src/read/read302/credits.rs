// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read302/read302.cpp` et
// `engraving/rw/read400/tread.cpp` de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! `<Style>` et textes de cadre (`<VBox>`) des fichiers 3.x.
//!
//! Portage partiel de `Read302::readStyle` (`engraving/rw/read302/read302.cpp`)
//! et de `TRead::read(Text*)` pour les `Text` d'un `VBox`, que
//! `ExportMusicXml::credits` exporte en `<credit>`.

use super::style_206;
use super::xml::Node;
use crate::container::MscVersion;
use scoretk_core::model::{
    AlignH, Credit, CreditJustify, CreditStyle, RichText, Score, StyleSettings,
};

/// Lit un `<Style>` 3.x et complète les valeurs par défaut de `version`.
pub(crate) fn read_style(node: &Node, origin: MscVersion) -> StyleSettings {
    let version = origin.as_u32();
    let mut style = StyleSettings::for_msc_version(version);
    let mut align_h: Option<AlignH> = None;
    let mut explicit_h: Option<AlignH> = None;
    for child in node.children() {
        if origin.major() <= 2 && style_206::apply(&mut style, child) {
            continue;
        }
        let name = child.name();
        // `measureNumberAlign` reaches placement only through the pre-4.60
        // compatibility (`style/style.cpp:656-664`,
        // `rw/compat/compatutils.cpp:970-983`).
        // `MStyle::read` (`style/style.cpp:599-600`): `<fretFrets>` is
        // skipped before 4.60.
        if name == "fretFrets" && version < 460 {
            continue;
        }
        if name == "measureNumberAlign" {
            if version < 460 {
                align_h = AlignH::from_align_value(&child.text());
            }
            continue;
        }
        // Before 4.60 `measureNumberPosition` is overwritten from
        // `measureNumberAlign`; from 4.60 on it does not touch placement.
        if name == "measureNumberPosition" {
            continue;
        }
        // Pre-4.6 `measureNumberHPlacement` was a `PlacementH` integer and a
        // non-left value disabled `measureNumberAlignToBarline`
        // (`style/style.cpp:601-612`).
        if name == "measureNumberHPlacement" && version < 460 {
            let align = match child.trimmed_text().parse::<u8>().unwrap_or(0) {
                0 => AlignH::Left,
                1 => AlignH::HCenter,
                _ => AlignH::Right,
            };
            style.measure_number_h_placement = align;
            if align != AlignH::Left {
                style.measure_number_align_to_barline = false;
            }
            explicit_h = Some(align);
            continue;
        }
        // Positions are points, written as attributes. Pre-4.4 compatibility
        // (`engraving/style/style.cpp:461-464`): `measureNumberOffset` was
        // `measureNumberPosAbove`; a pre-4.4 `measureNumberPosAbove` was a
        // typo for the MM rest range (not modelled).
        if version < 440 {
            if name == "measureNumberOffset" {
                if let Some(y) = child.attr("y") {
                    style.set_value("measureNumberPosAbove", &format!("0,{y}"));
                }
                continue;
            }
            if name == "measureNumberPosAbove" {
                continue;
            }
        }
        if version < 470 && name.contains("FrameRound") {
            if let Ok(raw) = child.trimmed_text().parse::<f64>() {
                style.set_value(
                    name,
                    &format!("{}", StyleSettings::convert_pre470_frame_radius(raw)),
                );
                continue;
            }
        }
        // `style/style.cpp:438-453`: before 4.30 slur widths apply to ties too.
        if version < 430 && matches!(name, "slurEndWidth" | "slurMidWidth") {
            style.set_value(name, &child.text());
            let tie = if name == "slurEndWidth" {
                "tieEndWidth"
            } else {
                "tieMidWidth"
            };
            style.set_value(tie, &child.text());
            continue;
        }
        match (name, child.attr("y")) {
            (
                name @ ("lyricsPosBelow"
                | "dynamicsPosAbove"
                | "dynamicsPosBelow"
                | "measureNumberPosAbove"
                | "measureNumberPosBelow"
                | "staffTextPosAbove"
                | "staffTextPosBelow"
                | "staffPosAbove"
                | "staffPosBelow"
                | "voltaPosAbove"),
                Some(y),
            ) => {
                style.set_value(name, &format!("0,{y}"));
            }
            ("voltaOffset", _) => {
                let x = child.attr("x").unwrap_or("0");
                let y = child.attr("y").unwrap_or("0");
                style.set_value("voltaOffset", &format!("{x},{y}"));
            }
            (
                name @ ("headerOffset" | "footerOffset" | "copyrightOffset" | "pageNumberOffset"),
                _,
            ) => {
                let x = child.attr("x").unwrap_or("0");
                let y = child.attr("y").unwrap_or("0");
                style.set_value(name, &format!("{x},{y}"));
            }
            (name, _) => style.set_value(name, &child.text()),
        }
    }
    // Compatibility after every key (`style/style.cpp:656-664`): for the
    // legacy defaults of v1/v2/v3 (`version <= 301`) `measureNumberAlign` is
    // `center,baseline`, so an absent/overridden align still centres the
    // number; from v3.02 on the default align is `left,baseline`.
    if version < 460 {
        let align_center = align_h.map_or(version <= 301, |align| align == AlignH::HCenter);
        if align_center {
            style.measure_number_h_placement = AlignH::HCenter;
        } else if align_h.is_some() {
            style.measure_number_h_placement = explicit_h.unwrap_or(AlignH::Left);
        }
    }
    // `rw/compat/compatutils.cpp:180-181` and `read114.cpp:3105-3108`.
    style.map_header_footer_styles();
    style.apply_legacy_page_number_rules(version);
    style
}

/// Vrai si l'élément porte un saut de page (`<LayoutBreak>` `page`).
pub(crate) fn page_break(node: &Node) -> bool {
    node.child("LayoutBreak").is_some_and(|layout_break| {
        layout_break
            .child("subtype")
            .is_some_and(|subtype| subtype.trimmed_text() == "page")
    })
}

/// Lit les textes d'un cadre vertical (`VBox`), exportés en `<credit>`.
pub(crate) fn read_vbox(score: &mut Score, node: &Node, page: u32) {
    let height = node
        .child("height")
        .map(|child| child.trimmed_text())
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(10.0);
    for text_node in node.children_named("Text") {
        if !visible(text_node) {
            continue;
        }
        let style = text_node
            .child("style")
            .map(|child| child.trimmed_text())
            .unwrap_or_default();
        let markup = text_node
            .child("text")
            .map_or(String::new(), |child| child.inner_markup());
        let text = RichText::from_markup(&markup);
        if text.is_empty() {
            continue;
        }
        let mut credit = Credit::new(text, CreditStyle::from_name(&style));
        credit.page = page;
        credit.vbox_height = height;
        // `<align>` ne fixe que l'alignement horizontal (`Pid::POSITION`),
        // l'alignement vertical reste celui du style.
        if let Some(align) = text_node.child("align").map(|child| child.trimmed_text()) {
            if let Some(horizontal) = align.split(',').next() {
                if let Some(justify) = CreditJustify::from_name(horizontal.trim()) {
                    credit.justify = justify;
                }
            }
        }
        score.add_credit(credit);
    }
}

/// Vrai si l'élément n'est pas marqué `<visible>0</visible>`.
fn visible(node: &Node) -> bool {
    !node
        .child("visible")
        .and_then(Node::int_text)
        .is_some_and(|value| value == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::{AlignH, CreditJustify, Placement};

    #[test]
    fn style_et_lyrics_placement_3x() {
        let node = super::super::xml::parse(
            "<Style><lyricsPlacement>above</lyricsPlacement><pageHeight>11</pageHeight></Style>",
        )
        .expect("XML");
        let style = read_style(&node, MscVersion::from_raw(302));
        assert_eq!(style.lyrics_placement, Placement::Above);
        assert!((style.page_height_in - 11.0).abs() < 1e-9);
    }

    #[test]
    fn saut_de_page_et_credit_de_vbox() {
        let node = super::super::xml::parse(
            "<VBox><height>18</height><Text><style>composer</style>\
              <text>Compositrice</text></Text></VBox>",
        )
        .expect("XML");
        let mut score = Score::new();
        read_vbox(&mut score, &node, 2);
        assert_eq!(score.engraving.credits.len(), 1);
        assert_eq!(score.engraving.credits[0].page, 2);
        assert!((score.engraving.credits[0].vbox_height - 18.0).abs() < 1e-9);
        assert_eq!(score.engraving.credits[0].justify, CreditJustify::Right);

        let break_node = super::super::xml::parse(
            "<VBox><LayoutBreak><subtype>page</subtype></LayoutBreak></VBox>",
        )
        .expect("XML");
        assert!(page_break(&break_node));
    }

    #[test]
    fn les_paroles_suivent_lyrics_placement() {
        use scoretk_core::model::SegmentItem;

        let read_placement = |style: &str| {
            let mscx = format!(
                r#"<museScore version="3.02"><Score><Division>480</Division>{style}
                <Part><Staff id="1"/></Part><Staff id="1"><Measure><voice><Chord>
                <durationType>quarter</durationType><Lyrics><text>Do</text></Lyrics>
                <Note><pitch>60</pitch></Note></Chord></voice></Measure></Staff></Score></museScore>"#
            );
            let score = super::super::read(mscx.as_bytes(), MscVersion::from_raw(302))
                .expect("partition lue");
            let placement = score
                .measures
                .iter()
                .flat_map(|measure| &measure.segments)
                .flat_map(|segment| segment.iter_elements())
                .find_map(|(_, item)| match item {
                    SegmentItem::ChordRest(chord_rest) => {
                        chord_rest.lyrics.first().map(|lyrics| lyrics.placement)
                    }
                    _ => None,
                })
                .expect("parole");
            placement
        };

        assert_eq!(read_placement(""), Placement::Below);
        assert_eq!(
            read_placement("<Style><lyricsPlacement>above</lyricsPlacement></Style>"),
            Placement::Above
        );
    }
    #[test]
    fn measure_number_align_des_fichiers_3x() {
        let style = |version: u32, body: &str| {
            let xml = format!("<Style>{body}</Style>");
            let node = super::super::xml::parse(&xml).expect("XML");
            read_style(&node, MscVersion::from_raw(version))
        };
        // Legacy v1/v2/v3 defaults are `measureNumberAlign` center,baseline
        // (`legacy-style-defaults-v3.mss:669`), converted to HPlacement
        // HCENTER by the pre-4.60 compatibility.
        let default_301 = style(301, "");
        assert_eq!(default_301.measure_number_h_placement, AlignH::HCenter);
        assert!(default_301.measure_number_align_to_barline);
        let default_302 = style(302, "");
        assert_eq!(default_302.measure_number_h_placement, AlignH::Left);
        let left = style(
            301,
            "<measureNumberAlign>left,baseline</measureNumberAlign>",
        );
        assert_eq!(left.measure_number_h_placement, AlignH::Left);
        let centered = style(
            302,
            "<measureNumberHPlacement>0</measureNumberHPlacement>\
             <measureNumberAlign>center,baseline</measureNumberAlign>",
        );
        assert_eq!(centered.measure_number_h_placement, AlignH::HCenter);
        assert!(centered.measure_number_align_to_barline);
    }
}
