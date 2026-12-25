// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutHairpinSegment`, `layoutTextLineBaseSegment`), of
// `src/engraving/rendering/score/textlayout.cpp` (`layoutTextBlock`,
// `textHorizontalLayout`) and of `src/engraving/dom/textbase.cpp`
// (`TextFragment::font`) of MuseScore Studio 4.7.4 (tag v4.7.4),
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

//! Texts at the ends of a hairpin drawn as a wedge (`mf <`, `< to fff`).
//! The markup is split by [`crate::dynamic_text`]; a `<sym>` is drawn with
//! the musical text font, the hairpin text having a symbol size and no symbol
//! scale (`TextBase::hasSymbolScale`, `textbase.cpp:3425-3434`).

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Hairpin, LineFont};
use scoretk_smufl::{
    text_advance, text_glyph, text_symbol, text_symbol_index, units_to_fixed, UPEM,
};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::dynamic_text::{parse_markup, Fragment};
use crate::layout::{staff_len, text_font_em, PageSpec};
use crate::style::SP;

/// `hairpinFontSize` and `hairpinMusicalSymbolSize` (10 pt,
/// `styledef.cpp:290` and `:2034`), in hundredths of a point.
const FONT_SIZE: u16 = 1000;
/// The space between a text and the wedge (`tlayout.cpp:2908-2923`, 0.5 sp).
const WEDGE_GAP: i32 = SP / 2;
/// `gapBetweenTextAndLine` (0.5 sp), which keeps the end text clear of the
/// begin text (`tlayout.cpp:5869-5894`).
const TEXT_GAP: i32 = SP / 2;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Text {
    markup: String,
    /// Size in hundredths of a point.
    size: u16,
    /// Bold and italic set on the hairpin itself.
    style: Option<(bool, bool)>,
}

impl Text {
    fn of(markup: &str, font: &LineFont) -> Option<Self> {
        if markup.is_empty() {
            return None;
        }
        // The model's default font stands for the style's, as for the texts
        // of a hairpin drawn as a line.
        let own = *font != Hairpin::new().begin_font;
        Some(Self {
            markup: String::from(markup),
            size: if own {
                (font.size * 100.0) as u16
            } else {
                FONT_SIZE
            },
            style: own.then_some((font.bold, font.italic)),
        })
    }
}

/// The texts of a wedge. The text of a continuation segment is not carried by
/// the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HairpinText {
    begin: Option<Text>,
    end: Option<Text>,
}

impl HairpinText {
    /// `None` for a line, a wedge without text, and markup not drawn.
    pub(crate) fn of(hairpin: &Hairpin) -> Option<Self> {
        if hairpin.line || !Self::drawable(hairpin) {
            return None;
        }
        let begin = Text::of(&hairpin.begin_text, &hairpin.begin_font);
        let end = Text::of(&hairpin.end_text, &hairpin.end_font);
        (begin.is_some() || end.is_some()).then_some(Self { begin, end })
    }

    /// Whether every tag and symbol of both texts is drawn.
    pub(crate) fn drawable(hairpin: &Hairpin) -> bool {
        [&hairpin.begin_text, &hairpin.end_text]
            .into_iter()
            .all(|markup| {
                markup.split('<').skip(1).all(|rest| {
                    let Some((tag, after)) = rest.split_once('>') else {
                        return false;
                    };
                    match tag {
                        "sym" => text_symbol(after).is_some(),
                        "/sym" | "b" | "/b" | "i" | "/i" => true,
                        _ => false,
                    }
                })
            })
    }
}

#[derive(Clone, Copy)]
enum Piece {
    Symbol {
        glyph: u16,
        mag: i32,
    },
    Char {
        codepoint: u16,
        em: i32,
        bold: bool,
        italic: bool,
        /// First glyph of a `Fragment::Text` run.
        first: bool,
    },
}

/// One text laid out before the staff magnification: pens on the baseline and
/// the box of the ink (`layoutTextBlock`, `tightBoundingRect`), y downwards.
struct Block {
    pieces: Vec<(i32, Piece)>,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

impl Block {
    fn new(text: &Text, spec: &PageSpec) -> Option<Self> {
        let em = text_font_em(spec, f64::from(text.size) / 100.0, true);
        // Leland Text's em is the point size, four spatia being 1000 units.
        let mag = (text_font_em(spec, f64::from(FONT_SIZE) / 100.0, true) / 4).max(1);
        let mut block = Self {
            pieces: Vec::new(),
            left: i32::MAX,
            right: i32::MIN,
            top: i32::MAX,
            bottom: i32::MIN,
        };
        let mut pen = 0;
        for fragment in parse_markup(&text.markup) {
            match fragment {
                Fragment::Symbols(names) => {
                    for name in names {
                        let (Some(glyph), Some(symbol)) =
                            (text_symbol_index(name), text_symbol(name))
                        else {
                            continue;
                        };
                        let scale = |units: i16| units_to_fixed(units) * mag / 1024;
                        let [x0, y0, x1, y1] = symbol.bbox;
                        block.add(
                            pen,
                            Piece::Symbol { glyph, mag },
                            [scale(x0), -scale(y1), scale(x1), -scale(y0)],
                        );
                        pen += units_to_fixed(symbol.advance) * mag / 1024;
                    }
                }
                Fragment::Text {
                    text: run,
                    mut bold,
                    mut italic,
                } => {
                    if let Some(style) = text.style {
                        (bold, italic) = style;
                    }
                    let mut first = true;
                    for codepoint in run.chars().filter_map(|c| u16::try_from(c).ok()) {
                        if let Some(g) = text_glyph(codepoint, bold, italic) {
                            let scale = |units: i16| i32::from(units) * em / i32::from(UPEM);
                            let [x0, y0, x1, y1] = g.bbox;
                            block.add(
                                pen,
                                Piece::Char {
                                    codepoint,
                                    em,
                                    bold,
                                    italic,
                                    first,
                                },
                                [scale(x0), -scale(y1), scale(x1), -scale(y0)],
                            );
                            first = false;
                        }
                        pen += text_advance(codepoint, em, bold, italic);
                    }
                }
            }
        }
        (!block.pieces.is_empty()).then_some(block)
    }

