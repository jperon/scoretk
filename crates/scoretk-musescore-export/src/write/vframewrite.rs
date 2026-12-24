// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/write/twrite.cpp` (`TWrite::write(const Box*)`,
// `TWrite::writeProperties(const Box*)`, `TWrite::write(const VBox*)`,
// `TWrite::write(const TBox*)`, `TWrite::write(const LayoutBreak*)`,
// `TWrite::write(const Text*)`, `TWrite::writeProperties(const TextBase*)`),
// de `engraving/dom/box.cpp` (`Box::propertyDefault`,
// `TBox::propertyDefault`) et de `engraving/types/typesconv.cpp` (`Align`)
// de MuseScore Studio, Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Vertical (`<VBox>`) and text (`<TBox>`) frames written from
//! `Engraving::vertical_frames`.
//!
//! `TWrite::write(const Box*)` (`engraving/rw/write/twrite.cpp:837-869`)
//! writes the box properties in a fixed order, then its children (`Text`,
//! `LayoutBreak`). Defaults are omitted by `writeProperty`
//! (`twrite.cpp:397-447`) through `XmlWriter::tagProperty`
//! (`rw/xmlwriter.cpp:101-146`); `BOX_HEIGHT` is forced for a `VBox`
//! (`twrite.cpp:858`).
//!
//! The model keeps the frames, their credits (`Engraving::credits`), their
//! text (`Engraving::tbox_texts`) and their breaks separately: this module
//! writes each frame once and skips the legacy copies that a frame already
//! carries.

use scoretk_core::model::{
    Credit, CreditJustify, CreditValign, FrameText, Placement, Score, TboxText, VerticalFrame,
    VerticalFrameKind,
};

use crate::text::{markup, number};
use crate::write::context::WriteContext;
use crate::write::staffwrite::{credit_style_name, write_credit, write_page_break};
use crate::xmlwriter::XmlWriter;

/// The `TBox` height default (`TBox::propertyDefault`, `dom/box.cpp:1052-1060`):
/// `1_sp`. The `VBox` default is `10_sp` (`VBox::propertyDefault`,
/// `dom/box.cpp:651-653`) but its height is forced on writing (`twrite.cpp:858`).
const TBOX_DEFAULT_HEIGHT: f64 = 1.0;

/// Writes the vertical and text frames standing before `measure_index`.
pub(crate) fn write_frames_at_measure(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    measure_index: usize,
) {
    if ctx.score.engraving.vertical_frames.is_empty() {
        return;
    }
    let pairs = frame_tbox_pairs(ctx.score);
    for (frame_index, frame) in ctx.score.engraving.vertical_frames.iter().enumerate() {
        if frame.measure != measure_index {
            continue;
        }
        write_frame(xml, ctx, frame, pairs.get(frame_index).copied().flatten());
    }
}

/// Writes one `<VBox>` or `<TBox>`.
fn write_frame(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    frame: &VerticalFrame,
    paired_tbox: Option<usize>,
) {
    match frame.kind {
        // `TWrite::write(const VBox*)` (`twrite.cpp:884-887`) delegates to
        // `TWrite::write(const Box*)` (`twrite.cpp:837-842`).
        VerticalFrameKind::Vertical => {
            xml.start_element("VBox", &[]);
            write_box_properties(xml, ctx, frame);
            write_layout_breaks(xml, ctx, frame);
            let credits = &ctx.score.engraving.credits;
            let start = frame.first_credit.min(credits.len());
            let end = start.saturating_add(frame.credit_count).min(credits.len());
            for credit in &credits[start..end] {
                write_credit_text(xml, credit);
            }
            xml.end_element();
        }
        // `TWrite::write(const TBox*)` (`twrite.cpp:905-911`) writes the box
        // properties then its text (`TWrite::write(const Text*)`,
        // `twrite.cpp:3185-3193`).
        VerticalFrameKind::Text => {
            xml.start_element("TBox", &[]);
            write_box_properties(xml, ctx, frame);
            write_layout_breaks(xml, ctx, frame);
            let paired = paired_tbox.and_then(|index| ctx.score.engraving.tbox_texts.get(index));
            // `readTbox` (`read4xx/textlines.rs` porting `tboxTextAsWords`)
            // places a frame below the previous measure when it carries a
            // page break or a positive vertical offset. The model keeps the
            // placement in `TboxText`: write the offset back when no page
            // break already carries it.
            let offset_below = paired.is_some_and(|text| text.placement == Placement::Below)
                && !(frame.page_break && frame.measure > 0);
            for (index, text) in frame.texts.iter().enumerate() {
                write_frame_text(xml, text, offset_below && index == 0);
            }
            xml.end_element();
        }
    }
}

