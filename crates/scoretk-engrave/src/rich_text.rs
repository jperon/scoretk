// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/textbase.cpp` (`TextFragment::font`,
// `TextBase::createBlocks`), `engraving/rendering/score/textlayout.cpp`
// (`TextLayout::layoutTextBlock`) et `engraving/rendering/score/tdraw.cpp`
// (`TDraw::draw(const TextFragment&, ...)`) de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026. Les fragments riches du modèle remplacent les
// `TextFragment`/`TextBlock` du DOM.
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

//! Styled text runs: advances, ink boxes and decoration rules.
//!
//! A `RichText` is a sequence of `TextFragment`s, each carrying a face
//! (bold/italic), underline/strike flags and an optional explicit point size.
//! `TextFragment::font` (`dom/textbase.cpp:859-927`) selects the face and
//! point size of every fragment; `TextLayout::layoutTextBlock`
//! (`rendering/score/textlayout.cpp:282-380`) advances the pen by each
//! fragment's font metrics and grows the block's shape with the fragment's
//! tight bounding box. Underline and strike are font attributes painted by
//! `TDraw::draw(const TextFragment&, ...)` (`rendering/score/tdraw.cpp:1732-
//! 1766`) through `QPainter::drawText`: the decorator spans the fragment's
//! advance width and is positioned from the face's font metrics.
//!
//! Measurements on MuseScore 4.7.4 (offsets in 1/1000 em; `em` is the
//! fragment's point size converted to staff spaces at the page spatium):
//! - underline (`expression-1`, measure 4 `<u>text</u>`, 10 pt at 1.75 mm):
//!   reference SVG center y = 1793.09 units, stroke width = 10.19 units,
//!   baseline = 1775.0 units, em = 166.667 units -> center 108.9 units below
//!   the baseline (108-109/1000 em), thickness 61/1000 em; the three other
//!   faces measured on a synthetic 4.7.4 score give underline offsets
//!   109/109/111/123 and thickness 61/61/90/90 for Roman/Italic/Bold/
//!   BoldItalic (`Edwin-*.otf` `post.underlinePosition` -74/-73/-65/-73,
//!   `post.underlineThickness` 61/61/90/90);
//! - strike (same synthetic score): center 41.0 units above the baseline for
//!   all four faces (246/1000 em), thickness 61/61/90/90 (`OS/2`
//!   `yStrikeoutSize`, measured 10.19/15.03 units).
//!
//! The helper uses the existing worked-out Edwin helpers (`text_glyph`,
//! `text_run_width`, `text_ink_bounds`, `text_cap_height`, `text_descent`)
//! so a score without markup keeps the exact same advances and boxes.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{RichText, TextFormat};
use scoretk_smufl::{text_advance, text_glyph, UPEM};

use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::layout::{
    display_text, staff_len, text_cap_height, text_descent, text_ink_bounds, text_run_width,
    PageSpec,
};
use crate::style::SP;

/// Edwin's line spacing per 10000 em (`FontMetrics::lineSpacing`).
pub(crate) const EDWIN_LINE_SPACING: i32 = 12025;
/// Edwin's ascent per 1000 em (`hhea` table, `boxlayout.cpp:346-347`).
pub(crate) const EDWIN_ASCENT: i32 = 737;
/// Edwin's descent per 1000 em.
pub(crate) const EDWIN_DESCENT: i32 = 263;

/// One stretch of text with one face, size and decorations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    /// Display text, entities already decoded, without line breaks.
    pub text: String,
    /// Em in fixed staff spaces (unscaled by the staff magnitude: the
    /// display list stores the same em and `scale_staff` scales it once).
    pub em: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

/// A run placed on a line, with its own advances and ink extents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PositionedRun {
    pub run: Run,
    /// Pen offset from the line origin, in advance units.
    pub x: i32,
    /// Advance width of the run, in advance units.
    pub advance: i32,
    /// Ink interval relative to the run pen.
    pub ink_left: i32,
    pub ink_right: i32,
    /// Ink top/bottom relative to the baseline (negative above, positive
    /// below), empty when the run draws no glyph.
    pub top: Option<i32>,
    pub bottom: Option<i32>,
    /// Upright cap height used to anchor a top-aligned block (the face of an
    /// italic run only changes its ink, not the baseline).
    pub cap: i32,
    /// Upright descent used by the legacy block heights.
    pub descent: i32,
}

