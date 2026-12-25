// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/textlayout.cpp`
// (`TextLayout::layoutBaseTextBase1`, `textHorizontalLayout`) et
// `engraving/rendering/score/boxlayout.cpp` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Print-page layout of the title-frame credits, inside the `VBox` margins.
//!
//! `TextLayout::layoutBaseTextBase1` (`textlayout.cpp:80-135`) places every
//! `Text` child of a `VBox` on its own:
//!
//! - `yoff = topMargin * DPMM` and `h = height - (topMargin + bottomMargin) *
//!   DPMM` (`:88-97`); a `TOP` text starts at `yoff - bb.top()` (`:118-120`)
//!   and a `BOTTOM` text ends at `yoff + h - bb.bottom()` (`:111-113`);
//! - the `Text` style offset is added to the item position:
//!   `subTitleOffset` is `(0, 10 mm)` (`styledef.cpp:850-851`,
//!   `textstyle.cpp:78`), converted to internal units by `styleValue`
//!   (`engravingobject.cpp:791-793`: `* DPMM` for a non-spatium-dependent
//!   text, `titleFontSpatiumDependent` is false);
//! - horizontal alignment uses `layoutWidth = parent->width() -
//!   (leftMargin + rightMargin) * DPMM` and `leftMargin = leftMargin * DPMM`
//!   (`textlayout.cpp:181-188`); `BoxLayout::layoutVBox` gives the frame the
//!   system width (`boxlayout.cpp:112-114`).
//!
//! Collision avoidance is our protection, not MuseScore's: it stays, but on
//! paper it only triggers when the real ink boxes intersect. With zero
//! margins and no intersecting ink the margins path is a no-op (apart from
//! the subtitle style offset fixed here).

use alloc::vec::Vec;

use scoretk_core::model::{Credit, CreditJustify, CreditStyle, CreditValign};

use crate::layout::{text_cap_height, PageSpec};
use crate::style::SP;

use super::{CreditLayout, CreditLine, DescendedCredit};

/// `subTitleOffset` (`styledef.cpp:850-851`).
const SUBTITLE_OFFSET_MM: f64 = 10.0;

struct BlockLine {
    line: crate::rich_text::Line,
    em: i32,
    y: i32,
}

struct Block {
    lines: Vec<BlockLine>,
    align: u8,
    top: i32,
    height: i32,
    bottom_aligned: bool,
    /// `Frame`, `instrument_excerpt`…: its style anchors it at the frame top
    /// independently (`TextLayout::layoutBaseTextBase1`, `textlayout.cpp:
    /// 88-97,111-119`); MuseScore lets it share the frame with the other
    /// credits, so our collision pass leaves it fixed.
    own_top: bool,
}

fn to_fixed_mm(spec: &PageSpec, value: f64) -> i32 {
    (value / spec.spatium_mm.max(0.1) * SP as f64 + 0.5) as i32
}

fn align_of(justify: CreditJustify) -> u8 {
    match justify {
        CreditJustify::Left => 0,
        CreditJustify::Center => 1,
        CreditJustify::Right => 2,
    }
}

fn line_x_range(
    block: &Block,
    line: &BlockLine,
    content_left: i32,
    content_right: i32,
) -> (i32, i32) {
    let width = line.line.advance;
    let pen = match block.align {
        1 => content_left + (content_right - content_left) / 2 - width / 2,
        2 => content_right - width,
        _ => content_left,
    };
    (pen + line.line.ink_left, pen + line.line.ink_right)
}

/// Real ink box of a block: `(left, top, right, bottom)`.
fn ink_box(block: &Block, content_left: i32, content_right: i32) -> (i32, i32, i32, i32) {
    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
    for line in &block.lines {
        if !line.line.has_ink {
            continue;
        }
        let (x0, x1) = line_x_range(block, line, content_left, content_right);
        let line_top = block.top + line.y;
        let baseline = line_top + line.line.cap;
        let y0 = baseline + line.line.top;
        let y1 = baseline + line.line.bottom;
        left = left.min(x0);
        top = top.min(y0);
        right = right.max(x1);
        bottom = bottom.max(y1);
    }
    if left == i32::MAX {
        let x = match block.align {
            1 => content_left + (content_right - content_left) / 2,
            2 => content_right,
            _ => content_left,
        };
        (x, block.top, x, block.top + block.height)
    } else {
        (left, top, right, bottom)
    }
}

fn intersects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn paper_block(
    credit: &Credit,
    spec: &PageSpec,
    width: i32,
    content_top: i32,
    content_bottom: i32,
) -> Option<Block> {
    let size = credit
        .font_size
        .unwrap_or_else(|| credit.style.default_font_size());
    let base = crate::rich_text::BaseStyle::new(size);
    let mut lines: Vec<BlockLine> = Vec::new();
    for raw in crate::rich_text::split_lines(
        &credit.text,
        base,
        crate::rich_text::Sizing::Frame(spec),
        1024,
    ) {
        for line in crate::rich_text::wrap_line(raw, width.max(1), 1024) {
            let em = line.em.max(1);
            // `TextLayout::layoutBaseTextBase1`: `y += t.lineSpacing()`;
            // lines are anchored by their tops, hence the cap correction.
            let y = lines.last().map_or(0, |previous| {
                previous.y + em + text_cap_height("M", previous.em, false)
                    - text_cap_height("M", em, false)
            });
            lines.push(BlockLine { line, em, y });
        }
    }
    let last = lines.last()?;
    let height = last.y + last.em;
    let offset = if matches!(credit.style, CreditStyle::Subtitle) {
        to_fixed_mm(spec, SUBTITLE_OFFSET_MM)
    } else {
        0
    };
    let bottom_aligned = credit.valign == CreditValign::Bottom;
    let top = if bottom_aligned {
        content_bottom + offset - height
    } else {
        content_top + offset
    };
    Some(Block {
        lines,
        align: align_of(credit.justify),
        top,
        height,
        bottom_aligned,
        own_top: matches!(credit.style, CreditStyle::Other(_)),
    })
}

