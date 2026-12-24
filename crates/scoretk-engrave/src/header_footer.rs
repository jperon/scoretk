// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/headerfooterlayout.cpp` et de
// `engraving/dom/page.cpp:95-110` de MuseScore Studio, Copyright (C)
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

//! Page headers and footers: macro replacement, page selection and layout.
//!
//! // Port of `HeaderFooterLayout::layoutHeaderFooter` and
//! // `replaceTextMacros` (`engraving/rendering/score/headerfooterlayout.cpp`).
//! Three columns (left, centre, right) are selected for odd/even pages, each
//! text is expanded with the score metadata, laid out over the printable
//! width between the page margins, and aligned to the top or bottom of the
//! page content area plus the style offset. `header_extension` and
//! `footer_extension` reserve the text height in the pagination like
//! `PageLayout::collectPage` (`pagelayout.cpp:136-138,177-275`).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use scoretk_core::model::{Score, ScoreMetadata, StyleSettings};
use scoretk_smufl::{text_advance, text_glyph, UPEM};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::PageSpec;
use crate::style::SP;

/// Edwin line spacing per 10000 em (`vertical_frames.rs`, measured on
/// MuseScore 4.7.4; `FontMetrics::lineSpacing`).
const EDWIN_LINE_SPACING: i32 = 12025;
const EDWIN_ASCENT: i32 = 737;
const EDWIN_DESCENT: i32 = 263;

/// One of the four header/footer text styles carried into the engraver.
#[derive(Clone, Debug, PartialEq)]
struct HfFont {
    size: f64,
    style: u8,
    line_spacing: f64,
    spatium_dependent: bool,
}