    fn add(&mut self, pen: i32, piece: Piece, [left, top, right, bottom]: [i32; 4]) {
        self.pieces.push((pen, piece));
        self.left = self.left.min(pen + left);
        self.right = self.right.max(pen + right);
        self.top = self.top.min(top);
        self.bottom = self.bottom.max(bottom);
    }

    fn width(&self) -> i32 {
        self.right - self.left
    }

    /// Draws the text with its ink starting at `x` and centred on `axis`
    /// (`AlignV::VCENTER`, `tlayout.cpp:2900-2901`).
    fn draw(&self, out: &mut DisplayList, x: i32, axis: i32, mag: i32) {
        let baseline = axis - (self.top + self.bottom) / 2;
        for &(pen, piece) in &self.pieces {
            let x = x + staff_len(pen - self.left, mag);
            out.push(match piece {
                Piece::Symbol { glyph, mag } => {
                    DisplayItem::glyph_mag(ItemKind::Hairpin, glyph, x, baseline, mag)
                }
                Piece::Char {
                    codepoint,
                    em,
                    bold,
                    italic,
                    first,
                } => {
                    let mut item = DisplayItem::text_styled(
                        ItemKind::Hairpin,
                        codepoint,
                        x,
                        baseline,
                        em,
                        bold,
                        italic,
                    );
                    item.text_fragment_start = first;
                    item
                }
            });
        }
    }
}

/// The texts of one wedge segment placed along it.
pub(crate) struct WedgeTexts {
    begin: Option<(Block, i32)>,
    end: Option<(Block, i32)>,
    /// Ends of the wedge's lines.
    pub from: i32,
    pub to: i32,
    /// Right edge of the segment's box.
    pub right: i32,
    /// Half the height of the tallest text.
    pub half_height: i32,
    mag: i32,
}

impl WedgeTexts {
    /// `layoutHairpinSegment` (`tlayout.cpp:2906-2925`) for a segment going
    /// from `x` to `end`.
    pub(crate) fn new(
        text: Option<&HairpinText>,
        spec: &PageSpec,
        (begins, ends): (bool, bool),
        (x, end): (i32, i32),
        mag: i32,
    ) -> Self {
        let block = |text: Option<&Text>| text.and_then(|t| Block::new(t, spec));
        let begin = block(text.and_then(|t| t.begin.as_ref()).filter(|_| begins));
        let finish = block(text.and_then(|t| t.end.as_ref()).filter(|_| ends));
        let begin_width = begin.as_ref().map_or(0, |b| staff_len(b.width(), mag));
        let end_width = finish.as_ref().map_or(0, |b| staff_len(b.width(), mag));
        let gap = |present: bool| {
            if present {
                staff_len(WEDGE_GAP, mag)
            } else {
                0
            }
        };
        let from = x + begin_width + gap(begin.is_some());
        let to = (end - end_width - gap(finish.is_some())).max(x + staff_len(SP, mag));
        // `tlayout.cpp:2969-2977`: the box of the end text starts at the end
        // of the wedge.
        let right = (to + end_width).max(x + begin_width);
        let half_height = [&begin, &finish]
            .into_iter()
            .flatten()
            .map(|b| (b.bottom - b.top) / 2)
            .max()
            .unwrap_or(0);
        // `tlayout.cpp:5893-5894`: the end text finishes on the end of the
        // hairpin, unless it would overlap the begin text.
        let finish = finish.map(|block| {
            let right = end.max(x + begin_width + staff_len(TEXT_GAP, mag) + end_width);
            (block, right - end_width)
        });
        Self {
            begin: begin.map(|block| (block, x)),
            end: finish,
            from,
            to,
            right,
            half_height,
            mag,
        }
    }

    /// Draws the texts on the hairpin's axis.
    pub(crate) fn draw(&self, out: &mut DisplayList, axis: i32) {
        for (block, x) in [&self.begin, &self.end].into_iter().flatten() {
            block.draw(out, *x, axis, self.mag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wedge without text keeps the segment's start, and its end with the
    /// one spatium minimum.
    #[test]
    fn a_wedge_without_text_is_unchanged() {
        let spec = PageSpec::from_score(&scoretk_core::model::Score::new());
        for (end, to) in [(5 * SP, 5 * SP), (SP / 4, SP)] {
            let texts = WedgeTexts::new(None, &spec, (true, true), (0, end), 1024);
            assert_eq!((texts.from, texts.to, texts.right), (0, to, to));
            assert_eq!(texts.half_height, 0);
        }
    }
}