/// A laid-out line of styled runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub runs: Vec<PositionedRun>,
    /// Advance width of the line (pen from its start to its end).
    pub advance: i32,
    pub ink_left: i32,
    pub ink_right: i32,
    /// Ink top/bottom relative to the baseline (negative above, positive
    /// below). Zero when the line draws no glyph.
    pub top: i32,
    pub bottom: i32,
    pub has_ink: bool,
    /// Upright cap height of the line (top anchor to baseline).
    pub cap: i32,
    /// Upright descent used by the legacy frame heights.
    pub descent: i32,
    /// Largest em of the line (base em for an empty line).
    pub em: i32,
}

impl Line {
    /// Ink width (`right - left`).
    #[allow(dead_code)] // part of the rich-text ink-box API
    pub fn ink_width(&self) -> i32 {
        (self.ink_right - self.ink_left).max(0)
    }
    /// Ink height (`bottom - top`).
    #[allow(dead_code)] // part of the rich-text ink-box API
    pub fn ink_height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }
    /// `(left, top, right, bottom)` relative to the line origin and baseline.
    #[allow(dead_code)] // part of the rich-text ink-box API
    pub fn ink_box(&self) -> (i32, i32, i32, i32) {
        (self.ink_left, self.top, self.ink_right, self.bottom)
    }
}

/// Base text style before markup toggles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BaseStyle {
    pub size_pt: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl BaseStyle {
    pub(crate) const fn new(size_pt: f64) -> Self {
        Self {
            size_pt,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
        }
    }
}

/// Conversion from a point size to fixed staff spaces.
#[derive(Clone, Copy)]
pub(crate) enum Sizing<'a> {
    /// Frame text (`credits::frame_text_em`): spatium independent.
    Frame(&'a PageSpec),
    /// Notation text (`layout::text_font_em`).
    Notation {
        spec: &'a PageSpec,
        spatium_dependent: bool,
    },
}

impl Sizing<'_> {
    pub(crate) fn em(&self, size_pt: f64, _base_size_pt: f64) -> i32 {
        let em = match self {
            Self::Frame(spec) => crate::credits::frame_text_em(spec, size_pt),
            Self::Notation {
                spec,
                spatium_dependent,
            } => crate::layout::text_font_em(spec, size_pt, *spatium_dependent),
        };
        em.max(1)
    }

    fn base_em(&self, base_size_pt: f64, fallback: i32) -> i32 {
        let em = self.em(base_size_pt, base_size_pt);
        if em <= 0 {
            fallback.max(1)
        } else {
            em
        }
    }
}

