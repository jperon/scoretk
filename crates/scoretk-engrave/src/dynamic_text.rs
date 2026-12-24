// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `DynamicsLayout::layoutDynamic` and `computeCustomTextOffset`
// (`engraving/rendering/score/dynamicslayout.cpp`), `TextFragment::font`,
// `TextLayout::layoutTextBlock` (`engraving/dom/textbase.cpp`,
// `engraving/rendering/score/textlayout.cpp`) and `DEFAULT_SMUFL_POINT_SIZE`
// (`engraving/style/styledef.h`) of MuseScore Studio 4.7.4 (tag v4.7.4),
// Copyright (C) MuseScore Limited and others, modified (rewritten in Rust)
// in 2026.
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

//! Custom dynamic text: Edwin italic fragments and SMuFL `<sym>` fragments.
//!
//! Rules ported from MuseScore 4.7.4:
//! - a dynamic text is a line of `TextBase` fragments
//!   (`textbase.cpp:1659-1765`): `<sym>name</sym>` becomes a music-font
//!   character (`ScoreText`) and ordinary runs stay in the style font;
//! - the style is Edwin italic 10 pt, spatium-dependent (`styledef.cpp:
//!   1113-1119`); `<sym>` fragments use `DEFAULT_SMUFL_POINT_SIZE`
//!   (`textbase.cpp:881-898`), scaled by `dynamicsSize`;
//! - the block is centred on the notehead width (`textlayout.cpp:174-260`);
//! - `computeCustomTextOffset` (`dynamicslayout.cpp:99-131`) shifts a
//!   known-type dynamic so its reference fragment sits where the plain
//!   dynamic would; `other-dynamics` stays centred as a block.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::Dynamic;
use scoretk_smufl::{glyph, glyph_index, text_advance, text_glyph, units_to_fixed, Glyph, UPEM};

use crate::atoms::dynamic_glyph;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{staff_len, text_font_em};
use crate::style::{DYNAMICS_FONT_SIZE, SP};

/// How a dynamic is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DynamicRender {
    /// A single SMuFL dynamic glyph (the unchanged simple path).
    Glyph(&'static str),
    /// Custom text markup with an optional `<subtype>`.
    Text {
        markup: String,
        subtype: Option<String>,
    },
}

/// Decides whether a dynamic is drawn and by which path.
pub(crate) fn classify(dynamic: &Dynamic) -> Option<DynamicRender> {
    if let Some(markup) = dynamic.markup.as_deref() {
        if !parse_markup(markup).is_empty() {
            return Some(DynamicRender::Text {
                markup: String::from(markup),
                subtype: dynamic.subtype.clone(),
            });
        }
        return None;
    }
    if dynamic.custom && !dynamic.text.trim().is_empty() {
        return Some(DynamicRender::Text {
            markup: dynamic.text.clone(),
            subtype: dynamic.subtype.clone(),
        });
    }
    dynamic_glyph(&dynamic.text).map(DynamicRender::Glyph)
}

