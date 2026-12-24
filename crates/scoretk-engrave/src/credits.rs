// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: it lays out the title-frame credits on the page.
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

//! Title-frame credits (`Score::engraving::credits`).
//!
//! A credit is drawn in the vertical frame above the first system. Its style
//! sets a preferred horizontal alignment (`justify`) and a preferred vertical
//! anchor (`valign`), but the text itself can be wider than the printable
//! width or share its anchor with another credit (composer on the right,
//! lyricist on the left). Drawing every credit at its preferred anchor made
//! the runs overlap as soon as their combined width exceeded the page, and
//! the overlap grew with the text scale.
//!
//! [`layout_credits`] wraps every text at the printable width, keeps the
//! preferred anchors when they are compatible, and otherwise stacks the
//! bottom-aligned credits upward (or the top-aligned ones downward) so that
//! every pair of text boxes is disjoint and horizontally separated by at
//! least one em. The returned boxes drive both the drawing pass and the
//! height reserved for the frame.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use scoretk_core::model::{Credit, CreditJustify, CreditStyle};

use crate::layout::{text_cap_height, text_em, text_ink_bounds, text_run_width, PageSpec};
use crate::style::SP;

/// One drawn line of a credit, in page coordinates (1/1024 staff space).
pub(crate) struct CreditLine {
    pub text: String,
    /// Left edge, centre or right edge of the line, according to `align`.
    pub x: i32,
    /// Top of the text box; the baseline is `y + cap height`.
    pub y: i32,
    pub em: i32,
    /// 0 = left, 1 = centre, 2 = right (same convention as `place_text`).
    pub align: u8,
    pub bold: bool,
}

/// One bottom-aligned credit that had to be moved below a top-aligned one.
/// `x0`/`x1` is its ink interval and `bottom` the bottom of its text box, in
/// page coordinates (1/1024 staff space): the first system must keep its ink
/// clear of that box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DescendedCredit {
    pub x0: i32,
    pub x1: i32,
    pub bottom: i32,
}

/// The title-frame texts of one page, in drawing order.
pub(crate) struct CreditLayout {
    pub lines: Vec<CreditLine>,
    /// Bottom-aligned credits the collision pass moved down, with their final
    /// page boxes.
    pub descended: Vec<DescendedCredit>,
}

/// Height of one text line at the page's text scale.
///
/// `text_em` already carries the caller's text multiplier; the automatic
/// screen fit of a title frame applies on top of it.
pub(crate) fn frame_text_em(spec: &PageSpec, font_size: f64) -> i32 {
    // Frame text (title, composer, copyright) is spatium-independent:
    // `titleFontSpatiumDependent` and its siblings are false
    // (`styledef.cpp:829-880,1550-1600`), so its physical point size is
    // divided by the page's own spatium.
    (text_em(font_size, spec.spatium_mm, false, spec.user_text_scale) as f64 * spec.text_scale)
        as i32
}

/// One wrapped line of a block, `y` below the block's top.
struct BlockLine {
    text: String,
    em: i32,
    y: i32,
}

struct Block {
    lines: Vec<BlockLine>,
    /// Largest em of the lines.
    em: i32,
    align: u8,
    /// Desired top for a top-aligned block.
    top: i32,
    /// Distance from the block's top to its bottom.
    height: i32,
    bottom_aligned: bool,
    /// A style of its own at the top of the frame (`Frame`,
    /// `instrument_excerpt`…): `TextLayout::layoutBaseTextBase1`
    /// (`textlayout.cpp:88-97,111-119`) aligns every child text of a `VBox`
    /// independently from the frame top (`yoff = topMargin - bb.top()`), so
    /// it must not be pushed below a preceding title.
    own_top: bool,
    bold: bool,
}