pub(super) fn layout_credits(credits: &[Credit], spec: &PageSpec, page: usize) -> CreditLayout {
    let margins = spec.title_frame_margins.unwrap_or_default();
    let left = to_fixed_mm(spec, margins.left);
    let right = to_fixed_mm(spec, margins.right);
    let top = to_fixed_mm(spec, margins.top);
    let bottom = to_fixed_mm(spec, margins.bottom);
    let content_left = spec.margin_left + left;
    let content_right = spec.margin_left + spec.printable_width - right;
    let width = (content_right - content_left).max(1);
    // VBox height is `title_frame_height - frameSystemDistance`.
    let frame_bottom = spec.margin_top
        + spec
            .title_frame_height
            .saturating_sub(spec.title_frame_bottom_gap);
    let content_top = spec.margin_top + top;
    let content_bottom = frame_bottom - bottom;

    let mut blocks: Vec<Block> = credits
        .iter()
        .filter(|credit| credit.page as usize == page + 1 && !credit.text.plain().is_empty())
        .filter_map(|credit| paper_block(credit, spec, width, content_top, content_bottom))
        .collect();
    if blocks.is_empty() {
        return CreditLayout {
            lines: Vec::new(),
            descended: Vec::new(),
        };
    }

    let gap = SP / 2;
    let top_indices: Vec<usize> = (0..blocks.len())
        .filter(|&index| !blocks[index].bottom_aligned && !blocks[index].own_top)
        .collect();
    let bottom_indices: Vec<usize> = (0..blocks.len())
        .filter(|&index| blocks[index].bottom_aligned)
        .collect();

    // Every top-aligned text first stands at its style anchor (frame top
    // plus the style offset); only a real ink intersection pushes it down.
    let mut placed_top: Vec<(i32, i32, i32, i32)> = Vec::new();
    for &index in &top_indices {
        for _ in 0..=blocks.len() {
            let box_ = ink_box(&blocks[index], content_left, content_right);
            let Some(overlap) = placed_top.iter().find(|&&other| intersects(other, box_)) else {
                break;
            };
            let shift = overlap.3 + gap - box_.1;
            if shift <= 0 {
                break;
            }
            blocks[index].top += shift;
        }
        placed_top.push(ink_box(&blocks[index], content_left, content_right));
    }

    // Bottom-aligned texts finish at the frame bottom margin; if their real
    // ink overlaps, stack them upward from that edge as before.
    for &index in &bottom_indices {
        blocks[index].top = content_bottom - blocks[index].height;
    }
    let bottom_conflict = bottom_indices.iter().enumerate().any(|(position, &index)| {
        let box_ = ink_box(&blocks[index], content_left, content_right);
        bottom_indices[position + 1..]
            .iter()
            .any(|&other| intersects(box_, ink_box(&blocks[other], content_left, content_right)))
    });
    let group_height = if bottom_conflict {
        bottom_indices
            .iter()
            .map(|&index| blocks[index].height)
            .sum::<i32>()
            + gap * (bottom_indices.len() as i32 - 1)
    } else {
        bottom_indices
            .iter()
            .map(|&index| blocks[index].height)
            .max()
            .unwrap_or(0)
    };
    if bottom_conflict {
        let mut cursor = content_bottom;
        for &index in bottom_indices.iter().rev() {
            blocks[index].top = cursor - blocks[index].height;
            cursor = blocks[index].top - gap;
        }
    }

    // Our protection against a bottom credit running into a top one: shift
    // the bottom group down only when the ink boxes really intersect.
    let hits_top = bottom_indices.iter().any(|&index| {
        let bottom_box = ink_box(&blocks[index], content_left, content_right);
        top_indices.iter().any(|&top_index| {
            intersects(
                ink_box(&blocks[top_index], content_left, content_right),
                bottom_box,
            )
        })
    });

    let mut descended = Vec::new();
    if hits_top {
        let top_bottom = top_indices
            .iter()
            .map(|&index| blocks[index].top + blocks[index].height)
            .max()
            .unwrap_or(content_top);
        let shift = top_bottom + gap + group_height - content_bottom;
        if shift > 0 {
            for &index in &bottom_indices {
                blocks[index].top += shift;
            }
            for &index in &bottom_indices {
                for line in &blocks[index].lines {
                    let (x0, x1) = line_x_range(&blocks[index], line, content_left, content_right);
                    descended.push(DescendedCredit {
                        x0,
                        x1,
                        bottom: blocks[index].top + line.y + line.em,
                    });
                }
            }
        }
    }

    let centre = content_left + (content_right - content_left) / 2;
    let mut lines = Vec::new();
    for block in &blocks {
        for line in &block.lines {
            lines.push(CreditLine {
                line: line.line.clone(),
                x: match block.align {
                    1 => centre,
                    2 => content_right,
                    _ => content_left,
                },
                y: block.top + line.y,
                em: line.em,
                align: block.align,
            });
        }
    }
    CreditLayout { lines, descended }
}