/// Vertical ink of a run relative to its baseline (negative above). Same
/// integer arithmetic as the former `header_footer::run_ink_y`.
pub(crate) fn vertical_ink(
    text: &str,
    em: i32,
    bold: bool,
    italic: bool,
) -> (Option<i32>, Option<i32>) {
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

/// Metrics of one run for a given advance em.
pub(crate) fn run_metrics(run: &Run, advance_em: i32) -> PositionedRun {
    let advance = text_run_width(&run.text, advance_em, run.bold, run.italic);
    let (ink_left, ink_right) = text_ink_bounds(&run.text, advance_em, run.bold, run.italic);
    let (top, bottom) = vertical_ink(&run.text, run.em, run.bold, run.italic);
    let cap = text_cap_height(&run.text, run.em, run.bold);
    // The frame heights historically used the upright descent regardless of
    // the run's face; keep that value for the legacy height arithmetic.
    let descent = text_descent(&run.text, run.em, false);
    PositionedRun {
        run: run.clone(),
        x: 0,
        advance,
        ink_left,
        ink_right,
        top,
        bottom,
        cap,
        descent,
    }
}

/// Lays out runs on one line. `mag` is the staff magnitude; it scales the
/// advance coordinates only, the same convention as `DisplayList::scale_staff`
/// (which scales a text item's y and size, not its x).
pub(crate) fn layout_line(runs: &[Run], mag: i32) -> Line {
    if runs.is_empty() {
        return Line {
            runs: Vec::new(),
            advance: 0,
            ink_left: 0,
            ink_right: 0,
            top: 0,
            bottom: 0,
            has_ink: false,
            cap: 0,
            descent: 0,
            em: 0,
        };
    }
    let mut placed_runs = Vec::with_capacity(runs.len());
    let mut pen = 0;
    let mut ink_left = i32::MAX;
    let mut ink_right = i32::MIN;
    let mut top = i32::MAX;
    let mut bottom = i32::MIN;
    let mut has_ink = false;
    let mut cap = 0;
    let mut descent = 0;
    let mut em = 0;
    for run in runs {
        let advance_em = staff_len(run.em.max(1), mag).max(1);
        let mut placed = run_metrics(run, advance_em);
        placed.x = pen;
        ink_left = ink_left.min(pen + placed.ink_left);
        ink_right = ink_right.max(pen + placed.ink_right);
        if let (Some(run_top), Some(run_bottom)) = (placed.top, placed.bottom) {
            has_ink = true;
            top = top.min(run_top);
            bottom = bottom.max(run_bottom);
        }
        cap = cap.max(placed.cap);
        descent = descent.max(placed.descent);
        em = em.max(run.em);
        pen += placed.advance;
        placed_runs.push(placed);
    }
    if ink_left == i32::MAX {
        ink_left = 0;
    }
    if ink_right == i32::MIN {
        ink_right = 0;
    }
    if !has_ink {
        top = 0;
        bottom = 0;
    }
    Line {
        runs: placed_runs,
        advance: pen,
        ink_left,
        ink_right,
        top,
        bottom,
        has_ink,
        cap,
        descent,
        em,
    }
}

/// Converts model fragments to lines of runs. `base` supplies the initial
/// face/size (`RichText::from_markup_with`); fragments from the model already
/// carry the style-derived face bits. A line break (`\n` or `<br/>`, stored
/// as `\n` by `RichText`) starts a new line; an empty line keeps one empty
/// run carrying the base style, as `TextBlock::insertEmptyFragmentIfNeeded`
/// does in `textbase.cpp:1660-1760`.
pub(crate) fn split_lines(
    text: &RichText,
    base: BaseStyle,
    sizing: Sizing<'_>,
    mag: i32,
) -> Vec<Line> {
    let base_em = sizing.base_em(base.size_pt, 4 * SP);
    let mut raw_lines: Vec<Vec<Run>> = alloc::vec![Vec::new()];
    for fragment in text.fragments() {
        let format: &TextFormat = &fragment.format;
        let em = sizing.em(format.font_size.unwrap_or(base.size_pt), base.size_pt);
        let run = |part: &str| Run {
            text: String::from(part),
            em,
            bold: format.bold || base.bold,
            // An explicit `<i>`/`</i>` tag fixes the face; otherwise the
            // fragment inherits its style (`TextBase::createBlocks`
            // `dom/textbase.cpp:1659-1765`, `prepareFormat` `:1771-1785`).
            // `style_italic` may be the style base the reader did not fold
            // into the fragments (`<Expression>` without `<style>`).
            italic: if format.italic_explicit {
                format.italic
            } else {
                format.italic || base.italic
            },
            underline: format.underline || base.underline,
            strike: format.strike || base.strike,
        };
        let decoded = display_text(&fragment.text);
        let mut parts = decoded.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() {
                raw_lines
                    .last_mut()
                    .expect("a line was just pushed")
                    .push(run(first));
            }
            for part in parts {
                raw_lines.push(Vec::new());
                if !part.is_empty() {
                    raw_lines
                        .last_mut()
                        .expect("a line was just pushed")
                        .push(run(part));
                }
            }
        }
    }
    raw_lines
        .into_iter()
        .map(|runs| {
            let runs = if runs.is_empty() {
                alloc::vec![Run {
                    text: String::new(),
                    em: base_em,
                    bold: base.bold,
                    italic: base.italic,
                    underline: base.underline,
                    strike: base.strike,
                }]
            } else {
                runs
            };
            layout_line(&runs, mag)
        })
        .collect()
}