impl Block {
    /// Horizontal ink interval of one line, at the page's margins.
    ///
    /// Alignment is based on the advance width (as `place_text` does), but
    /// the collision test uses the glyph ink bounds so two runs whose
    /// advances only touch do not overlap on the page.
    fn line_x_range(&self, line: &BlockLine, spec: &PageSpec) -> (i32, i32) {
        let centre = spec.margin_left + spec.printable_width / 2;
        let right = spec.margin_left + spec.printable_width;
        let width = text_run_width(&line.text, line.em, self.bold, false);
        let pen = match self.align {
            1 => centre - width / 2,
            2 => right - width,
            _ => spec.margin_left,
        };
        let (ink_left, ink_right) = text_ink_bounds(&line.text, line.em, self.bold, false);
        (pen + ink_left, pen + ink_right)
    }

    /// Horizontal ink interval of the whole block, at the page's margins.
    fn x_range(&self, spec: &PageSpec) -> (i32, i32) {
        let mut left = i32::MAX;
        let mut end = i32::MIN;
        for line in &self.lines {
            let (ink_left, ink_right) = self.line_x_range(line, spec);
            left = left.min(ink_left);
            end = end.max(ink_right);
        }
        if left == i32::MAX {
            (spec.margin_left, spec.margin_left)
        } else {
            (left, end)
        }
    }
}

fn justify_align(justify: CreditJustify) -> u8 {
    match justify {
        CreditJustify::Left => 0,
        CreditJustify::Center => 1,
        CreditJustify::Right => 2,
    }
}

/// Splits one logical line so that every output line fits `max_width`.
/// Also used by the staff-text placement to keep a long annotation inside
/// the page (`layout.rs`).
pub(crate) fn wrap_line(line: &str, em: i32, max_width: i32, italic: bool) -> Vec<String> {
    wrap_line_weighted(line, em, max_width, false, italic)
}

fn wrap_line_weighted(
    line: &str,
    em: i32,
    max_width: i32,
    bold: bool,
    italic: bool,
) -> Vec<String> {
    let line = line.trim_end();
    if line.trim().is_empty() {
        return Vec::new();
    }
    if max_width <= 0 || text_run_width(line, em, bold, italic) <= max_width {
        return alloc::vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            let mut candidate = current.clone();
            candidate.push(' ');
            candidate.push_str(word);
            candidate
        };
        if text_run_width(&candidate, em, bold, italic) <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            out.push(core::mem::take(&mut current));
        }
        if text_run_width(word, em, bold, italic) <= max_width {
            current = word.to_string();
            continue;
        }
        // A single word longer than the page: break it on a character
        // boundary so no line can overflow the printable width.
        let mut chunk = String::new();
        for character in word.chars() {
            let mut candidate = chunk.clone();
            candidate.push(character);
            if !chunk.is_empty() && text_run_width(&candidate, em, bold, italic) > max_width {
                out.push(core::mem::take(&mut chunk));
            }
            chunk.push(character);
        }
        current = chunk;
    }
    if !current.is_empty() {
        out.push(current);
    }
    if out.is_empty() {
        out.push(line.to_string());
    }
    out
}

/// The logical lines of a credit with the point size of each.
///
/// MuseScore sizes every fragment on its own (`TextLayout::layoutTextBlock`);
/// here a line takes the size in effect at its start, so a change in the
/// middle of a line is not drawn.
fn sized_lines(credit: &Credit) -> Vec<(String, f64)> {
    let base = credit
        .font_size
        .unwrap_or_else(|| credit.style.default_font_size());
    let mut lines: Vec<(String, Option<f64>)> = alloc::vec![(String::new(), None)];
    for fragment in credit.text.fragments() {
        let size = fragment.format.font_size.unwrap_or(base);
        for (index, part) in fragment.text.split('\n').enumerate() {
            if index > 0 {
                lines.push((String::new(), None));
            }
            if let Some((text, line_size)) = lines.last_mut() {
                if !part.is_empty() {
                    line_size.get_or_insert(size);
                    text.push_str(part);
                }
            }
        }
    }
    lines
        .into_iter()
        .map(|(text, size)| (text, size.unwrap_or(base)))
        .collect()
}