/// Style snapshot needed by the header/footer pass.
///
/// // Port of the fields read by `HeaderFooterLayout` from `MStyle`
/// // (`headerfooterlayout.cpp:37-130,411-425`).
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderFooter {
    show_header: bool,
    header_first_page: bool,
    header_odd_even: bool,
    even_header: [String; 3],
    odd_header: [String; 3],
    show_footer: bool,
    footer_first_page: bool,
    footer_odd_even: bool,
    even_footer: [String; 3],
    odd_footer: [String; 3],
    header_font: HfFont,
    footer_font: HfFont,
    copyright_font: HfFont,
    page_number_font: HfFont,
    header_offset_x_mm: f64,
    header_offset_y_mm: f64,
    footer_offset_x_mm: f64,
    footer_offset_y_mm: f64,
    padding_sp: f64,
    metadata: ScoreMetadata,
    /// Number of pages; set once pagination is known (`$n`, `$N`).
    total_pages: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Region {
    Header,
    Footer,
}

#[derive(Clone, Debug)]
struct Run {
    text: String,
    em: i32,
    bold: bool,
    italic: bool,
}

#[derive(Clone, Debug)]
struct LayoutLine {
    runs: Vec<Run>,
    ink_left: i32,
    width: i32,
    /// Baseline offset from the top of the text block (`TextLayout` block y).
    y: i32,
}

#[derive(Clone, Debug)]
struct TextLayout {
    lines: Vec<LayoutLine>,
    top: i32,
    bottom: i32,
}

impl HeaderFooter {
    /// Builds the style snapshot from a score
    /// (`headerfooterlayout.cpp:37-130`).
    pub(crate) fn from_score(score: &Score) -> Self {
        let style: &StyleSettings = &score.engraving.style;
        Self {
            show_header: style.show_header,
            header_first_page: style.header_first_page,
            header_odd_even: style.header_odd_even,
            even_header: [
                style.even_header_l.clone(),
                style.even_header_c.clone(),
                style.even_header_r.clone(),
            ],
            odd_header: [
                style.odd_header_l.clone(),
                style.odd_header_c.clone(),
                style.odd_header_r.clone(),
            ],
            show_footer: style.show_footer,
            footer_first_page: style.footer_first_page,
            footer_odd_even: style.footer_odd_even,
            even_footer: [
                style.even_footer_l.clone(),
                style.even_footer_c.clone(),
                style.even_footer_r.clone(),
            ],
            odd_footer: [
                style.odd_footer_l.clone(),
                style.odd_footer_c.clone(),
                style.odd_footer_r.clone(),
            ],
            header_font: HfFont {
                size: style.header_font_size,
                style: style.header_font_style,
                line_spacing: style.header_line_spacing,
                spatium_dependent: style.header_font_spatium_dependent,
            },
            footer_font: HfFont {
                size: style.footer_font_size,
                style: style.footer_font_style,
                line_spacing: style.footer_line_spacing,
                spatium_dependent: style.footer_font_spatium_dependent,
            },
            copyright_font: HfFont {
                size: style.copyright_font_size,
                style: style.copyright_font_style,
                line_spacing: style.copyright_line_spacing,
                spatium_dependent: style.copyright_font_spatium_dependent,
            },
            page_number_font: HfFont {
                size: style.page_number_font_size,
                style: style.page_number_font_style,
                line_spacing: style.page_number_line_spacing,
                spatium_dependent: style.page_number_font_spatium_dependent,
            },
            header_offset_x_mm: style.header_offset_x_mm,
            header_offset_y_mm: style.header_offset_y_mm,
            footer_offset_x_mm: style.footer_offset_x_mm,
            footer_offset_y_mm: style.footer_offset_y_mm,
            padding_sp: style.staff_header_footer_padding_sp,
            metadata: score.metadata.clone(),
            total_pages: 0,
        }
    }

    pub(crate) fn set_total_pages(&mut self, pages: usize) {
        self.total_pages = pages;
    }

    fn total_pages(&self) -> usize {
        self.total_pages
    }

    fn padding(&self) -> i32 {
        (self.padding_sp * f64::from(SP)).round() as i32
    }

    fn odd(&self, page: usize, odd_even: bool) -> bool {
        // `headerfooterlayout.cpp:44,51,59`: n = pageNumber + 1 + offset.
        let n = page + 1;
        (n & 1) != 0 || !odd_even
    }

    fn strings_for(&self, region: Region, page: usize) -> &[String; 3] {
        match region {
            Region::Header => {
                if self.odd(page, self.header_odd_even) {
                    &self.odd_header
                } else {
                    &self.even_header
                }
            }
            Region::Footer => {
                if self.odd(page, self.footer_odd_even) {
                    &self.odd_footer
                } else {
                    &self.even_footer
                }
            }
        }
    }

    fn region_active(&self, region: Region, page: usize) -> bool {
        // `headerfooterlayout.cpp:46,56`.
        match region {
            Region::Header => self.show_header && (page != 0 || self.header_first_page),
            Region::Footer => self.show_footer && (page != 0 || self.footer_first_page),
        }
    }

    fn base_font(&self, region: Region) -> &HfFont {
        match region {
            Region::Header => &self.header_font,
            Region::Footer => &self.footer_font,
        }
    }

    fn font_em(spec: &PageSpec, font: &HfFont) -> i32 {
        // `TextFragment::calculatedFontSize` (`dom/textbase.cpp:935-947`):
        // a spatium-dependent point size uses the default spatium, otherwise
        // the page's own; the page text multiplier applies on top.
        let em = crate::layout::text_em(
            font.size,
            spec.spatium_mm,
            font.spatium_dependent,
            spec.user_text_scale,
        );
        (em as f64 * spec.text_scale) as i32
    }

    fn offset_fixed(&self, spec: &PageSpec, region: Region) -> (i32, i32) {
        let (x, y, dependent) = match region {
            Region::Header => (
                self.header_offset_x_mm,
                self.header_offset_y_mm,
                self.header_font.spatium_dependent,
            ),
            Region::Footer => (
                self.footer_offset_x_mm,
                self.footer_offset_y_mm,
                self.footer_font.spatium_dependent,
            ),
        };
        if dependent {
            // `EngravingObject::styleValue` (`engravingobject.cpp:781-794`):
            // a spatium-dependent point offset is in staff spaces.
            (
                (x * f64::from(SP)).round() as i32,
                (y * f64::from(SP)).round() as i32,
            )
        } else {
            let spatium = spec.spatium_mm.max(0.1);
            (
                (x / spatium * f64::from(SP)).round() as i32,
                (y / spatium * f64::from(SP)).round() as i32,
            )
        }
    }

    /// Header height above the top margin
    /// (`HeaderFooterLayout::headerExtension`, `headerfooterlayout.cpp:445-468`).
    pub(crate) fn header_extension(&self, spec: &PageSpec, page: usize) -> i32 {
        if !self.region_active(Region::Header, page) {
            return 0;
        }
        let mut max_height = 0;
        for text in self.strings_for(Region::Header, page) {
            if let Some(layout) = self.layout_text(spec, page, Region::Header, text, 0) {
                max_height = max_height.max(layout.bottom - layout.top);
            }
        }
        if max_height == 0 {
            return 0;
        }
        // `headerfooterlayout.cpp:462`: raw style value multiplied by DPMM,
        // i.e. millimetres converted to page units.
        let offset =
            (self.header_offset_y_mm / spec.spatium_mm.max(0.1) * f64::from(SP)).round() as i32;
        (max_height - offset).max(0)
    }

    /// Footer height below the bottom margin
    /// (`HeaderFooterLayout::footerExtension`, `headerfooterlayout.cpp:470-490`).
    pub(crate) fn footer_extension(&self, spec: &PageSpec, page: usize) -> i32 {
        if !self.region_active(Region::Footer, page) {
            return 0;
        }
        let mut max_height = 0;
        for text in self.strings_for(Region::Footer, page) {
            if let Some(layout) = self.layout_text(spec, page, Region::Footer, text, 0) {
                max_height = max_height.max(layout.bottom - layout.top);
            }
        }
        if max_height == 0 {
            return 0;
        }
        let offset =
            (self.footer_offset_y_mm / spec.spatium_mm.max(0.1) * f64::from(SP)).round() as i32;
        (max_height - offset).max(0)
    }

    /// Draws the header and footer columns of one page
    /// (`headerfooterlayout.cpp:46-67`).
    pub(crate) fn draw(&self, out: &mut DisplayList, spec: &PageSpec, page: usize) {
        for (region, areas) in [(Region::Header, [0u8, 1, 2]), (Region::Footer, [0u8, 1, 2])] {
            if !self.region_active(region, page) {
                continue;
            }
            let strings = self.strings_for(region, page);
            let (offset_x, offset_y) = self.offset_fixed(spec, region);
            for (area, align) in areas.into_iter().enumerate() {
                let text = &strings[area];
                if text.is_empty() {
                    continue;
                }
                let Some(layout) = self.layout_text(spec, page, region, text, align) else {
                    continue;
                };
                let yoff = match region {
                    Region::Header => spec.margin_top - layout.top,
                    Region::Footer => (spec.page_height - spec.margin_bottom) - layout.bottom,
                };
                let left = spec.margin_left;
                let width = spec.printable_width;
                for line in &layout.lines {
                    let pen_start = match align {
                        1 => left + (width - line.width) / 2 - line.ink_left,
                        2 => left + width - line.width - line.ink_left,
                        _ => left - line.ink_left,
                    } + offset_x;
                    let baseline = line.y + yoff + offset_y;
                    let mut pen = pen_start;
                    for run in &line.runs {
                        for character in run.text.chars() {
                            let Some(codepoint) = u16::try_from(character).ok() else {
                                continue;
                            };
                            if text_glyph(codepoint, run.bold, run.italic).is_some() {
                                out.items.push(DisplayItem::text_styled(
                                    ItemKind::Text,
                                    codepoint,
                                    pen,
                                    baseline,
                                    run.em,
                                    run.bold,
                                    run.italic,
                                ));
                            }
                            pen += text_advance(codepoint, run.em, run.bold, run.italic);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_text(
        &self,
        spec: &PageSpec,
        page: usize,
        region: Region,
        text: &str,
        align: u8,
    ) -> Option<TextLayout> {
        let _ = align;
        let base = self.base_font(region);
        let mut lines = Vec::new();
        let mut y = 0;
        let mut top = i32::MAX;
        let mut bottom = i32::MIN;
        let mut any_text = false;
        for block in text.split('\n') {
            let runs = self.expand_line(spec, page, region, base, block);
            if runs.iter().any(|run| !run.text.is_empty()) {
                any_text = true;
            }
            let mut pen = 0;
            let mut ink_left = i32::MAX;
            let mut ink_right = i32::MIN;
            let mut ink_top = i32::MAX;
            let mut ink_bottom = i32::MIN;
            let mut line_spacing = 0;
            for run in &runs {
                let width = crate::layout::text_run_width(&run.text, run.em, run.bold, run.italic);
                let (left, right) =
                    crate::layout::text_ink_bounds(&run.text, run.em, run.bold, run.italic);
                if left != 0 || right != 0 {
                    ink_left = ink_left.min(pen + left);
                    ink_right = ink_right.max(pen + right);
                }
                let (run_top, run_bottom) = run_ink_y(&run.text, run.em, run.bold, run.italic);
                if let (Some(run_top), Some(run_bottom)) = (run_top, run_bottom) {
                    ink_top = ink_top.min(run_top);
                    ink_bottom = ink_bottom.max(run_bottom);
                }
                line_spacing = line_spacing.max(run.em * EDWIN_LINE_SPACING / 10000);
                pen += width;
            }
            let em = Self::font_em(spec, base).max(1);
            if line_spacing == 0 {
                line_spacing = em * EDWIN_LINE_SPACING / 10000;
            }
            line_spacing = (line_spacing as f64 * base.line_spacing.max(0.0)) as i32;
            let (ink_left, ink_right, ink_top, ink_bottom) =
                if ink_left == i32::MAX || ink_right == i32::MIN {
                    // Empty or blank line: the font box of a block without
                    // glyphs (`textlayout.cpp:306-310`).
                    (0, 0, -em * EDWIN_ASCENT / 1000, em * EDWIN_DESCENT / 1000)
                } else {
                    (ink_left, ink_right, ink_top, ink_bottom)
                };
            y += line_spacing;
            top = top.min(y + ink_top);
            bottom = bottom.max(y + ink_bottom);
            lines.push(LayoutLine {
                runs,
                ink_left,
                width: ink_right - ink_left,
                y,
            });
        }
        if !any_text || lines.is_empty() {
            return None;
        }
        Some(TextLayout { lines, top, bottom })
    }

    fn expand_line(
        &self,
        spec: &PageSpec,
        page: usize,
        region: Region,
        base: &HfFont,
        line: &str,
    ) -> Vec<Run> {
        let chars: Vec<char> = line.chars().collect();
        let mut runs: Vec<Run> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '$' && i + 1 < chars.len() {
                let nc = chars[i + 1];
                match nc {
                    'p' => {
                        if page != 0 {
                            self.append_page_number(spec, page, &mut runs, base);
                        }
                        i += 2;
                    }
                    'N' => {
                        self.append_page_number(spec, page, &mut runs, base);
                        i += 2;
                    }
                    'P' => {
                        if page + 1 > 0 {
                            self.append_formatted(
                                spec,
                                &(page + 1).to_string(),
                                &self.page_number_font,
                                base,
                                &mut runs,
                            );
                        }
                        i += 2;
                    }
                    'n' => {
                        let total = self.total_pages.max(1);
                        self.append_formatted(
                            spec,
                            &total.to_string(),
                            &self.page_number_font,
                            base,
                            &mut runs,
                        );
                        i += 2;
                    }
                    'i' => {
                        if page != 0 {
                            // `partName` is an excerpt metadata tag; the pivot
                            // model has no excerpts.
                        }
                        i += 2;
                    }
                    'I' => {
                        i += 2;
                    }
                    'f' | 'F' | 'd' | 'm' | 'M' | 'v' | 'r' => {
                        // File path, clock, modification time, application
                        // version and revision are not in the pivot model.
                        i += 2;
                    }
                    'D' => {
                        let value = if let Some(date) = self.metadata.creation_date.get(..10) {
                            if date.len() == 10
                                && date.chars().all(|ch| ch.is_ascii_digit() || ch == '-')
                            {
                                date.to_string()
                            } else {
                                self.metadata.creation_date.clone()
                            }
                        } else {
                            self.metadata.creation_date.clone()
                        };
                        self.append_formatted(spec, &value, base, base, &mut runs);
                        i += 2;
                    }
                    'C' => {
                        if page == 0 {
                            self.append_formatted(
                                spec,
                                &self.metadata.copyright.clone(),
                                &self.copyright_font,
                                base,
                                &mut runs,
                            );
                        }
                        i += 2;
                    }
                    'c' => {
                        self.append_formatted(
                            spec,
                            &self.metadata.copyright.clone(),
                            &self.copyright_font,
                            base,
                            &mut runs,
                        );
                        i += 2;
                    }
                    '$' => {
                        self.append_formatted(spec, "$", base, base, &mut runs);
                        i += 2;
                    }
                    ':' => {
                        let mut j = i + 2;
                        let mut tag = String::new();
                        while j < chars.len() && chars[j] != ':' {
                            tag.push(chars[j]);
                            j += 1;
                        }
                        if j < chars.len() {
                            let value = metadata_tag(&self.metadata, &tag);
                            if tag == "copyright" {
                                self.append_formatted(
                                    spec,
                                    &value,
                                    &self.copyright_font,
                                    base,
                                    &mut runs,
                                );
                            } else {
                                self.append_formatted(spec, &value, base, base, &mut runs);
                            }
                            i = j + 1;
                        } else {
                            // `headerfooterlayout.cpp:389-403`: without a
                            // closing colon the `$:` prefix is dropped and the
                            // rest of the line is kept.
                            i += 2;
                        }
                    }
                    _ => {
                        let mut literal = String::new();
                        literal.push('$');
                        literal.push(nc);
                        self.append_formatted(spec, &literal, base, base, &mut runs);
                        i += 2;
                    }
                }
            } else {
                let mut literal = String::new();
                literal.push(c);
                self.append_formatted(spec, &literal, base, base, &mut runs);
                i += 1;
            }
        }
        let _ = region;
        runs
    }

    fn append_page_number(&self, spec: &PageSpec, page: usize, runs: &mut Vec<Run>, base: &HfFont) {
        // `headerfooterlayout.cpp:268-296`: $N/$p show only when there is
        // more than one page; $P shows the number of the current page.
        if self.total_pages <= 1 {
            return;
        }
        self.append_formatted(
            spec,
            &(page + 1).to_string(),
            &self.page_number_font,
            base,
            runs,
        );
    }

    fn append_formatted(
        &self,
        spec: &PageSpec,
        text: &str,
        font: &HfFont,
        default_font: &HfFont,
        runs: &mut Vec<Run>,
    ) {
        if text.is_empty() {
            return;
        }
        let em = Self::font_em(spec, font);
        let bold = font.style & 1 != 0;
        let italic = font.style & 2 != 0;
        if let Some(last) = runs.last_mut() {
            if last.em == em && last.bold == bold && last.italic == italic {
                last.text.push_str(text);
                return;
            }
        }
        let _ = default_font;
        runs.push(Run {
            text: text.to_string(),
            em,
            bold,
            italic,
        });
    }
}

/// Vertical ink extent of one run relative to its baseline (negative above).
fn run_ink_y(text: &str, em: i32, bold: bool, italic: bool) -> (Option<i32>, Option<i32>) {
    let mut top: Option<i32> = None;
    let mut bottom: Option<i32> = None;
    for character in text.chars() {
        let Some(codepoint) = u16::try_from(character).ok() else {
            continue;
        };
        let Some(glyph) = text_glyph(codepoint, bold, italic) else {
            continue;
        };
        let up = -i32::from(glyph.bbox[3]) * em / i32::from(UPEM);
        let down = -i32::from(glyph.bbox[1]) * em / i32::from(UPEM);
        top = Some(top.map_or(up, |value| value.min(up)));
        bottom = Some(bottom.map_or(down, |value| value.max(down)));
    }
    (top, bottom)
}

/// `Page::replaceTextMacros` metadata tags: the fields carried by the model
/// (`score.cpp:1988-2006`). Unknown tags, and tags of an excerpt (`partName`)
/// or of a file (`programVersion`), are empty.
fn metadata_tag(metadata: &ScoreMetadata, tag: &str) -> String {
    match tag {
        "copyright" => metadata.copyright.clone(),
        "creationDate" => metadata.creation_date.clone(),
        "movementNumber" => metadata.movement_number.clone(),
        "movementTitle" => metadata.movement_title.clone(),
        "workNumber" => metadata.work_number.clone(),
        "workTitle" => metadata.work_title.clone(),
        "composer" => metadata.composer.clone(),
        "lyricist" => metadata.lyricist.clone(),
        "poet" => metadata.poet.clone(),
        "translator" => metadata.translator.clone(),
        "arranger" => metadata.arranger.clone(),
        "source" => metadata.source.clone(),
        "platform" => metadata.platform.clone(),
        "subtitle" => metadata.subtitle.clone(),
        "mscVersion" => metadata.msc_version.clone(),
        _ => String::new(),
    }
}

/// Page-space helpers used by the pagination
/// (`pagelayout.cpp:136-138,177-275`).
impl PageSpec {
    pub(crate) fn header_extra(&self, page: usize) -> i32 {
        let Some(hf) = &self.header_footer else {
            return 0;
        };
        let extension = hf.header_extension(self, page);
        if extension > 0 {
            extension + hf.padding()
        } else {
            0
        }
    }

    pub(crate) fn footer_extra(&self, page: usize) -> i32 {
        let Some(hf) = &self.header_footer else {
            return 0;
        };
        let extension = hf.footer_extension(self, page);
        if extension > 0 {
            extension + hf.padding()
        } else {
            0
        }
    }

    /// `endY = page.height - page.bm()`, reduced by the footer reservation
    /// when the footer exists (`pagelayout.cpp:139,258-272,702`).
    pub(crate) fn page_bottom(&self, page: usize) -> i32 {
        self.page_height - self.margin_bottom - self.footer_extra(page)
    }
}

/// Draws the header and footer of one page.
pub(crate) fn draw(out: &mut DisplayList, spec: &PageSpec, page: usize) {
    if let Some(hf) = &spec.header_footer {
        hf.draw(out, spec, page);
    }
}

impl PageSpec {
    pub(crate) fn set_header_footer_total_pages(&mut self, pages: usize) {
        if let Some(hf) = self.header_footer.as_mut() {
            hf.set_total_pages(pages);
        }
    }

    pub(crate) fn header_footer_total_pages(&self) -> usize {
        self.header_footer.as_ref().map_or(0, |hf| hf.total_pages())
    }
}
