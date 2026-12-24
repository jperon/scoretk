// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/write/staffwrite.cpp` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026 :
// écriture des parties, des portées, des cadres et des crédits.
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

//! Parties, portées, cadres et crédits.
//!
//! Les déclarations (`<Part>`) précèdent la musique (`<Staff id="…">`), comme
//! dans un `.mscx` de MuseScore ; les cadres de titre (`<VBox>`) et de texte
//! (`<TBox>`) sont des enfants de la première portée.

use scoretk_core::model::{
    Clef, Credit, CreditStyle, Part, Placement, ScoreMetadata, StaffBracket, StyleSettings,
};

use crate::text::{markup, number};
use crate::write::context::WriteContext;
use crate::write::measurewrite::write_measure;
use crate::write::stylewrite::write_style_properties;
use crate::write::twrite::write_instrument;
use crate::write::vframewrite;
use crate::xmlwriter::XmlWriter;

/// Écrit le `<Style>` de la partition.
pub(crate) fn write_style(xml: &mut XmlWriter, style: &StyleSettings) {
    xml.start_element("Style", &[]);
    xml.tag("Spatium", &number(style.spatium_mm));
    xml.tag("pageWidth", &number(style.page_width_in));
    xml.tag("pageHeight", &number(style.page_height_in));
    xml.tag(
        "pageEvenLeftMargin",
        &number(style.page_even_left_margin_in),
    );
    xml.tag("pageOddLeftMargin", &number(style.page_odd_left_margin_in));
    xml.tag(
        "pageEvenRightMargin",
        &number(style.page_even_right_margin_in),
    );
    xml.tag(
        "pageOddRightMargin",
        &number(style.page_odd_right_margin_in),
    );
    xml.tag("pageEvenTopMargin", &number(style.page_even_top_margin_in));
    xml.tag("pageOddTopMargin", &number(style.page_odd_top_margin_in));
    xml.tag(
        "pageEvenBottomMargin",
        &number(style.page_even_bottom_margin_in),
    );
    xml.tag(
        "pageOddBottomMargin",
        &number(style.page_odd_bottom_margin_in),
    );
    xml.tag("pageTwosided", if style.page_two_sided { "1" } else { "0" });
    xml.tag("lyricsPlacement", placement_name(style.lyrics_placement));
    xml.tag("titleFontSize", &number(style.title_font_size));
    xml.tag("subtitleFontSize", &number(style.subtitle_font_size));
    xml.tag("composerFontSize", &number(style.composer_font_size));
    xml.tag("lyricistFontSize", &number(style.lyricist_font_size));
    xml.tag("lyricsOddFontSize", &number(style.lyrics_font_size));
    xml.tag(
        "lyricsOddFontSpatiumDependent",
        if style.lyrics_font_spatium_dependent {
            "1"
        } else {
            "0"
        },
    );
    xml.tag("frameFontSize", &number(style.frame_font_size));
    xml.tag(
        "instrumentExcerptFontSize",
        &number(style.instrument_excerpt_font_size),
    );
    xml.tag("footerFontSize", &number(style.footer_font_size));
    xml.tag("hairpinHeight", &number(style.hairpin_height_sp));
    xml.tag(
        "hideEmptyStaves",
        if style.hide_empty_staves { "1" } else { "0" },
    );
    xml.tag(
        "dontHideStavesInFirstSystem",
        if style.dont_hide_staves_in_first_system {
            "1"
        } else {
            "0"
        },
    );
    // `Sid::dynamicsHairpinsAboveForVocalStaves` (`style/styledef.cpp:758`,
    // default true): only the non-default value is written, as `MStyle::save`
    // does when optimising, and it sits after `dontHideStavesInFirstSystem`
    // and before the font sizes in the `styledef` order.
    if !style.dynamics_above_vocal_staves {
        xml.tag("dynamicsHairpinsAboveForVocalStaves", "0");
    }
    // `Sid::concertPitch` (`style/styledef.cpp:567`, défaut `false`) est écrit
    // dans `<Style>` par `MscWriter::writeStyleFile`
    // (`infrastructure/mscwriter.cpp:135`). Sans lui, MuseScore réouvre la
    // partition en hauteurs transposées.
    if style.concert_pitch {
        xml.tag("concertPitch", "1");
    }
    if style.create_multi_measure_rests {
        // `Sid::createMultiMeasureRests` (`style/styledef.cpp:571`) est lu par
        // le lecteur 4.x et conditionne la reconstruction des multi-repos par
        // `Measure::coveringMMRestOrThis` (`dom/measure.cpp:2899`).
        xml.tag("createMultiMeasureRests", "1");
    }
    // `Sid::minEmptyMeasures` (`style/styledef.cpp:572`, défaut 1 en 4.x, 2 en
    // 3.x) est écrit par `MscWriter::writeStyleFile` quand il diffère du
    // défaut ; sans lui, une partition 3.x rouverte en 4.70 perd la valeur.
    if style.min_empty_measures != StyleSettings::for_version(4).min_empty_measures {
        xml.tag("minEmptyMeasures", &style.min_empty_measures.to_string());
    }
    write_style_properties(xml, style);
    xml.end_element();
}