fn block_for(credit: &Credit, spec: &PageSpec, subtitle_top: i32) -> Option<Block> {
    let bold = spec.credit_bold_runs
        && credit
            .text
            .fragments()
            .iter()
            .all(|fragment| fragment.format.bold);
    let mut lines: Vec<BlockLine> = Vec::new();
    for (line, size) in sized_lines(credit) {
        let em = frame_text_em(spec, size);
        if em <= 0 {
            continue;
        }
        for text in wrap_line_weighted(&line, em, spec.printable_width, bold, false) {
            // Baselines are one em of the lower line apart
            // (`layoutBaseTextBase1`, `y += t.lineSpacing()`); the run is
            // placed by its top, hence the difference of cap heights.
            let y = lines.last().map_or(0, |previous| {
                previous.y + em + text_cap_height("M", previous.em, bold)
                    - text_cap_height("M", em, bold)
            });
            lines.push(BlockLine { text, em, y });
        }
    }
    let last = lines.last()?;
    let height = last.y + last.em;
    let em = lines.iter().map(|line| line.em).max()?;
    let top = match credit.style {
        CreditStyle::Title => spec.margin_top,
        CreditStyle::Subtitle => subtitle_top,
        CreditStyle::Other(_) => spec.margin_top,
        CreditStyle::Composer | CreditStyle::Lyricist => spec.margin_top,
    };
    Some(Block {
        lines,
        em,
        align: justify_align(credit.justify),
        top,
        height,
        bottom_aligned: credit.valign == scoretk_core::model::CreditValign::Bottom,
        own_top: matches!(credit.style, CreditStyle::Other(_)),
        bold,
    })
}

fn build_blocks(credits: &[Credit], spec: &PageSpec, page: usize) -> Vec<Block> {
    let visible: Vec<&Credit> = credits
        .iter()
        .filter(|credit| credit.page as usize == page + 1 && !credit.text.plain().is_empty())
        .collect();
    // Title first, so a subtitle starts below the title's real height even
    // when the title wraps over several lines.
    let title_em = visible
        .iter()
        .find(|credit| matches!(credit.style, CreditStyle::Title))
        .map(|credit| {
            let size = sized_lines(credit).first().map_or(0.0, |line| line.1);
            frame_text_em(spec, size)
        })
        .unwrap_or(SP * 4);
    let subtitle_top = spec.margin_top + title_em + SP / 2;
    visible
        .iter()
        .filter_map(|credit| block_for(credit, spec, subtitle_top))
        .collect()
}

fn is_top_aligned(block: &Block) -> bool {
    !block.bottom_aligned
}

/// Minimum horizontal gap between two ink runs: half an em of the larger
/// text. Closer than that, two runs read as a single word.
fn ink_clearance(first: i32, second: i32) -> i32 {
    first.max(second) / 2
}

/// True when two ink runs `(x0, x1, em)` keep less than [`ink_clearance`]
/// between them.
fn too_close(left: (i32, i32, i32), right: (i32, i32, i32)) -> bool {
    let overlap_x = left.1.min(right.1) - left.0.max(right.0);
    overlap_x > -ink_clearance(left.2, right.2)
}

