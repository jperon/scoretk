// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutTextLineBaseSegment`), of `src/engraving/dom/hairpin.cpp`
// (`Hairpin::propertyDefault`) and of the hairpin style defaults of
// `src/engraving/style/styledef.cpp` of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust) in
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

//! Hairpins drawn as a dashed line with a text (`cresc.`, `dim.`).
//! [`crate::hairpins`] places them like the wedges.

use alloc::string::String;

use scoretk_core::model::{Hairpin, HairpinType, LineFont};
use scoretk_smufl::{text_advance, text_glyph};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{staff_len, text_font_em, PageSpec};
use crate::style::SP;

/// `hairpinLineDashLineLen`, `hairpinLineDashGapLen`, in line widths.
const DASH: i32 = 6;
const GAP: i32 = 9;
/// `gapBetweenTextAndLine` (0.5 sp).
const TEXT_GAP: i32 = SP / 2;
/// `hairpinFontSize` (10 pt).
const FONT_SIZE: u16 = 1000;

/// The texts of a hairpin drawn as a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HairpinLine {
    begin: String,
    /// Text of the segments continuing on a following system.
    continued: &'static str,
    end: String,
    /// Font sizes in hundredths of a point.
    begin_size: u16,
    end_size: u16,
}

impl HairpinLine {
    /// `None` for a wedge, and for a text with markup, not drawn.
    pub(crate) fn of(hairpin: &Hairpin, kind: HairpinType) -> Option<Self> {
        if !hairpin.line || !Self::drawable(hairpin) {
            return None;
        }
        // The model's default font (FreeSerif 12) stands for the style's:
        // only Edwin being available, it is drawn at its 10 pt.
        let size = |font: &LineFont| {
            if *font == Hairpin::new().begin_font {
                FONT_SIZE
            } else {
                (font.size * 100.0) as u16
            }
        };
        Some(Self {
            begin: hairpin.begin_text.clone(),
            continued: Hairpin::line_text(kind, true),
            end: hairpin.end_text.clone(),
            begin_size: size(&hairpin.begin_font),
            end_size: size(&hairpin.end_font),
        })
    }

    /// Whether both texts are plain ones.
    pub(crate) fn drawable(hairpin: &Hairpin) -> bool {
        !hairpin.begin_text.contains('<') && !hairpin.end_text.contains('<')
    }

    fn text(&self, begins: bool) -> &str {
        if begins {
            &self.begin
        } else {
            self.continued
        }
    }

    fn em(spec: &PageSpec, hundredths: u16) -> i32 {
        text_font_em(spec, f64::from(hundredths) / 100.0, true)
    }

    /// Ink above and below the axis of one segment, before the staff
    /// magnification.
    pub(crate) fn extent(
        &self,
        spec: &PageSpec,
        width: i32,
        begins: bool,
        ends: bool,
    ) -> (i32, i32) {
        let mut extent = (width, 0);
        let end = ends.then_some((self.end.as_str(), self.end_size));
        for (text, size) in core::iter::once((self.text(begins), self.begin_size)).chain(end) {
            let em = Self::em(spec, size);
            for glyph in glyphs(text) {
                extent.0 = extent.0.max(i32::from(glyph.bbox[3]) * em / 1000);
                extent.1 = extent.1.max(-i32::from(glyph.bbox[1]) * em / 1000);
            }
        }
        extent
    }

    /// Distance from the axis to the optical centre
    /// (`AlignmentLayout::yOpticalCenter`): half the text's x-height.
    pub(crate) fn optical_centre(&self, spec: &PageSpec, begins: bool) -> i32 {
        let (text, size) = match self.text(begins) {
            "" => (self.end.as_str(), self.end_size),
            text => (text, self.begin_size),
        };
        if text.is_empty() {
            return SP / 2;
        }
        let x =
            text_glyph(u16::from(b'x'), false, true).map_or(0, |glyph| i32::from(glyph.bbox[3]));
        x * Self::em(spec, size) / 2000
    }

    /// Draws one segment from `x` to `end`, the texts sitting on the axis
    /// `y` and the dashed line right above it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        out: &mut DisplayList,
        spec: &PageSpec,
        (x, end): (i32, i32),
        y: i32,
        (begins, ends): (bool, bool),
        width: i32,
        mag: i32,
    ) {
        let gap = staff_len(TEXT_GAP, mag);
        let text = self.text(begins);
        let right = push_text(out, text, (x, y), Self::em(spec, self.begin_size), mag);
        let from = if text.is_empty() { x } else { right + gap };
        let mut to = end;
        if ends && !self.end.is_empty() {
            // The end text starts at the end of the hairpin, clear of the
            // begin text.
            let at = end.max(right + gap);
            to -= gap;
            push_text(out, &self.end, (at, y), Self::em(spec, self.end_size), mag);
        }
        // No line drawn backwards when the text is longer than the hairpin.
        if from >= to {
            return;
        }
        let y = y - width / 2;
        for (a, b) in crate::lines::dashes(from, to, width, DASH, GAP) {
            out.push(DisplayItem::beam(ItemKind::Hairpin, a, y, b, y, width));
        }
    }
}

/// The italic glyphs of a hairpin text (`hairpinFontStyle`,
/// `styledef.cpp:293`).
fn glyphs(text: &str) -> impl Iterator<Item = &'static scoretk_smufl::TextGlyph> + '_ {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .filter_map(|codepoint| text_glyph(codepoint, false, true))
}

/// Italic text on the baseline `y`; returns its right edge.
fn push_text(out: &mut DisplayList, text: &str, (x, y): (i32, i32), em: i32, mag: i32) -> i32 {
    let mut pen = 0;
    let mut first = true;
    for glyph in glyphs(text) {
        let mut item = DisplayItem::text_styled(
            ItemKind::Hairpin,
            glyph.codepoint,
            x + staff_len(pen, mag),
            y,
            em,
            false,
            true,
        );
        if first {
            item.text_fragment_start = true;
            first = false;
        }
        out.push(item);
        pen += text_advance(glyph.codepoint, em, false, true);
    }
    x + staff_len(pen, mag)
}