/// `Dynamic::DYN_LIST[type].text` (`dom/dynamic.cpp:52-100`): the symbol
/// sequence of each known dynamic type, used by `computeCustomTextOffset`.
fn reference_symbols(subtype: Option<&str>) -> Option<&'static [&'static str]> {
    Some(match subtype? {
        "pppppp" => &[
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
        ],
        "ppppp" => &[
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
        ],
        "pppp" => &[
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
            "dynamicPiano",
        ],
        "ppp" => &["dynamicPiano", "dynamicPiano", "dynamicPiano"],
        "pp" => &["dynamicPiano", "dynamicPiano"],
        "p" => &["dynamicPiano"],
        "mp" => &["dynamicMezzo", "dynamicPiano"],
        "mf" => &["dynamicMezzo", "dynamicForte"],
        "f" => &["dynamicForte"],
        "ff" => &["dynamicForte", "dynamicForte"],
        "fff" => &["dynamicForte", "dynamicForte", "dynamicForte"],
        "ffff" => &[
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
        ],
        "fffff" => &[
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
        ],
        "ffffff" => &[
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
        ],
        "fp" => &["dynamicForte", "dynamicPiano"],
        "pf" => &["dynamicPiano", "dynamicForte"],
        "sf" => &["dynamicSforzando", "dynamicForte"],
        "sfz" => &["dynamicSforzando", "dynamicForte", "dynamicZ"],
        "sff" => &["dynamicSforzando", "dynamicForte", "dynamicForte"],
        "sffz" => &[
            "dynamicSforzando",
            "dynamicForte",
            "dynamicForte",
            "dynamicZ",
        ],
        "sfff" => &[
            "dynamicSforzando",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
        ],
        "sfffz" => &[
            "dynamicSforzando",
            "dynamicForte",
            "dynamicForte",
            "dynamicForte",
            "dynamicZ",
        ],
        "sfp" => &["dynamicSforzando", "dynamicForte", "dynamicPiano"],
        "sfpp" => &[
            "dynamicSforzando",
            "dynamicForte",
            "dynamicPiano",
            "dynamicPiano",
        ],
        "rfz" => &["dynamicRinforzando", "dynamicForte", "dynamicZ"],
        "rf" => &["dynamicRinforzando", "dynamicForte"],
        "fz" => &["dynamicForte", "dynamicZ"],
        "m" => &["dynamicMezzo"],
        "r" => &["dynamicRinforzando"],
        "s" => &["dynamicSforzando"],
        "z" => &["dynamicZ"],
        "n" => &["dynamicNiente"],
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fragment {
    Symbols(Vec<&'static str>),
    Text {
        text: String,
        bold: bool,
        italic: bool,
    },
}

fn push_text(fragments: &mut Vec<Fragment>, text: &mut String, bold: bool, italic: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(Fragment::Text {
        text: last,
        bold: last_bold,
        italic: last_italic,
    }) = fragments.last_mut()
    {
        if *last_bold == bold && *last_italic == italic {
            last.push_str(text);
            text.clear();
            return;
        }
    }
    fragments.push(Fragment::Text {
        text: core::mem::take(text),
        bold,
        italic,
    });
}

/// `TextBase::createBlocks` (`dom/textbase.cpp:1659-1765`), reduced to the
/// fragments it inserts for dynamic markup.
pub(crate) fn parse_markup(markup: &str) -> Vec<Fragment> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Text,
        Tag,
        Entity,
    }

    let mut fragments = Vec::new();
    let mut text = String::new();
    let mut token = String::new();
    let mut symbol = String::new();
    let mut state = State::Text;
    let mut in_symbol = false;
    let mut bold = false;
    let mut italic = true;

    for character in markup.chars() {
        match state {
            State::Text => match character {
                '<' => {
                    push_text(&mut fragments, &mut text, bold, italic);
                    state = State::Tag;
                    token.clear();
                }
                '&' => {
                    if !in_symbol {
                        push_text(&mut fragments, &mut text, bold, italic);
                    }
                    state = State::Entity;
                    token.clear();
                }
                _ => {
                    if in_symbol {
                        symbol.push(character);
                    } else {
                        text.push(character);
                    }
                }
            },
            State::Tag => {
                if character == '>' {
                    state = State::Text;
                    match token.as_str() {
                        "sym" => {
                            in_symbol = true;
                            symbol.clear();
                        }
                        "/sym" => {
                            in_symbol = false;
                            if let Some(g) = glyph(&symbol) {
                                if let Some(Fragment::Symbols(symbols)) = fragments.last_mut() {
                                    symbols.push(g.name);
                                } else {
                                    fragments.push(Fragment::Symbols(alloc::vec![g.name]));
                                }
                            }
                        }
                        "b" => bold = true,
                        "/b" => bold = false,
                        "i" => italic = true,
                        "/i" => italic = false,
                        _ => {}
                    }
                } else {
                    token.push(character);
                }
            }
            State::Entity => {
                if character == ';' {
                    state = State::Text;
                    if let Some(decoded) = decode_entity(&token) {
                        if in_symbol {
                            symbol.push(decoded);
                        } else {
                            text.push(decoded);
                        }
                    }
                } else {
                    token.push(character);
                }
            }
        }
    }
    push_text(&mut fragments, &mut text, bold, italic);
    fragments
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        _ => {
            let value = entity.strip_prefix('#')?;
            let code = match value.strip_prefix('x').or_else(|| value.strip_prefix('X')) {
                Some(hexadecimal) => u32::from_str_radix(hexadecimal, 16).ok()?,
                None => value.parse::<u32>().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// Edwin's space advance (278 font units; the generated subset omits the
/// outline-less space glyph and its fallback advance would be half an em).
const EDWIN_SPACE_ADVANCE: i32 = 278;

pub(crate) fn char_advance(codepoint: u16, em: i32, bold: bool) -> i32 {
    if codepoint == u16::from(b' ') {
        EDWIN_SPACE_ADVANCE * em / i32::from(UPEM)
    } else {
        text_advance(codepoint, em, bold)
    }
}

fn run_width(text: &str, em: i32, bold: bool) -> i32 {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .map(|codepoint| char_advance(codepoint, em, bold))
        .sum()
}

fn ink_bounds(text: &str, em: i32, bold: bool) -> (i32, i32) {
    let mut pen = 0;
    let mut left = i32::MAX;
    let mut right = 0;
    for character in text.chars() {
        let Some(codepoint) = u16::try_from(character).ok() else {
            continue;
        };
        if let Some(g) = text_glyph(codepoint, bold) {
            left = left.min(pen + i32::from(g.bbox[0]) * em / i32::from(UPEM));
            right = right.max(pen + i32::from(g.bbox[2]) * em / i32::from(UPEM));
        }
        pen += char_advance(codepoint, em, bold);
    }
    (if left == i32::MAX { 0 } else { left }, right)
}

fn glyph_box(g: &Glyph, sym_mag: i32) -> (i32, i32) {
    let scale = |units: i16| units_to_fixed(units) * sym_mag / 1024;
    (scale(g.bbox[0]), scale(g.bbox[2]))
}

fn symbol_advance(g: &Glyph, sym_mag: i32) -> i32 {
    units_to_fixed(g.advance) * sym_mag / 1024
}

struct LaidFragment<'a> {
    fragment: &'a Fragment,
    pos: i32,
    ink_left: i32,
    ink_right: i32,
}

/// Draws a custom dynamic. Returns `false` when nothing can be drawn.
pub(crate) fn place_dynamic(
    out: &mut DisplayList,
    markup: &str,
    subtype: Option<&str>,
    anchor_x: i32,
    baseline: i32,
    spec: &crate::layout::PageSpec,
    staff_mag: i32,
) -> bool {
    let fragments = parse_markup(markup);
    if fragments.is_empty() {
        return false;
    }
    let text_em = text_font_em(spec, DYNAMICS_FONT_SIZE, true);
    let size = spec.dynamics_size.unwrap_or(1.0);
    let sym_mag = ((size * 1024.0) as i32).max(1);
    let subtype_glyph = subtype
        .filter(|tag| *tag != "other-dynamics")
        .and_then(dynamic_glyph)
        .and_then(glyph);

    let mut laid = Vec::with_capacity(fragments.len());
    let mut pen = 0;
    for fragment in &fragments {
        let (advance, ink_left, ink_right) = match fragment {
            Fragment::Symbols(names) => {
                let mut advance = 0;
                let mut left = i32::MAX;
                let mut right = i32::MIN;
                for name in names {
                    let Some(g) = glyph(name) else {
                        continue;
                    };
                    let (gl, gr) = glyph_box(g, sym_mag);
                    left = left.min(advance + gl);
                    right = right.max(advance + gr);
                    advance += symbol_advance(g, sym_mag);
                }
                if left == i32::MAX {
                    continue;
                }
                if let Some(type_glyph) = subtype_glyph {
                    // `layoutTextBlock` uses `symShapeWithCutouts` of the
                    // dynamic type for every music-symbol fragment
                    // (`textlayout.cpp:363-370`).
                    let (gl, gr) = glyph_box(type_glyph, sym_mag);
                    (advance, gl, gr)
                } else {
                    (advance, left, right)
                }
            }
            Fragment::Text { text, bold, .. } => {
                let advance = run_width(text, text_em, *bold);
                let (left, right) = ink_bounds(text, text_em, *bold);
                (advance, left, right)
            }
        };
        let pos = pen;
        pen += advance;
        laid.push(LaidFragment {
            fragment,
            pos,
            ink_left,
            ink_right,
        });
    }
    if laid.is_empty() {
        return false;
    }
    let block_left = laid.iter().map(|f| f.pos + f.ink_left).min().unwrap();
    let block_right = laid.iter().map(|f| f.pos + f.ink_right).max().unwrap();

    // All block geometry is computed in unscaled staff spaces. Horizontal
    // offsets are reduced once at placement with `staff_len`; the vertical
    // size of glyphs and text stays natural for `scale_staff_range`, which
    // scales it once with the staff magnitude (as for StaffText).
    let head = glyph("noteheadBlack")
        .map(|head| units_to_fixed(head.bbox[2] - head.bbox[0]))
        .unwrap_or(SP);
    let center = head / 2;
    let centered = center - (block_left + block_right) / 2;

    let reference = reference_symbols(subtype);
    let matched = reference.and_then(|reference| {
        laid.iter()
            .find(|f| matches!(&f.fragment, Fragment::Symbols(names) if *names == reference))
            .map(|f| f.pos)
    });

    let optical = subtype_glyph.and_then(|g| {
        let (x, _) = scoretk_smufl::anchor(g, "opticalCenter")?;
        (x != 0).then(|| units_to_fixed(x) * sym_mag / 1024)
    });
    let subtype_center = subtype_glyph.map(|g| {
        let (left, right) = glyph_box(g, sym_mag);
        (left + right) / 2
    });
    let x0 = match (matched, optical) {
        (Some(pos), Some(optical)) => center - optical - pos,
        (_, Some(optical)) => centered + subtype_center.unwrap_or(0) - optical,
        _ => centered,
    };

    for fragment in laid {
        match fragment.fragment {
            Fragment::Symbols(names) => {
                let mut offset = fragment.pos;
                for name in names {
                    let Some(g) = glyph(name) else {
                        continue;
                    };
                    if let Some(index) = glyph_index(name) {
                        let x = anchor_x + staff_len(x0 + offset, staff_mag);
                        out.push(DisplayItem::glyph_mag(
                            ItemKind::Dynamic,
                            index,
                            x,
                            baseline,
                            sym_mag,
                        ));
                    }
                    offset += symbol_advance(g, sym_mag);
                }
            }
            Fragment::Text { text, bold, italic } => {
                let mut x = anchor_x + staff_len(x0 + fragment.pos, staff_mag);
                for character in text.chars() {
                    let Some(codepoint) = u16::try_from(character).ok() else {
                        continue;
                    };
                    if text_glyph(codepoint, *bold).is_some() {
                        out.push(DisplayItem::text_styled(
                            ItemKind::Dynamic,
                            codepoint,
                            x,
                            baseline,
                            text_em,
                            *bold,
                            *italic,
                        ));
                    }
                    x += staff_len(char_advance(codepoint, text_em, *bold), staff_mag);
                }
            }
        }
    }
    true
}