/// Lays out the visible credits and returns their disjoint text lines.
///
/// The preferred top/bottom anchors of the styles are honoured whenever the
/// boxes keep half an em of horizontal clearance; otherwise the credits
/// sharing an anchor are stacked on successive lines and the frame grows by
/// the same amount.
pub(crate) fn layout_credits(credits: &[Credit], spec: &PageSpec, page: usize) -> CreditLayout {
    let mut blocks = build_blocks(credits, spec, page);
    if blocks.is_empty() {
        return CreditLayout {
            lines: Vec::new(),
            descended: Vec::new(),
        };
    }
    let mut descended = Vec::new();
    let gap = SP / 2;
    let top = spec.margin_top;
    let frame_bottom = top
        + spec
            .title_frame_height
            .saturating_sub(spec.frame_system_distance);

    // Top-aligned credits flow downward from their preferred top, except a
    // text whose own style anchors it at the frame top (`Frame`,
    // `instrument_excerpt`): `TextLayout::layoutBaseTextBase1`
    // (`textlayout.cpp:88-97,111-119`) places each `VBox` text independently
    // at `yoff = topMargin - bb.top()`.
    let mut cursor = top;
    for block in blocks.iter_mut().filter(|block| is_top_aligned(block)) {
        if block.own_top {
            continue;
        }
        let y = block.top.max(cursor);
        block.top = y;
        cursor = y + block.height + gap;
    }
    let top_bottom = blocks
        .iter()
        .filter(|block| is_top_aligned(block))
        .map(|block| block.top + block.height)
        .max()
        .unwrap_or(top);

    let bottom_count = blocks.iter().filter(|block| !is_top_aligned(block)).count();
    if bottom_count > 0 {
        let tallest = blocks
            .iter()
            .filter(|block| !is_top_aligned(block))
            .map(|block| block.height)
            .max()
            .unwrap_or(0);
        // Two credits may share the bottom edge only if their ink boxes keep
        // half an em (of the larger text) of horizontal clearance. A mere
        // non-intersection is not enough: "Adolphe Adam" followed by
        // "Arrangement : John Rutter" would then read as a single word.
        let ranges: Vec<(i32, i32, i32)> = blocks
            .iter()
            .filter(|block| !is_top_aligned(block))
            .map(|block| {
                let (left, right) = block.x_range(spec);
                (left, right, block.em)
            })
            .collect();
        let conflict = ranges.iter().enumerate().any(|(index, left)| {
            ranges[index + 1..]
                .iter()
                .any(|right| too_close(*left, *right))
        });
        let group_height = if conflict {
            // Composer and lyricist share the bottom edge: stack them on
            // successive lines instead of letting their runs touch.
            blocks
                .iter()
                .filter(|block| !is_top_aligned(block))
                .map(|block| block.height)
                .sum::<i32>()
                + gap * (bottom_count as i32 - 1)
        } else {
            tallest
        };
        // MuseScore anchors a bottom-aligned text at the bottom of its frame
        // (`TextLayout::layoutBaseTextBase1`, textlayout.cpp:111-119) and
        // never moves it away from another text: the stored VBox height is
        // authoritative when `boxAutoSize` is off (boxlayout.cpp:115-126).
        let bottom = frame_bottom;
        if conflict {
            let mut cursor = bottom;
            for block in blocks
                .iter_mut()
                .filter(|block| !is_top_aligned(block))
                .rev()
            {
                block.top = cursor - block.height;
                cursor = block.top - gap;
            }
        } else {
            for block in blocks.iter_mut().filter(|block| !is_top_aligned(block)) {
                block.top = bottom - block.height;
            }
        }
        // Give way only when the group really runs into a top-aligned credit:
        // the ink boxes must keep half an em (of the larger text) apart and
        // overlap vertically. MuseScore tolerates the near misses this test
        // ignores, since it does not avoid collisions at all.
        let top_blocks: Vec<(i32, i32, i32, i32, i32)> = blocks
            .iter()
            .filter(|block| is_top_aligned(block))
            .map(|block| {
                let (left, right) = block.x_range(spec);
                (left, right, block.top, block.top + block.height, block.em)
            })
            .collect();
        let hits_top = blocks
            .iter()
            .filter(|block| !is_top_aligned(block))
            .any(|block| {
                let (left, right) = block.x_range(spec);
                top_blocks
                    .iter()
                    .any(|&(top_left, top_right, top, top_end, em)| {
                        let overlap_y =
                            (block.top + block.height).min(top_end) - block.top.max(top);
                        too_close((left, right, block.em), (top_left, top_right, em))
                            && overlap_y > 0
                    })
            });
        if hits_top {
            let shift = top_bottom + gap + group_height - bottom;
            if shift > 0 {
                for block in blocks.iter_mut().filter(|block| !is_top_aligned(block)) {
                    block.top += shift;
                }
                for block in blocks.iter().filter(|block| !is_top_aligned(block)) {
                    for line in &block.lines {
                        let (x0, x1) = block.line_x_range(line, spec);
                        descended.push(DescendedCredit {
                            x0,
                            x1,
                            bottom: block.top + line.y + line.em,
                        });
                    }
                }
            }
        }
    }

    let mut lines = Vec::new();
    for block in &blocks {
        for line in &block.lines {
            lines.push(CreditLine {
                text: line.text.clone(),
                x: match block.align {
                    1 => spec.margin_left + spec.printable_width / 2,
                    2 => spec.margin_left + spec.printable_width,
                    _ => spec.margin_left,
                },
                y: block.top + line.y,
                em: line.em,
                bold: block.bold,
                align: block.align,
            });
        }
    }
    CreditLayout { lines, descended }
}