#[derive(Clone, Copy)]
struct StyledChar {
    ch: char,
    em: i32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

fn char_width(character: StyledChar, mag: i32) -> i32 {
    let Some(codepoint) = u16::try_from(character.ch).ok() else {
        return 0;
    };
    let advance_em = staff_len(character.em.max(1), mag).max(1);
    text_advance(codepoint, advance_em, character.bold, character.italic)
}

fn styled_chars(line: &Line) -> Vec<StyledChar> {
    let mut chars = Vec::new();
    for placed in &line.runs {
        let run = &placed.run;
        for ch in run.text.chars() {
            chars.push(StyledChar {
                ch,
                em: run.em,
                bold: run.bold,
                italic: run.italic,
                underline: run.underline,
                strike: run.strike,
            });
        }
    }
    chars
}

fn chars_to_runs(chars: &[StyledChar]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for &character in chars {
        let same = runs.last().is_some_and(|run| {
            run.em == character.em
                && run.bold == character.bold
                && run.italic == character.italic
                && run.underline == character.underline
                && run.strike == character.strike
        });
        if same {
            if let Some(run) = runs.last_mut() {
                run.text.push(character.ch);
            }
        } else {
            runs.push(Run {
                text: alloc::string::String::from(character.ch),
                em: character.em,
                bold: character.bold,
                italic: character.italic,
                underline: character.underline,
                strike: character.strike,
            });
        }
    }
    runs
}

fn width_chars(chars: &[StyledChar], mag: i32) -> i32 {
    chars.iter().map(|&c| char_width(c, mag)).sum()
}

/// Wraps one laid-out line at `max_width`, preserving each character's style.
/// The word/space rules reproduce the previous `credits::wrap_line` so a
/// single-style line keeps the same line breaks and text.
pub(crate) fn wrap_line(line: Line, max_width: i32, mag: i32) -> Vec<Line> {
    if line.runs.is_empty() {
        return Vec::new();
    }
    let mut chars = styled_chars(&line);
    // `str::trim_end`: drop trailing whitespace.
    while chars.last().is_some_and(|c| c.ch.is_whitespace()) {
        chars.pop();
    }
    if chars.is_empty() || chars.iter().all(|c| c.ch.is_whitespace()) {
        return Vec::new();
    }
    let trimmed = layout_line(&chars_to_runs(&chars), mag);
    if max_width <= 0 || trimmed.advance <= max_width {
        return alloc::vec![trimmed];
    }
    let space = StyledChar {
        ch: ' ',
        em: chars[0].em,
        bold: chars[0].bold,
        italic: chars[0].italic,
        underline: false,
        strike: false,
    };
    let space_width = char_width(space, mag);
    let mut words: Vec<Vec<StyledChar>> = Vec::new();
    let mut word: Vec<StyledChar> = Vec::new();
    for &character in &chars {
        if character.ch.is_whitespace() {
            if !word.is_empty() {
                words.push(core::mem::take(&mut word));
            }
        } else {
            word.push(character);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    let mut out = Vec::new();
    let mut current: Vec<StyledChar> = Vec::new();
    for word in words {
        let word_width = width_chars(&word, mag);
        let candidate = width_chars(&current, mag)
            + if current.is_empty() { 0 } else { space_width }
            + word_width;
        if candidate <= max_width {
            if !current.is_empty() {
                current.push(space);
            }
            current.extend(word);
            continue;
        }
        if !current.is_empty() {
            out.push(layout_line(&chars_to_runs(&current), mag));
            current.clear();
        }
        if word_width <= max_width {
            current = word;
            continue;
        }
        let mut chunk: Vec<StyledChar> = Vec::new();
        for character in word {
            let candidate_width = width_chars(&chunk, mag) + char_width(character, mag);
            if !chunk.is_empty() && candidate_width > max_width {
                out.push(layout_line(&chars_to_runs(&chunk), mag));
                chunk.clear();
            }
            chunk.push(character);
        }
        current = chunk;
    }
    if !current.is_empty() {
        out.push(layout_line(&chars_to_runs(&current), mag));
    }
    if out.is_empty() {
        out.push(trimmed);
    }
    out
}

/// Face metrics used for underline and strike, in 1/1000 em.
fn rule_metrics(bold: bool, italic: bool) -> (i32, i32, i32, i32) {
    // (underline offset below baseline, underline thickness,
    //  strike offset above baseline, strike thickness)
    match (bold, italic) {
        (false, false) => (109, 61, 246, 61),
        (false, true) => (109, 61, 246, 61),
        (true, false) => (111, 90, 246, 90),
        (true, true) => (123, 90, 246, 90),
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_rule<F>(
    push: &mut F,
    kind: ItemKind,
    from: i32,
    to: i32,
    baseline: i32,
    em: i32,
    offset_units: i32,
    thickness_units: i32,
) where
    F: FnMut(DisplayItem),
{
    if to <= from {
        return;
    }
    let em = em.max(1);
    let thickness = (thickness_units * em / 1000).max(1);
    let center = baseline + offset_units * em / 1000;
    let top = center - thickness / 2;
    // A filled parallelogram: `DisplayList::scale_staff` scales its y and
    // thickness around the staff, never its x span.
    push(DisplayItem::beam(kind, from, top, to, top, thickness));
}

/// Emits the items of a laid-out line whose baseline is `baseline`
/// (pre-staff-scale coordinates) and whose pen starts at `pen_start`.
pub(crate) fn emit_at_baseline<F>(
    kind: ItemKind,
    line: &Line,
    pen_start: i32,
    baseline: i32,
    mag: i32,
    mut push: F,
) where
    F: FnMut(DisplayItem),
{
    for placed in &line.runs {
        let run = &placed.run;
        let advance_em = staff_len(run.em.max(1), mag).max(1);
        let mut pen = pen_start + placed.x;
        let start = pen;
        let mut first = true;
        for character in run.text.chars() {
            let Some(codepoint) = u16::try_from(character).ok() else {
                continue;
            };
            if text_glyph(codepoint, run.bold, run.italic).is_some() {
                let mut item = DisplayItem::text_styled(
                    kind, codepoint, pen, baseline, run.em, run.bold, run.italic,
                );
                if first {
                    item.text_fragment_start = true;
                    first = false;
                }
                push(item);
            }
            pen += text_advance(codepoint, advance_em, run.bold, run.italic);
        }
        let end = pen;
        if run.text.is_empty() {
            continue;
        }
        let (underline_offset, underline_thickness, strike_offset, strike_thickness) =
            rule_metrics(run.bold, run.italic);
        if run.underline {
            emit_rule(
                &mut push,
                kind,
                start,
                end,
                baseline,
                run.em,
                underline_offset,
                underline_thickness,
            );
        }
        if run.strike {
            emit_rule(
                &mut push,
                kind,
                start,
                end,
                baseline,
                run.em,
                -strike_offset,
                strike_thickness,
            );
        }
    }
}

/// Same as [`emit_at_baseline`], pushing into a `DisplayList` (which stamps
/// the placement source of every item).
pub(crate) fn place_at_baseline(
    out: &mut DisplayList,
    kind: ItemKind,
    line: &Line,
    pen_start: i32,
    baseline: i32,
    mag: i32,
) {
    emit_at_baseline(kind, line, pen_start, baseline, mag, |item| out.push(item));
}

/// Draws a line whose top ink is at `top`; `align` is 0 left, 1 centre or 2
/// right, measured on the advance width (`TextLayout::textHorizontalLayout`,
/// `textlayout.cpp:174-245`, as the previous `place_text` did).
pub(crate) fn place_top(
    out: &mut DisplayList,
    kind: ItemKind,
    line: &Line,
    x: i32,
    top: i32,
    align: u8,
    mag: i32,
) {
    let baseline = top + line.cap;
    let pen = match align {
        1 => x - line.advance / 2,
        2 => x - line.advance,
        _ => x,
    };
    place_at_baseline(out, kind, line, pen, baseline, mag);
}