/// Nom MuseScore d'un placement.
fn placement_name(placement: Placement) -> &'static str {
    match placement {
        Placement::Above => "above",
        Placement::Below => "below",
    }
}

/// Écrit les `<metaTag>` des métadonnées.
///
/// L'ordre suit celui de MuseScore (alphabétique par nom) ; le lecteur les
/// affecte par nom, l'ordre n'a donc pas d'effet sur le modèle.
pub(crate) fn write_meta_tags(xml: &mut XmlWriter, metadata: &ScoreMetadata) {
    let tags = [
        ("arranger", metadata.arranger.as_str()),
        ("composer", metadata.composer.as_str()),
        ("copyright", metadata.copyright.as_str()),
        ("creationDate", metadata.creation_date.as_str()),
        ("lyricist", metadata.lyricist.as_str()),
        ("movementNumber", metadata.movement_number.as_str()),
        ("movementTitle", metadata.movement_title.as_str()),
        ("mscVersion", metadata.msc_version.as_str()),
        ("platform", metadata.platform.as_str()),
        ("poet", metadata.poet.as_str()),
        ("source", metadata.source.as_str()),
        ("subtitle", metadata.subtitle.as_str()),
        ("translator", metadata.translator.as_str()),
        ("workNumber", metadata.work_number.as_str()),
        ("workTitle", metadata.work_title.as_str()),
    ];
    for (name, value) in tags {
        // Tous les champs sont écrits, même vides : leur présence fixe la
        // valeur lue (`platform` par défaut vaut `Linux`, un `<metaTag>`
        // présent mais vide vaut la chaîne vide).
        xml.tag_with("metaTag", &[("name", name)], value);
    }
}

/// Écrit les déclarations de parties et de portées (`<Part>`).
pub(crate) fn write_parts(xml: &mut XmlWriter, ctx: &WriteContext<'_>) {
    for (index, part) in ctx.score.parts.iter().enumerate() {
        write_part(xml, ctx, index, part);
    }
}

/// Écrit une partie et ses portées déclarées.
fn write_part(xml: &mut XmlWriter, ctx: &WriteContext<'_>, index: usize, part: &Part) {
    let id = (index + 1).to_string();
    xml.start_element("Part", &[("id", &id)]);
    if !part.name.is_empty() {
        xml.tag("trackName", &part.name);
    }
    if !part.long_name.is_empty() {
        xml.tag("name", &part.long_name);
    }
    if !part.short_name.is_empty() {
        xml.tag("shortName", &part.short_name);
    }
    write_instrument(xml, &part.instrument);
    for staff_id in &part.staves {
        let staff = ctx.score.staff(*staff_id);
        let id = (staff_id.index() + 1).to_string();
        xml.start_element("Staff", &[("id", &id)]);
        xml.start_element("StaffType", &[("group", "pitched")]);
        xml.tag("name", staff_type_name(staff.lines));
        xml.end_element();
        if staff.bar_line_span {
            xml.tag("barLineSpan", "1");
        }
        // `TWrite::write(Staff*)` (`write/twrite.cpp:2945-2947`) n'écrit
        // `<isStaffVisible>` que pour une portée invisible ; la valeur est 0.
        if !staff.visible {
            xml.tag("isStaffVisible", "0");
        }
        write_default_clef(xml, staff.default_clef);
        for bracket in &staff.brackets {
            write_bracket(xml, bracket);
        }
        xml.end_element();
    }
    // `TWrite::writeProperties(const Part*)` (`write/twrite.cpp:2684-2686`) :
    // une partie masquée écrit `<show>0</show>` après ses portées.
    if !part.visible {
        xml.tag("show", "0");
    }
    xml.end_element();
}

/// Nom MuseScore d'un type de portée d'après son nombre de lignes.
fn staff_type_name(lines: u8) -> &'static str {
    match lines {
        1 => "perc1Line",
        2 => "perc2Line",
        3 => "perc3Line",
        4 => "perc4Line",
        _ => "stdNormal",
    }
}