/// Writes the `Box` properties in `TWrite::writeProperties(const Box*)`
/// order (`twrite.cpp:854-864`).
///
/// - `BOX_HEIGHT` (`height`): forced for a `VBox` (`twrite.cpp:858`), written
///   for a `TBox` only when different from its `1_sp` default
///   (`dom/box.cpp:1052-1060`).
/// - `BOX_WIDTH` (`width`): default `0` (`dom/box.cpp:251-253`), not modelled.
/// - `TOP_GAP` / `BOTTOM_GAP`: omitted when style-linked; the defaults are
///   `systemFrameDistance` / `frameSystemDistance` for a vertical box
///   (`dom/box.cpp:255-258`). `None` is the style-linked state, and an
///   explicit value equal to the style default is omitted as in the C++
///   (`rw/xmlwriter.cpp:101-105`).
/// - margins: default `0` (`dom/box.cpp:260-264`).
/// - `BOX_AUTOSIZE` (default `true`), `SIZE_SPATIUM_DEPENDENT` and the
///   `paddingToNotation` pair (`dom/box.cpp:265-268`, `twrite.cpp:861-864`)
///   are not carried by the model.
fn write_box_properties(xml: &mut XmlWriter, ctx: &WriteContext<'_>, frame: &VerticalFrame) {
    match frame.kind {
        VerticalFrameKind::Vertical => xml.tag("height", &number(frame.height)),
        VerticalFrameKind::Text => {
            if frame.height != TBOX_DEFAULT_HEIGHT {
                xml.tag("height", &number(frame.height));
            }
        }
    }
    let style = &ctx.score.engraving.style;
    if let Some(gap) = frame.top_gap {
        if gap != style.system_frame_distance_sp {
            xml.tag("topGap", &number(gap));
        }
    }
    if let Some(gap) = frame.bottom_gap {
        if gap != style.frame_system_distance_sp {
            xml.tag("bottomGap", &number(gap));
        }
    }
    if frame.left_margin != 0.0 {
        xml.tag("leftMargin", &number(frame.left_margin));
    }
    if frame.right_margin != 0.0 {
        xml.tag("rightMargin", &number(frame.right_margin));
    }
    if frame.top_margin != 0.0 {
        xml.tag("topMargin", &number(frame.top_margin));
    }
    if frame.bottom_margin != 0.0 {
        xml.tag("bottomMargin", &number(frame.bottom_margin));
    }
}

/// Writes the `LayoutBreak` children of a frame.
///
/// `TWrite::write(const LayoutBreak*)` (`twrite.cpp:2194-2206`) writes
/// `Pid::LAYOUT_BREAK` (`subtype`, `dom/property.cpp:137`) then
/// `Pid::START_WITH_MEASURE_ONE` (`startWithMeasureOne`,
/// `dom/property.cpp:459`); its default starts the numbering at one, so only
/// `startWithMeasureOne=0` is written when the following measure keeps its
/// numbering, as `write_hboxes` does.
fn write_layout_breaks(xml: &mut XmlWriter, ctx: &WriteContext<'_>, frame: &VerticalFrame) {
    for (set, subtype) in [
        (frame.line_break, "line"),
        (frame.page_break, "page"),
        (frame.section_break, "section"),
    ] {
        if !set {
            continue;
        }
        xml.start_element("LayoutBreak", &[]);
        xml.tag("subtype", subtype);
        if subtype == "section"
            && ctx
                .score
                .measures
                .get(frame.measure)
                .is_some_and(|next| next.section_keeps_numbering)
        {
            xml.tag("startWithMeasureOne", "0");
        }
        xml.end_element();
    }
}

