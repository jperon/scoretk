// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/compat/readstyle.cpp` de MuseScore Studio,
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

//! Lecture du `<Style>` d'une partition 4.x.
//!
//! Portage partiel de `ReadStyle` (`engraving/rw/read400/readstyle.cpp`) : seules
//! les propriétés nécessaires à l'export MusicXML sont conservées (format de
//! page, marges, `lyricsPlacement` et tailles de police des crédits). Les
//! valeurs absentes gardent les défauts de MuseScore pour la version du
//! fichier.

use super::dom::Element;
use crate::container::MscVersion;
use scoretk_core::model::{AlignH, StyleSettings};

/// Applies one `<Style>` element on top of existing settings. MuseScore reads
/// `score_style.mss` *before* the `.mscx`, whose inline `<Style>` only
/// overrides the keys it contains (`MscLoader::read`, `rw/mscloader.cpp:86-94`).
pub(super) fn apply(element: &Element, style: &mut StyleSettings, version: MscVersion) {
    let raw_version = version.as_u32();
    let mut align_h: Option<AlignH> = None;
    let mut explicit_h: Option<AlignH> = None;
    for child in &element.children {
        // Positions are points, written as `x`/`y` attributes: `MStyle::readProperties`
        // (`engraving/style/style.cpp:151-156`, `P_TYPE::POINT`) reads both
        // attributes. `set_value` accepts the 3.x `x,y` text form and keeps
        // only `y`.
        let name = child.name.as_str();
        // `measureNumberAlign` only reaches horizontal placement through the
        // pre-4.60 compatibility (`style/style.cpp:656-664`,
        // `rw/compat/compatutils.cpp:970-983`); from 4.60 on it has no effect.
        // `MStyle::read` (`style/style.cpp:599-600`): `<fretFrets>` is
        // skipped before 4.60, so the 4.7.4 default (4) stays in force.
        if name == "fretFrets" && raw_version < 460 {
            continue;
        }
        if name == "measureNumberAlign" {
            if raw_version < 460 {
                align_h = AlignH::from_align_value(child.text());
            }
            continue;
        }
        // `measureNumberPosition` never sets placement directly: before 4.60
        // it is overwritten from `measureNumberAlign`, from 4.60 on it is an
        // independent text-alignment value.
        if name == "measureNumberPosition" {
            continue;
        }
        // Pre-4.6 `measureNumberHPlacement` was a `PlacementH` integer (0
        // left, 1 centre, 2 right); a non-left value disabled
        // `measureNumberAlignToBarline` (`style/style.cpp:601-612`).
        if name == "measureNumberHPlacement" && raw_version < 460 {
            let align = match child.text().trim().parse::<u8>().unwrap_or(0) {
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
        // Pre-4.4 compatibility (`engraving/style/style.cpp:461-464`):
        // `measureNumberOffset` was the old name of `measureNumberPosAbove`,
        // while a pre-4.4 `measureNumberPosAbove` was a typo for
        // `mmRestRangePosAbove` (not modelled).
        if raw_version < 440 {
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
        if raw_version < 470 && name.contains("FrameRound") {
            if let Ok(raw) = child.text().trim().parse::<f64>() {
                style.set_value(
                    name,
                    &format!("{}", StyleSettings::convert_pre470_frame_radius(raw)),
                );
                continue;
            }
        }
        // `style/style.cpp:438-453`: before 4.30 slur widths apply to ties too.
        if raw_version < 430 && matches!(name, "slurEndWidth" | "slurMidWidth") {
            style.set_value(name, child.text());
            let tie = if name == "slurEndWidth" {
                "tieEndWidth"
            } else {
                "tieMidWidth"
            };
            style.set_value(tie, child.text());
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
            (name, _) => style.set_value(name, child.text()),
        }
    }
    // Compatibility runs after every key (`style/style.cpp:656-664`):
    // `measureNumberPosition` takes `measureNumberAlign`'s horizontal value,
    // and when that is HCENTER, `measureNumberHPlacement` becomes HCENTER
    // while `measureNumberAlignToBarline` is left untouched.
    if raw_version < 460 {
        match align_h {
            Some(AlignH::HCenter) => style.measure_number_h_placement = AlignH::HCenter,
            Some(_) => {
                style.measure_number_h_placement = explicit_h.unwrap_or(AlignH::Left);
            }
            None => {}
        }
    }
    // `rw/compat/compatutils.cpp:180-181`: pre-4.4 scores map the
    // copyright/page-number text styles from the header/footer styles.
    if raw_version < 440 {
        style.map_header_footer_styles();
    }
    // `MStyle::read` (`engraving/style/style.cpp:695-699`): chord ties default
    // to INSIDE before 4.2, after every style key has been read.
    if raw_version < 420 {
        style.tie_placement_chord = scoretk_core::model::TiePlacement::Inside;
    }
}

/// Lit un `<Style>` 4.x et complète les valeurs par défaut de `version`.
#[cfg(test)]
pub(super) fn read(element: &Element, version: MscVersion) -> StyleSettings {
    let mut style = StyleSettings::for_msc_version(version.as_u32());
    apply(element, &mut style, version);
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::read4xx::dom;
    use scoretk_core::model::{AlignH, Placement};

    #[test]
    fn lyrics_placement_du_style_ou_defaut() {
        let without = dom::parse(b"<Score></Score>").expect("XML");
        assert_eq!(
            read(&without, MscVersion::from_raw(400)).lyrics_placement,
            Placement::Below
        );

        let with = dom::parse(
            b"<Score><Style><lyricsPlacement>above</lyricsPlacement>\
              <pageWidth>8.5</pageWidth></Style></Score>",
        )
        .expect("XML");
        let style = read(
            with.child("Style").expect("Style"),
            MscVersion::from_raw(400),
        );
        assert_eq!(style.lyrics_placement, Placement::Above);
        assert!((style.page_width_in - 8.5).abs() < 1e-9);
    }

    #[test]
    fn les_points_de_style_sont_lus_depuis_les_attributs() {
        let with = dom::parse(
            b"<Score><Style>\
              <lyricsPosBelow x=\"0\" y=\"2.5\"/>\
              <dynamicsPosAbove x=\"0\" y=\"-2\"/>\
              <dynamicsPosBelow x=\"0\" y=\"3.5\"/>\
              <voltaPosAbove x=\"0\" y=\"-2.5\"/>\
              <voltaOffset x=\"0.5\" y=\"1.9\"/>\
            </Style></Score>",
        )
        .expect("XML");
        let style = read(
            with.child("Style").expect("Style"),
            MscVersion::from_raw(470),
        );
        assert!((style.lyrics_pos_below_sp - 2.5).abs() < 1e-9);
        assert!((style.dynamics_pos_above_sp - -2.0).abs() < 1e-9);
        assert!((style.dynamics_pos_below_sp - 3.5).abs() < 1e-9);
        assert!((style.volta_pos_above_sp - -2.5).abs() < 1e-9);
        assert!((style.volta_offset_x_sp - 0.5).abs() < 1e-9);
        assert!((style.volta_offset_y_sp - 1.9).abs() < 1e-9);
    }

    #[test]
    fn les_paroles_suivent_lyrics_placement() {
        use scoretk_core::model::SegmentItem;

        let read_placement = |style: &str| {
            let mscx = format!(
                r#"<museScore version="4.00"><Score>{style}<Part><Staff id="1"/></Part>
                <Staff id="1"><Measure><voice><Chord>
                <durationType>quarter</durationType><Lyrics><text>Do</text></Lyrics>
                <Note><pitch>60</pitch></Note></Chord></voice></Measure></Staff></Score></museScore>"#
            );
            let score = crate::read::read4xx::read(mscx.as_bytes(), MscVersion::from_raw(400))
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

        // Sans <placement> ni style : below, la valeur de lyricsPlacement.
        assert_eq!(read_placement(""), Placement::Below);
        // Style surchargé : above.
        assert_eq!(
            read_placement("<Style><lyricsPlacement>above</lyricsPlacement></Style>"),
            Placement::Above
        );
        // MuseScore 4 écrit `PlacementV` en entier : 0 = above, 1 = below.
        assert_eq!(
            read_placement("<Style><lyricsPlacement>1</lyricsPlacement></Style>"),
            Placement::Below
        );
        assert_eq!(
            read_placement("<Style><lyricsPlacement>0</lyricsPlacement></Style>"),
            Placement::Above
        );
    }
    #[test]
    fn slur_widths_copy_to_tie_widths_before_430() {
        let style = |version: u32, body: &str| {
            let xml = format!("<Score><Style>{body}</Style></Score>");
            let doc = dom::parse(xml.as_bytes()).expect("XML");
            read(
                doc.child("Style").expect("Style"),
                MscVersion::from_raw(version),
            )
        };
        // `style/style.cpp:438-453`: pre-4.30 slur keys set both widths.
        let old = style(
            400,
            "<slurEndWidth>0.1</slurEndWidth><slurMidWidth>0.3</slurMidWidth>",
        );
        assert!((old.slur_end_width_sp - 0.1).abs() < 1e-9);
        assert!((old.tie_end_width_sp - 0.1).abs() < 1e-9);
        assert!((old.slur_mid_width_sp - 0.3).abs() < 1e-9);
        assert!((old.tie_mid_width_sp - 0.3).abs() < 1e-9);
        // From 4.30 they are independent.
        let recent = style(430, "<slurEndWidth>0.1</slurEndWidth>");
        assert!((recent.slur_end_width_sp - 0.1).abs() < 1e-9);
        assert!((recent.tie_end_width_sp - 0.05).abs() < 1e-9);
    }

    #[test]
    fn measure_number_align_before_460_centres_the_placement() {
        let style = |version: u32, body: &str| {
            let xml = format!("<Score><Style>{body}</Style></Score>");
            let doc = dom::parse(xml.as_bytes()).expect("XML");
            read(
                doc.child("Style").expect("Style"),
                MscVersion::from_raw(version),
            )
        };
        // `measureNumberAlign` becomes `measureNumberPosition`, then
        // HCENTER sets `measureNumberHPlacement` (`style/style.cpp:656-664`).
        let centered = style(
            400,
            "<measureNumberAlign>center,baseline</measureNumberAlign>",
        );
        assert_eq!(centered.measure_number_h_placement, AlignH::HCenter);
        assert!(centered.measure_number_align_to_barline);
        // Compatibility runs after all keys, so it overrides a legacy
        // `measureNumberHPlacement` read earlier.
        let overridden = style(
            400,
            "<measureNumberHPlacement>0</measureNumberHPlacement>\
             <measureNumberAlign>center,baseline</measureNumberAlign>",
        );
        assert_eq!(overridden.measure_number_h_placement, AlignH::HCenter);
        assert!(overridden.measure_number_align_to_barline);
        let left = style(
            450,
            "<measureNumberAlign>left,baseline</measureNumberAlign>",
        );
        assert_eq!(left.measure_number_h_placement, AlignH::Left);
        // From 4.60 neither `measureNumberAlign` nor `measureNumberPosition`
        // changes the placement.
        let recent = style(
            460,
            "<measureNumberAlign>center,baseline</measureNumberAlign>\
             <measureNumberPosition>center</measureNumberPosition>",
        );
        assert_eq!(recent.measure_number_h_placement, AlignH::Left);
        let recent_position = style(470, "<measureNumberPosition>center</measureNumberPosition>");
        assert_eq!(recent_position.measure_number_h_placement, AlignH::Left);
        let recent_h = style(
            470,
            "<measureNumberHPlacement>center</measureNumberHPlacement>",
        );
        assert_eq!(recent_h.measure_number_h_placement, AlignH::HCenter);
    }
}