/// Height the title frame needs so that every credit stays above the first
/// system at the current text scale.
///
/// `design_spatium_mm` is the spatium the credits (and their stored VBox
/// height) were authored at, i.e. the score's own. The VBox height is a
/// constant in staff spaces of that spatium, so it is only authoritative when
/// the page uses the same one; at another spatium (screen fit) the same
/// physical frame text needs more staff spaces and the frame must follow it.
pub(crate) fn title_frame_height(
    credits: &[Credit],
    spec: &PageSpec,
    design_spatium_mm: f64,
) -> i32 {
    if credits
        .iter()
        .all(|credit| credit.page != 1 || credit.text.plain().is_empty())
    {
        return spec.title_frame_height;
    }
    let layout = layout_credits(credits, spec, 0);
    let bottom = layout
        .lines
        .iter()
        .map(|line| line.y + line.em)
        .max()
        .unwrap_or(spec.margin_top);
    let required = (bottom - spec.margin_top + spec.frame_system_distance).max(0);
    // Port of `layout/layout.cpp` / `rendering/score/boxlayout.cpp` and
    // `pagelayout.cpp`: a VBox never clips its texts, it only keeps the
    // stored height when `boxAutoSize` is off (`boxlayout.cpp:115-126`).
    // 9118f199: at the score's own spatium, keep that stored height even when
    // the texts overflow it (the print reference does the same, and growing
    // it pushed a system of "God rest you merry gentlemen" to page 2).
    let same_spatium = (spec.spatium_mm - design_spatium_mm).abs() < 1e-6;
    if same_spatium
        && (spec.text_scale * spec.user_text_scale - 1.0).abs() < 1e-6
        && spec.title_frame_height > 0
    {
        return spec.title_frame_height;
    }
    // At another spatium (or another text scale) the stored height is no
    // longer in the page's units: let the texts push the frame.
    spec.title_frame_height.max(required)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::PageSpec;
    use crate::style::SP;
    use scoretk_core::model::text::{Credit, CreditStyle, RichText};

    fn spec_with_vbox() -> PageSpec {
        PageSpec {
            margin_top: 15 * SP / 2, // 7.5sp
            frame_system_distance: 7 * SP,
            // Stored VBox = 10sp, so frame = 10sp + 7sp.
            title_frame_height: 10 * SP + 7 * SP,
            text_scale: 1.0,
            user_text_scale: 1.0,
            ..PageSpec::default()
        }
    }

    fn credits_four_lines() -> alloc::vec::Vec<Credit> {
        let mut title = Credit::new(
            RichText::new("God rest you merry, gentlemen"),
            CreditStyle::Title,
        );
        title.page = 1;
        title.vbox_height = 10.0;
        let mut sub = Credit::new(RichText::new("Traditionnel anglais"), CreditStyle::Subtitle);
        sub.page = 1;
        sub.vbox_height = 10.0;
        let mut comp = Credit::new(RichText::new("David Willcocks"), CreditStyle::Composer);
        comp.page = 1;
        comp.vbox_height = 10.0;
        let mut poet = Credit::new(
            RichText::new("Orchestration : Jean-Rene Andre\nViolons 1 et 2"),
            CreditStyle::Lyricist,
        );
        poet.page = 1;
        poet.vbox_height = 10.0;
        alloc::vec![title, sub, comp, poet]
    }

    #[test]
    fn fixed_vbox_height_stays_at_score_value_at_scale_one() {
        // VBox height=10sp, boxAutoSize off (score value): do not grow from
        // text at 1:1 scale. (regression: "God rest you merry gentlemen"
        // violins part overflowed to page 2).
        let spec = spec_with_vbox();
        let got = title_frame_height(&credits_four_lines(), &spec, spec.spatium_mm);
        assert_eq!(got, 10 * SP + 7 * SP);
    }

    #[test]
    fn screen_spatium_grows_the_frame_beyond_the_stored_vbox() {
        // The stored VBox height is a constant in staff spaces of the score's
        // print spatium. On a screen page the spatium is 0.9144 mm (7.2 px at
        // 200 ppi) instead of 1.75 mm, so the same physical credit text is
        // nearly twice as tall in staff spaces: the frame must follow the
        // text instead of letting it reach the first system.
        let design = PageSpec::default().spatium_mm;
        let mut spec = spec_with_vbox();
        spec.spatium_mm = 7.2 * 25.4 / 200.0;
        let got = title_frame_height(&credits_four_lines(), &spec, design);
        assert!(
            got > 10 * SP + 7 * SP,
            "screen frame {got} must exceed the stored VBox"
        );
    }

    fn page_credit(text: &str, style: CreditStyle) -> Credit {
        let mut credit = Credit::new(RichText::new(text), style);
        credit.page = 1;
        credit
    }

    #[test]
    fn every_line_of_a_title_has_its_own_size() {
        // `<font size>` holds until the next one (`TextBase::createBlocks`)
        // and `layoutBaseTextBase1` advances by each line's own spacing.
        let spec = spec_with_vbox();
        let title = page_credit(
            "<font size=\"26\"/>Ave\n<font size=\"16\"/>Byrd\nvoices",
            CreditStyle::Title,
        );
        let lines = layout_credits(&[title], &spec, 0).lines;
        let big = frame_text_em(&spec, 26.0);
        let small = frame_text_em(&spec, 16.0);
        let ems: Vec<i32> = lines.iter().map(|line| line.em).collect();
        assert_eq!(ems, [big, small, small]);
        let baseline = |line: &CreditLine| line.y + text_cap_height("M", line.em, false);
        assert_eq!(baseline(&lines[1]) - baseline(&lines[0]), small);
        assert_eq!(baseline(&lines[2]) - baseline(&lines[1]), small);
    }

    #[test]
    fn a_size_changed_within_a_line_waits_for_the_next() {
        let spec = spec_with_vbox();
        let title = page_credit("Ave <font size=\"16\"/>Verum\nCorpus", CreditStyle::Title);
        let lines = layout_credits(&[title], &spec, 0).lines;
        let ems: Vec<i32> = lines.iter().map(|line| line.em).collect();
        let default = CreditStyle::Title.default_font_size();
        assert_eq!(
            ems,
            [frame_text_em(&spec, default), frame_text_em(&spec, 16.0)]
        );
    }

    #[test]
    fn inks_keep_half_an_em_of_clearance() {
        // Two runs of the same em: exactly half an em apart is allowed,
        // anything closer reads as one word.
        assert!(!too_close((0, 1000, 2000), (2000, 3000, 2000)));
        assert!(too_close((0, 1000, 2000), (1999, 2999, 2000)));
        // The larger text sets the clearance.
        assert!(too_close((0, 1000, 2000), (2999, 3999, 4000)));
        assert!(!too_close((0, 1000, 2000), (3000, 4000, 4000)));
    }

    #[test]
    fn descended_credit_reports_one_box_per_line() {
        // A narrow page and a short frame put the two-line bottom credit
        // under the title: every line gets its own box, one em apart, so the
        // first system is only held back by the ink under each line.
        let mut spec = spec_with_vbox();
        spec.printable_width = 30 * SP;
        spec.title_frame_height = 12 * SP;
        let mut two_lines = page_credit("NNNNNNNN\nOOOOOOOO", CreditStyle::Lyricist);
        two_lines.font_size = Some(12.0);
        let layout = layout_credits(
            &[page_credit("MMMM", CreditStyle::Title), two_lines],
            &spec,
            0,
        );
        assert_eq!(layout.descended.len(), 2);
        let em = frame_text_em(&spec, 12.0);
        assert_eq!(layout.descended[1].bottom - layout.descended[0].bottom, em);
        assert!(layout.descended.iter().all(|box_| box_.x1 > box_.x0));
    }
}