/// Writes a credit as the `<Text>` child of its `VBox`.
///
/// `TWrite::writeProperties(const TextBase*)` (`twrite.cpp:1320-1351`) writes
/// the item properties, `Pid::TEXT_STYLE` (`style`, `dom/property.cpp:328`),
/// the styled properties (`size`: `dom/property.cpp:330`; `align`:
/// `dom/property.cpp:343`) then `text`. `align` is written with both
/// components (`TConv::toXml(Align)`, `types/typesconv.cpp:695-701`) and only
/// when it differs from the style default, as `writeProperty` omits styled
/// defaults (`rw/xmlwriter.cpp:101-105`).
fn write_credit_text(xml: &mut XmlWriter, credit: &Credit) {
    xml.start_element("Text", &[]);
    xml.tag("style", &credit_style_name(&credit.style));
    if let Some(size) = credit.font_size {
        xml.tag("size", &number(size));
    }
    if credit.justify != credit.style.default_justify()
        || credit.valign != credit.style.default_valign()
    {
        xml.tag(
            "align",
            &format!(
                "{},{}",
                align_h_name(credit.justify),
                align_v_name(credit.valign)
            ),
        );
    }
    xml.tag_raw("text", &markup(&credit.text));
    xml.end_element();
}

/// Writes one `<Text>` of a `TBox`.
///
/// The text of a `TBox` uses the `Frame` style (`TBox` creates its text with
/// `TextStyleType::FRAME`, `dom/box.cpp:962-968`), whose default align is
/// left, top (`styledef.cpp:1438`). The model keeps only the horizontal
/// alignment and the font size.
fn write_frame_text(xml: &mut XmlWriter, text: &FrameText, offset_below: bool) {
    xml.start_element("Text", &[]);
    if offset_below {
        // `readTbox` recognises a frame below the measure from a positive
        // vertical `<offset>` in `<Text>`.
        xml.tag_empty("offset", &[("x", "0"), ("y", "1")]);
    }
    xml.tag("style", "frame");
    if let Some(size) = text.font_size {
        xml.tag("size", &number(size));
    }
    if text.justify != CreditJustify::Left {
        xml.tag("align", &format!("{},top", align_h_name(text.justify)));
    }
    xml.tag_raw("text", &markup(&text.text));
    xml.end_element();
}

/// Horizontal alignment name (`TConv::toXml(AlignH)`, `types/typesconv.cpp:661-666`).
fn align_h_name(justify: CreditJustify) -> &'static str {
    match justify {
        CreditJustify::Left => "left",
        CreditJustify::Center => "center",
        CreditJustify::Right => "right",
    }
}

/// Vertical alignment name (`TConv::toXml(AlignV)`, `types/typesconv.cpp:668-673`).
fn align_v_name(valign: CreditValign) -> &'static str {
    match valign {
        CreditValign::Top => "top",
        CreditValign::Middle => "center",
        CreditValign::Bottom => "bottom",
        CreditValign::Baseline => "baseline",
    }
}

/// Pairs each `TBox` frame with the `TboxText` the reader derived from its
/// first non-empty text. Both lists follow the document order of the frames.
fn frame_tbox_pairs(score: &Score) -> Vec<Option<usize>> {
    let frames = &score.engraving.vertical_frames;
    let texts = &score.engraving.tbox_texts;
    let mut pairs = vec![None; frames.len()];
    let mut next = 0usize;
    for (frame_index, frame) in frames.iter().enumerate() {
        if frame.kind != VerticalFrameKind::Text {
            continue;
        }
        let Some(first) = frame.texts.first() else {
            continue;
        };
        if let Some(index) = (next..texts.len()).find(|index| texts[*index].text == first.text) {
            pairs[frame_index] = Some(index);
            next = index + 1;
        }
    }
    pairs
}

/// True if a credit index is covered by a vertical frame.
fn credit_coverage(score: &Score) -> Vec<bool> {
    let credits = &score.engraving.credits;
    let mut covered = vec![false; credits.len()];
    for frame in &score.engraving.vertical_frames {
        if frame.kind != VerticalFrameKind::Vertical || frame.credit_count == 0 {
            continue;
        }
        let start = frame.first_credit.min(credits.len());
        let end = start.saturating_add(frame.credit_count).min(credits.len());
        for flag in &mut covered[start..end] {
            *flag = true;
        }
    }
    covered
}

/// True if the credits are not all carried by a frame (legacy path still
/// needed). Credits outside every frame come from other formats (LilyPond,
/// MusicXML, ABC…) and keep the old writer.
fn has_uncovered_credits(score: &Score) -> bool {
    credit_coverage(score).iter().any(|covered| !covered)
}