/// Écrit la clef par défaut d'une portée.
fn write_default_clef(xml: &mut XmlWriter, clef: Clef) {
    if clef.concert == clef.transposed {
        xml.tag("defaultClef", crate::names::clef_type(clef.concert));
    } else {
        xml.tag("defaultConcertClef", crate::names::clef_type(clef.concert));
        xml.tag(
            "defaultTransposingClef",
            crate::names::clef_type(clef.transposed),
        );
    }
}

/// Écrit une accolade ou un crochet de portée.
fn write_bracket(xml: &mut XmlWriter, bracket: &StaffBracket) {
    let kind = bracket.kind.to_string();
    let span = bracket.span.to_string();
    let visible = if bracket.visible { "1" } else { "0" };
    xml.tag_empty(
        "bracket",
        &[("type", &kind), ("span", &span), ("visible", visible)],
    );
}

/// Écrit la musique d'une portée : cadres (première portée), puis mesures.
pub(crate) fn write_staff_music(xml: &mut XmlWriter, ctx: &WriteContext<'_>, staff_index: usize) {
    let id = (staff_index + 1).to_string();
    xml.start_element("Staff", &[("id", &id)]);
    let has_vertical_frames = !ctx.score.engraving.vertical_frames.is_empty();
    if staff_index == 0 {
        if has_vertical_frames {
            vframewrite::write_uncovered_credits(xml, ctx);
        } else {
            write_frames(xml, ctx);
        }
    }
    for measure_index in 0..ctx.score.measures.len() {
        if staff_index == 0 {
            if has_vertical_frames {
                vframewrite::write_frames_at_measure(xml, ctx, measure_index);
                vframewrite::write_uncovered_tboxes(xml, ctx, measure_index, Placement::Above);
            } else {
                // Cadres de texte placés au-dessus de la mesure.
                write_tboxes(xml, ctx, measure_index, Placement::Above);
            }
        }
        if staff_index == 0 {
            write_hboxes(xml, ctx, measure_index);
        }
        write_measure(xml, ctx, measure_index, staff_index);
        if staff_index == 0 {
            if has_vertical_frames {
                vframewrite::write_uncovered_tboxes(xml, ctx, measure_index, Placement::Below);
            } else {
                // Cadres placés au-dessous de la mesure.
                write_tboxes(xml, ctx, measure_index, Placement::Below);
            }
        }
    }
    if staff_index == 0 {
        if has_vertical_frames {
            vframewrite::write_frames_at_measure(xml, ctx, ctx.score.measures.len());
        }
        write_hboxes(xml, ctx, ctx.score.measures.len());
        if has_vertical_frames {
            vframewrite::write_page_padding(xml, ctx);
        } else {
            // Les sauts explicites portés par une mesure sont réécrits dans cette
            // mesure (`<LayoutBreak><subtype>page`>) : les décompter ici évite un
            // `<VBox>` de page en double, tout en conservant le numéro de page
            // des crédits lu par le lecteur.
            let in_measures = ctx
                .score
                .measures
                .iter()
                .filter(|measure| measure.page_break)
                .count()
                .saturating_add(
                    ctx.score
                        .engraving
                        .horizontal_frames
                        .iter()
                        .filter(|frame| frame.page_break)
                        .count(),
                )
                .min(u32::MAX as usize) as u32;
            let page_count = ctx
                .score
                .engraving
                .style
                .page_count
                .saturating_sub(in_measures)
                .max(1);
            write_page_count(xml, ctx, page_count);
        }
    }
    xml.end_element();
}

/// Écrit les cadres horizontaux (`<HBox>`) placés devant la mesure
/// `measure_index`.
// Portage de `TWrite::write(const HBox*)` (`engraving/rw/write/twrite.cpp`),
// modifié (réécrit en Rust) en 2026.
fn write_hboxes(xml: &mut XmlWriter, ctx: &WriteContext<'_>, measure_index: usize) {
    let frames = &ctx.score.engraving.horizontal_frames;
    for frame in frames.iter().filter(|frame| frame.measure == measure_index) {
        xml.start_element("HBox", &[]);
        xml.tag("width", &number(frame.width));
        if frame.top_gap != 0.0 {
            xml.tag("topGap", &number(frame.top_gap));
        }
        if frame.bottom_gap != 0.0 {
            xml.tag("bottomGap", &number(frame.bottom_gap));
        }
        if !frame.create_system_header {
            xml.tag("createSystemHeader", "0");
        }
        for (set, subtype) in [
            (frame.line_break, "line"),
            (frame.page_break, "page"),
            (frame.section_break, "section"),
        ] {
            if set {
                xml.start_element("LayoutBreak", &[]);
                xml.tag("subtype", subtype);
                if subtype == "section"
                    && ctx
                        .score
                        .measures
                        .get(measure_index)
                        .is_some_and(|next| next.section_keeps_numbering)
                {
                    xml.tag("startWithMeasureOne", "0");
                }
                xml.end_element();
            }
        }
        xml.end_element();
    }
}

/// Écrit les crédits (`<VBox>`) et les sauts de page qui les séparent.
fn write_frames(xml: &mut XmlWriter, ctx: &WriteContext<'_>) {
    let credits = &ctx.score.engraving.credits;
    let last_page = credits
        .iter()
        .map(|credit| credit.page.max(1))
        .max()
        .unwrap_or(1);
    for page in 1..=last_page {
        for credit in credits.iter().filter(|credit| credit.page.max(1) == page) {
            write_credit(xml, credit);
        }
        if page < last_page {
            write_page_break(xml);
        }
    }
    // Un saut de section devant la première mesure se porte sur un cadre.
    if ctx
        .score
        .measures
        .first()
        .is_some_and(|measure| measure.section_break_before)
    {
        xml.start_element("VBox", &[]);
        xml.start_element("LayoutBreak", &[]);
        xml.tag("subtype", "section");
        xml.end_element();
        xml.end_element();
    }
}

/// Écrit un crédit dans son cadre vertical.
pub(crate) fn write_credit(xml: &mut XmlWriter, credit: &Credit) {
    if credit.text.is_empty() {
        return;
    }
    xml.start_element("VBox", &[]);
    xml.tag("height", &number(credit.vbox_height));
    xml.start_element("Text", &[]);
    let style = credit_style_name(&credit.style);
    xml.tag("style", &style);
    xml.tag_raw("text", &markup(&credit.text));
    // `readVBox` ne lit que la première composante d'`<align>` : l'alignement
    // vertical reste celui du style.
    xml.tag("align", credit_justify_name(credit));
    xml.end_element();
    xml.end_element();
}

/// Nom MuseScore d'un alignement horizontal de crédit (`<align>`).
fn credit_justify_name(credit: &Credit) -> &'static str {
    match credit.justify {
        scoretk_core::model::CreditJustify::Left => "left",
        scoretk_core::model::CreditJustify::Center => "hcenter",
        scoretk_core::model::CreditJustify::Right => "right",
    }
}

/// Nom MuseScore d'un style de crédit.
pub(crate) fn credit_style_name(style: &CreditStyle) -> String {
    match style {
        CreditStyle::Title => "title".to_owned(),
        CreditStyle::Subtitle => "subtitle".to_owned(),
        CreditStyle::Composer => "composer".to_owned(),
        CreditStyle::Lyricist => "lyricist".to_owned(),
        CreditStyle::Other(name) => name.clone(),
    }
}

/// Écrit un cadre de texte (`<TBox>`) placé avant ou après une mesure.
fn write_tboxes(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    measure_index: usize,
    placement: Placement,
) {
    for text in &ctx.score.engraving.tbox_texts {
        if text.measure != measure_index || text.placement != placement {
            continue;
        }
        xml.start_element("TBox", &[]);
        xml.start_element("Text", &[]);
        if placement == Placement::Below {
            // `readTbox` reconnaît un cadre sous la mesure à son décalage
            // vertical positif, dans l'élément `<Text>`.
            xml.tag_empty("offset", &[("x", "0"), ("y", "1")]);
        }
        if let Some(size) = text.font_size {
            xml.tag("size", &number(size));
        }
        xml.tag_raw("text", &markup(&text.text));
        xml.end_element();
        xml.end_element();
    }
}

/// Écrit un cadre de saut de page (`<VBox><LayoutBreak>page`).
pub(crate) fn write_page_break(xml: &mut XmlWriter) {
    xml.start_element("VBox", &[]);
    xml.start_element("LayoutBreak", &[]);
    xml.tag("subtype", "page");
    xml.end_element();
    xml.end_element();
}

/// Complète le nombre de pages par des sauts vides jusqu'à `page_count`.
fn write_page_count(xml: &mut XmlWriter, ctx: &WriteContext<'_>, page_count: u32) {
    let credited_pages = ctx
        .score
        .engraving
        .credits
        .iter()
        .map(|credit| credit.page.max(1))
        .max()
        .unwrap_or(1);
    for _ in credited_pages..page_count {
        write_page_break(xml);
    }
}