/// Writes the credits that no vertical frame covers, with the legacy
/// `<VBox>` per credit path, and a section break before the first measure
/// when no frame carries it.
pub(crate) fn write_uncovered_credits(xml: &mut XmlWriter, ctx: &WriteContext<'_>) {
    let credits = &ctx.score.engraving.credits;
    if has_uncovered_credits(ctx.score) {
        let covered = credit_coverage(ctx.score);
        let uncovered: Vec<&Credit> = credits
            .iter()
            .enumerate()
            .filter(|(index, _)| !covered[*index])
            .map(|(_, credit)| credit)
            .collect();
        let last_page = uncovered
            .iter()
            .map(|credit| credit.page.max(1))
            .max()
            .unwrap_or(1);
        for page in 1..=last_page {
            for credit in uncovered.iter().filter(|credit| credit.page.max(1) == page) {
                write_credit(xml, credit);
            }
            if page < last_page {
                write_page_break(xml);
            }
        }
    }
    let first = ctx.score.measures.first();
    if first.is_some_and(|measure| measure.section_break_before)
        && !frame_carries_section_break(ctx.score, 0)
    {
        xml.start_element("VBox", &[]);
        xml.start_element("LayoutBreak", &[]);
        xml.tag("subtype", "section");
        if first.is_some_and(|measure| measure.section_keeps_numbering) {
            xml.tag("startWithMeasureOne", "0");
        }
        xml.end_element();
        xml.end_element();
    }
}

/// Writes the `TBox` texts that no `TBox` frame covers, with the legacy
/// placement path.
pub(crate) fn write_uncovered_tboxes(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    measure_index: usize,
    placement: Placement,
) {
    let score = &ctx.score;
    let covered = frame_tbox_pairs(score);
    for (index, text) in score.engraving.tbox_texts.iter().enumerate() {
        if covered.contains(&Some(index)) {
            continue;
        }
        if text.measure != measure_index || text.placement != placement {
            continue;
        }
        write_legacy_tbox(xml, text);
    }
}

/// Legacy `<TBox>` writer (`write_tboxes` in `staffwrite.rs`).
fn write_legacy_tbox(xml: &mut XmlWriter, text: &TboxText) {
    xml.start_element("TBox", &[]);
    xml.start_element("Text", &[]);
    if text.placement == Placement::Below {
        xml.tag_empty("offset", &[("x", "0"), ("y", "1")]);
    }
    if let Some(size) = text.font_size {
        xml.tag("size", &number(size));
    }
    xml.tag_raw("text", &markup(&text.text));
    xml.end_element();
    xml.end_element();
}

/// True if a vertical or horizontal frame before `measure` carries the
/// section break recorded in `measure.section_break_before`.
pub(crate) fn frame_carries_section_break(score: &Score, measure: usize) -> bool {
    score
        .engraving
        .vertical_frames
        .iter()
        .any(|frame| frame.measure == measure && frame.section_break)
        || score
            .engraving
            .horizontal_frames
            .iter()
            .any(|frame| frame.measure == measure && frame.section_break)
}

/// True if a vertical frame before `measure` carries a section break
/// (`measurewrite.rs` suppresses the copy on the previous measure).
pub(crate) fn vertical_frame_carries_section_break(score: &Score, measure: usize) -> bool {
    score
        .engraving
        .vertical_frames
        .iter()
        .any(|frame| frame.measure == measure && frame.section_break)
}

/// Writes the trailing page breaks needed to preserve
/// `StyleSettings::page_count` after writing the frames from the model.
pub(crate) fn write_page_padding(xml: &mut XmlWriter, ctx: &WriteContext<'_>) {
    let score = &ctx.score;
    let measure_breaks = score
        .measures
        .iter()
        .filter(|measure| measure.page_break)
        .count();
    let horizontal_breaks = score
        .engraving
        .horizontal_frames
        .iter()
        .filter(|frame| frame.page_break)
        .count();
    let vertical_breaks = score
        .engraving
        .vertical_frames
        .iter()
        .filter(|frame| frame.page_break)
        .count();
    let legacy_credit_breaks = if has_uncovered_credits(score) {
        let covered = credit_coverage(score);
        score
            .engraving
            .credits
            .iter()
            .enumerate()
            .filter(|(index, _)| !covered[*index])
            .map(|(_, credit)| credit.page.max(1))
            .max()
            .unwrap_or(1)
            .saturating_sub(1) as usize
    } else {
        0
    };
    let written = measure_breaks
        .saturating_add(horizontal_breaks)
        .saturating_add(vertical_breaks)
        .saturating_add(legacy_credit_breaks) as u32;
    let padding = score
        .engraving
        .style
        .page_count
        .saturating_sub(written.saturating_add(1));
    for _ in 0..padding {
        write_page_break(xml);
    }
}
