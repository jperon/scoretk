// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/tlayout.cpp` (`layoutTextLineSegment`,
// `layoutTextLineBaseSegment`, `layoutLine`), de
// `engraving/rendering/score/tdraw.cpp` (`drawTextLineBaseSegment`), de
// `engraving/dom/line.cpp` (`SLine::linePos`), de `engraving/dom/textline.cpp`
// et `engraving/dom/textlinebase.cpp`, de
// `engraving/rendering/score/systemlayout.cpp` (`layoutSystemElements`,
// `processLines`), de `engraving/rw/compat/compatutils.cpp`
// (`setTextLineTextPositionFromAlign`) et du style `textLine*`
// (`engraving/style/styledef.cpp:771-801, 1448-1464, 1968-1969`) de MuseScore
// Studio 4.7.4, Copyright (C) MuseScore Limited and others, modifié (réécrit
// en Rust) en 2026.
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

//! Text lines (`TextLine`): the begin and end texts, the line, its hooks and
//! the placement above or below the staff. The endpoints follow
//! `SLine::linePos` and the drawing follows `layoutTextLineBaseSegment`;
//! autoplace uses `Autoplace::autoplaceSpannerSegment` through
//! [`crate::lines::autoplace`].

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use scoretk_core::model::{
    AlignH, AlignV, HookType, Placement, RichText, Score, SegmentType, SpannerType, TextAlign,
    TextLineInfo, TextLineStyle,
};
use scoretk_smufl::{text_advance, text_glyph, UPEM};

use crate::atoms::MeasureAtom;
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::hairpins::{HairpinAnchor, HairpinPage};
use crate::layout::{display_text, staff_len, text_font_em, text_ink_bounds, PageSpec};
use crate::lines::autoplace;
use crate::style::{SP, STAFF_HEIGHT};

/// `textLineLineWidth` (0.15 sp, `styledef.cpp:774`).
const LINE_WIDTH: i32 = SP * 15 / 100;
/// `gapBetweenTextAndLine` (`TextLine`, 0.5 sp).
const TEXT_GAP: i32 = SP / 2;
/// `textLineMinDistance` (0.7 sp, `styledef.cpp:1968`).
const MIN_DISTANCE: i32 = SP * 7 / 10;
/// `textLinePosAbove` / `textLinePosBelow` (0, -1) / (0, 1) sp
/// (`styledef.cpp:772-773`).
const POS_ABOVE: i32 = -SP;
const POS_BELOW: i32 = SP;
/// `textLineDashLineLen` / `textLineDashGapLen` (4.0 line widths,
/// `styledef.cpp:776-777`), in hundredths of a line width.
const DASH: i32 = 400;
const GAP: i32 = 400;
/// `DOTTED` pattern (`tdraw.cpp:1526-1527`), in hundredths of a line width.
const DOTTED_DASH: i32 = 1;
const DOTTED_GAP: i32 = 199;
/// Vertical thickening of a slanted beam for the 45 degree hook
/// (`sqrt(1 + 2.5^2)`), as in the pedal hook.
const SLANT_THICKNESS: i32 = 2693;

/// Font of one end of a text line, reduced to fixed-point integers so that
/// [`MeasureAtom`] keeps its `Eq` derive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLineFont {
    /// Size in hundredths of a point.
    pub size_c: i32,
    pub bold: bool,
    pub italic: bool,
}

impl TextLineFont {
    /// `textLineFontStyle` is normal (`styledef.cpp:1452`); italic comes from
    /// the line's font or from the markup of its text, as for a staff text
    /// ([`crate::italic_text`]).
    fn from_model(font: &scoretk_core::model::LineFont, text: Option<&RichText>) -> Self {
        Self {
            size_c: (font.size * 100.0).round() as i32,
            bold: font.bold,
            italic: font.italic || text.is_some_and(crate::italic_text::all_italic),
        }
    }
}

/// One text line, stored in every visual measure it spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLineAtom {
    /// Unique within one staff.
    pub id: u32,
    pub start: HairpinAnchor,
    pub end: HairpinAnchor,
    pub above: bool,
    pub line_visible: bool,
    pub begin_text: Option<String>,
    pub end_text: Option<String>,
    pub begin_align: TextAlign,
    pub end_align: TextAlign,
    pub line_style: TextLineStyle,
    pub begin_hook: HookType,
    pub end_hook: HookType,
    /// Hook heights in fixed staff spaces (1/1024 sp), signed as written.
    pub begin_hook_height: i32,
    pub end_hook_height: i32,
    pub begin_font: TextLineFont,
    pub end_font: TextLineFont,
    /// `<Segment><offset>` in fixed staff spaces, and whether the file carried
    /// a `<Segment>` block.
    pub offset: (i32, i32),
    pub off2: (i32, i32),
    pub has_segment_offsets: bool,
}

/// Whether everything a text line asks to draw is supported: plain texts, a
/// line and straight or 45 degree hooks (arrows are not drawn).
pub(crate) fn drawn(info: &TextLineInfo) -> bool {
    if matches!(info.begin_hook, HookType::Arrow | HookType::ArrowFilled)
        || matches!(info.end_hook, HookType::Arrow | HookType::ArrowFilled)
    {
        return false;
    }
    info.line_visible || info.begin_text.is_some() || info.end_text.is_some()
}

fn fixed(value: f64) -> i32 {
    (value * SP as f64).round() as i32
}

fn atom_from_info(
    id: u32,
    start: HairpinAnchor,
    end: HairpinAnchor,
    info: &TextLineInfo,
) -> TextLineAtom {
    let (offset, off2, has_segment_offsets) =
        info.segment_offsets
            .map_or(((0, 0), (0, 0), false), |segment| {
                (
                    (fixed(segment.offset.0), fixed(segment.offset.1)),
                    (fixed(segment.off2.0), fixed(segment.off2.1)),
                    true,
                )
            });
    TextLineAtom {
        id,
        start,
        end,
        above: info.placement != Placement::Below,
        line_visible: info.line_visible,
        begin_text: info
            .begin_text
            .as_ref()
            .map(|text| text.plain().to_string())
            .filter(|text| !text.is_empty()),
        end_text: info
            .end_text
            .as_ref()
            .map(|text| text.plain().to_string())
            .filter(|text| !text.is_empty()),
        begin_align: info.begin_text_align,
        end_align: info.end_text_align,
        line_style: info.line_style,
        begin_hook: info.begin_hook,
        end_hook: info.end_hook,
        begin_hook_height: fixed(info.begin_hook_height),
        end_hook_height: fixed(info.end_hook_height),
        begin_font: TextLineFont::from_model(&info.begin_font, info.begin_text.as_ref()),
        end_font: TextLineFont::from_model(&info.end_font, info.end_text.as_ref()),
        offset,
        off2,
        has_segment_offsets,
    }
}

fn span(
    score: &Score,
    atom: &MeasureAtom,
) -> Option<(
    scoretk_core::model::Fraction,
    scoretk_core::model::Fraction,
    usize,
)> {
    let count = usize::from(atom.mm_rest_count.max(1));
    let last = atom.ordinal.checked_add(count - 1)?;
    let start = score.measures.get(atom.ordinal)?.start_tick;
    let end = score
        .measures
        .get(last.min(score.measures.len().saturating_sub(1)))?
        .end_tick();
    Some((start, end, last))
}

/// `SLine::linePos(Grip::START)` for a visual atom: the chord/rest segment of
/// the measure at `tick`.
fn visual_start_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: scoretk_core::model::Tick,
) -> Option<HairpinAnchor> {
    for atom in atoms {
        let (start, end, _) = span(score, atom)?;
        if tick < start || tick >= end {
            continue;
        }
        let measure = score.measures.get(atom.ordinal)?;
        let segment = measure
            .segments
            .iter()
            .position(|segment| segment.kind == SegmentType::ChordRest && segment.tick >= tick)
            .or_else(|| {
                measure
                    .segments
                    .iter()
                    .position(|segment| segment.kind == SegmentType::ChordRest)
            })?;
        return Some(HairpinAnchor {
            measure: atom.ordinal,
            segment: Some(u16::try_from(segment).ok()?),
            time: None,
        });
    }
    None
}

/// `SLine::linePos(Grip::END)`: at a measure boundary the segment is the end
/// bar line of the measure that ends at `tick`, which may be the end of a
/// folded multi-measure rest.
fn visual_end_anchor(
    score: &Score,
    atoms: &[MeasureAtom],
    tick: scoretk_core::model::Tick,
) -> Option<HairpinAnchor> {
    if let Some(index) = score
        .measures
        .iter()
        .position(|measure| measure.end_tick() == tick)
    {
        let atom = atoms.iter().find(|atom| {
            let count = usize::from(atom.mm_rest_count.max(1));
            index >= atom.ordinal && index < atom.ordinal + count
        })?;
        return Some(HairpinAnchor {
            measure: atom.ordinal,
            segment: None,
            time: None,
        });
    }
    visual_start_anchor(score, atoms, tick)
}

/// Resolves the text lines of one staff into the measures they span.
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        if spanner.kind != SpannerType::TextLine
            || !spanner.visible
            || spanner.start.track.staff().index() != staff
            || crate::measure_repeat::spanner_is_copied(score, spanner)
        {
            continue;
        }
        let Some(info) = spanner.text_line.as_ref().filter(|info| drawn(info)) else {
            continue;
        };
        let Some(start) = visual_start_anchor(score, atoms, spanner.start.tick) else {
            continue;
        };
        let Some(end) = visual_end_anchor(score, atoms, spanner.end.tick) else {
            continue;
        };
        let line = atom_from_info(id, start, end, info);
        id += 1;
        for atom in atoms.iter_mut() {
            if atom.ordinal >= start.measure && atom.ordinal <= end.measure {
                atom.text_lines.push(line.clone());
            }
        }
    }
}

/// A laid-out text run, in coordinates relative to its anchor: `pen_offset`
/// is the pen shift for the horizontal alignment and `baseline` the vertical
/// alignment relative to the line axis.
struct LaidText {
    text: String,
    em: i32,
    advance_em: i32,
    bold: bool,
    italic: bool,
    align: TextAlign,
    ink_left: i32,
    ink_right: i32,
    pen_offset: i32,
    baseline: i32,
}

impl LaidText {
    fn new(text: &str, font: &TextLineFont, align: TextAlign, spec: &PageSpec, mag: i32) -> Self {
        let em = text_font_em(spec, f64::from(font.size_c.max(1)) / 100.0, true);
        let advance_em = staff_len(em, mag).max(1);
        let text = display_text(text);
        let (ink_left, ink_right) = text_ink_bounds(&text, advance_em, font.bold, font.italic);
        let mut top = i32::MIN;
        let mut bottom = i32::MAX;
        for codepoint in text
            .chars()
            .filter_map(|character| u16::try_from(character).ok())
        {
            if let Some(glyph) = text_glyph(codepoint, font.bold, font.italic) {
                let scale = |units: i16| i32::from(units) * em / i32::from(UPEM);
                top = top.max(scale(glyph.bbox[3]));
                bottom = bottom.min(scale(glyph.bbox[1]));
            }
        }
        if top == i32::MIN {
            top = 0;
            bottom = 0;
        }
        let baseline = match align.vertical {
            AlignV::Top => top,
            AlignV::VCenter => (top + bottom) / 2,
            AlignV::Bottom => bottom,
            AlignV::Baseline => 0,
        };
        let pen_offset = match align.horizontal {
            AlignH::Left | AlignH::Justify => -ink_left,
            AlignH::HCenter => -(ink_left + ink_right) / 2,
            AlignH::Right => -ink_right,
        };
        Self {
            text,
            em,
            advance_em,
            bold: font.bold,
            italic: font.italic,
            align,
            ink_left,
            ink_right,
            pen_offset,
            baseline,
        }
    }

    /// `text()->ldata()->bbox().width()`: the tight ink width.
    fn width(&self) -> i32 {
        (self.ink_right - self.ink_left).max(0)
    }

    /// Right edge of the shape with its anchor at zero
    /// (`textHorizontalLayout`, `textlayout.cpp:205-245`).
    fn right_edge(&self) -> i32 {
        (self.pen_offset + self.ink_right).max(0)
    }

    fn emit(&self, anchor_x: i32, items: &mut Vec<DisplayItem>) {
        let mut pen = anchor_x + self.pen_offset;
        for character in self.text.chars() {
            let Some(codepoint) = u16::try_from(character).ok() else {
                continue;
            };
            if text_glyph(codepoint, self.bold, self.italic).is_some() {
                items.push(DisplayItem::text_styled(
                    ItemKind::TextLine,
                    codepoint,
                    pen,
                    self.baseline,
                    self.em,
                    self.bold,
                    self.italic,
                ));
            }
            pen += text_advance(codepoint, self.advance_em, self.bold, self.italic);
        }
    }
}

/// `distributedDashPattern` (`tdraw.cpp:1541-1547`), with lengths in
/// hundredths of a line width.
fn dashes(from: i32, to: i32, width: i32, dash: i32, gap: i32) -> Vec<(i32, i32)> {
    let length = i64::from(to - from);
    if length <= 0 {
        return Vec::new();
    }
    let width = i64::from(width.max(1));
    let dash_len = (width * i64::from(dash) + 50) / 100;
    let period = (width * i64::from(dash + gap)).max(100) / 100;
    let count = (length / period.max(1)).max(1) as i32;
    let new_gap = (length - dash_len * i64::from(count + 1)) / i64::from(count);
    if new_gap <= 0 {
        return alloc::vec![(from, to)];
    }
    (0..=count)
        .map(|i| {
            let start = from + (i64::from(i) * (dash_len + new_gap)) as i32;
            let end = if i == count {
                to
            } else {
                start + dash_len as i32
            };
            (start, end)
        })
        .collect()
}

fn is_hook(hook: HookType) -> bool {
    matches!(hook, HookType::Hook90 | HookType::Hook90T)
}

fn is_hook45(hook: HookType) -> bool {
    // The model maps the file value 2 to `Hook90T` (`spanner.rs`); in
    // MuseScore 4.7.4 that value is `HookType::HOOK_45` (`types/types.h:661`).
    matches!(hook, HookType::Hook90T)
}

struct Segment {
    measure: usize,
    axis: i32,
    items: Vec<DisplayItem>,
}

fn build_segment(
    page: &HairpinPage<'_>,
    line: &TextLineAtom,
    begins: bool,
    ends: bool,
    skyline: &crate::skyline::Skyline,
) -> Option<Segment> {
    let first = page.atoms.first()?;
    let mag = page.staff_mag;
    let spec = page.spec;
    let sp = staff_len(SP, mag);
    let (mut p1_x, mut p2_x) = if begins && ends {
        (page.x(line.start)?, page.x(line.end)? - sp)
    } else if begins {
        (page.x(line.start)?, page.open_end_x())
    } else if ends {
        (page.continuation_x, page.x(line.end)? - sp)
    } else {
        (page.continuation_x, page.open_end_x())
    };
    let offset_x = if line.has_segment_offsets {
        line.offset.0
    } else {
        0
    };
    let off2_x = if line.has_segment_offsets && ends {
        line.off2.0
    } else {
        0
    };
    let off2_y = if line.has_segment_offsets && begins && ends {
        line.off2.1
    } else {
        0
    };
    p1_x += offset_x;
    p2_x += offset_x + off2_x;

    let begin = if begins {
        line.begin_text
            .as_deref()
            .map(|text| LaidText::new(text, &line.begin_font, line.begin_align, spec, mag))
    } else {
        None
    };
    let end = if ends {
        line.end_text
            .as_deref()
            .map(|text| LaidText::new(text, &line.end_font, line.end_align, spec, mag))
    } else {
        None
    };

    let gap = staff_len(TEXT_GAP, mag);
    let lw = staff_len(LINE_WIDTH, mag);
    let mut l1 = 0;
    if let Some(text) = &begin {
        l1 = gap;
        match text.align.horizontal {
            AlignH::Left => l1 += text.width(),
            AlignH::HCenter => l1 += text.width() / 2,
            AlignH::Right | AlignH::Justify => {}
        }
    }
    let mut l2 = 0;
    if let Some(text) = &end {
        l2 = gap;
        match text.align.horizontal {
            AlignH::Right => l2 += text.width(),
            AlignH::HCenter => l2 += text.width() / 2,
            AlignH::Left | AlignH::Justify => {}
        }
    }
    let shape_right = begin.as_ref().map_or(0, LaidText::right_edge);
    let end_text_x = p2_x.max(p1_x + shape_right + l2);

    let mut items = Vec::new();
    if let Some(text) = &begin {
        text.emit(p1_x, &mut items);
    }
    if let Some(text) = &end {
        text.emit(end_text_x, &mut items);
    }

    if line.line_visible {
        let mut line_p1 = p1_x + l1;
        let mut line_p2 = p2_x - l2;
        let align_v = begin
            .as_ref()
            .map(|text| text.align.vertical)
            .or_else(|| end.as_ref().map(|text| text.align.vertical))
            .unwrap_or(AlignV::VCenter);
        let correction = match align_v {
            AlignV::Top => lw / 2,
            AlignV::Bottom | AlignV::Baseline => -lw / 2,
            AlignV::VCenter => 0,
        };
        let y1 = correction;
        let y2 = correction + off2_y;

        let sign = if line.above { 1 } else { -1 };
        let begin_h = staff_len(line.begin_hook_height, mag) * sign;
        let end_h = staff_len(line.end_hook_height, mag) * sign;
        let mut begin_hook_width = 0;
        if is_hook45(line.begin_hook) {
            begin_hook_width = (begin_h * 4 / 10).abs();
            line_p1 += begin_hook_width;
        }
        let mut end_hook_width = 0;
        if is_hook45(line.end_hook) {
            end_hook_width = (end_h * 4 / 10).abs();
            line_p2 -= end_hook_width;
        }

        // "don't draw backwards lines (or hooks) if text is longer than
        // nominal line length" (`tlayout.cpp:5900-5903`).
        if !(begin.is_some() && line_p1 > line_p2) {
            let (dash, gap) = match line.line_style {
                TextLineStyle::Dotted => (DOTTED_DASH, DOTTED_GAP),
                _ => (DASH, GAP),
            };
            let pieces = match line.line_style {
                TextLineStyle::Solid => alloc::vec![(line_p1, line_p2)],
                TextLineStyle::Dashed | TextLineStyle::Dotted => {
                    dashes(line_p1, line_p2, lw, dash, gap)
                }
            };
            for (from, to) in pieces {
                if to <= from {
                    continue;
                }
                let at_y = |x: i32| {
                    if line_p2 == line_p1 {
                        y1
                    } else {
                        y1 + (y2 - y1) * (x - line_p1) / (line_p2 - line_p1)
                    }
                };
                items.push(DisplayItem::beam(
                    ItemKind::TextLine,
                    from,
                    at_y(from) - lw / 2,
                    to,
                    at_y(to) - lw / 2,
                    lw,
                ));
            }
            // A straight hook is a vertical stroke, a 45 degree hook a slanted
            // one ending `beginHookWidth`/`endHookWidth` away from the line end
            // (`tlayout.cpp:5925-5978`).
            let mut push_hook =
                |hook_type: HookType, x: i32, y: i32, height: i32, to_right: bool, width: i32| {
                    if !is_hook(hook_type) {
                        return;
                    }
                    if is_hook45(hook_type) {
                        let endpoint_x = if to_right { x + width } else { x - width };
                        let endpoint_y = y + height;
                        let thickness = lw * SLANT_THICKNESS / 1000;
                        items.push(DisplayItem::beam(
                            ItemKind::TextLine,
                            x,
                            y - thickness / 2,
                            endpoint_x,
                            endpoint_y - thickness / 2,
                            thickness,
                        ));
                    } else if height != 0 {
                        items.push(DisplayItem::rect(
                            ItemKind::TextLine,
                            x - lw / 2,
                            y.min(y + height),
                            lw,
                            height.abs(),
                        ));
                    }
                };
            if begins {
                push_hook(
                    line.begin_hook,
                    line_p1,
                    y1,
                    begin_h,
                    false,
                    begin_hook_width,
                );
            }
            if ends {
                push_hook(line.end_hook, line_p2, y2, end_h, true, end_hook_width);
            }
        }
    }

    let scratch = DisplayList::new(page.part);
    let boxes: Vec<(i32, i32, i32, i32)> = items
        .iter()
        .filter_map(|item| item.bbox(&scratch))
        .collect();
    if items.is_empty() {
        return None;
    }
    let base_y = if line.above { 0 } else { STAFF_HEIGHT };
    let offset_y = if line.has_segment_offsets {
        line.offset.1
    } else if line.above {
        POS_ABOVE
    } else {
        POS_BELOW
    };
    let axis = autoplace(
        skyline,
        &boxes,
        base_y + offset_y,
        line.above,
        staff_len(MIN_DISTANCE, mag),
    );
    Some(Segment {
        measure: if begins {
            line.start.measure
        } else {
            first.ordinal
        },
        axis,
        items,
    })
}

/// Draws the text lines of one staff of a system. `skyline` is the staff's
/// ink at the point MuseScore lays out `allOtherSpanners` (after dynamics,
/// expressions, hairpins and trills, before measure numbers and voltas). Every
/// segment autoplaces against that same skyline, then all enter it
/// (`SystemLayout::processLines`, `systemlayout.cpp:1822-1910`).
pub(crate) fn place_system(
    out: &mut DisplayList,
    page: &HairpinPage<'_>,
    skyline: &crate::skyline::Skyline,
) -> core::ops::Range<usize> {
    let first_drawn = out.items.len();
    let mut lines: Vec<&TextLineAtom> = Vec::new();
    for atom in page.atoms {
        for line in &atom.text_lines {
            if !lines.iter().any(|prior| prior.id == line.id) {
                lines.push(line);
            }
        }
    }
    lines.sort_by_key(|line| line.id);
    let (Some(first), Some(last)) = (page.atoms.first(), page.atoms.last()) else {
        return first_drawn..first_drawn;
    };
    let mut segments = Vec::new();
    for line in lines {
        let begins = line.start.measure >= first.ordinal;
        let ends = line.end.measure <= last.ordinal;
        let Some(segment) = build_segment(page, line, begins, ends, skyline) else {
            continue;
        };
        let measure = segment.measure;
        let axis = segment.axis;
        for mut item in segment.items {
            item.translate_y(page.y + axis);
            segments.push((measure, item));
        }
    }
    for (measure, item) in segments {
        out.set_measure(measure, page.part);
        out.set_note(None);
        out.push(item);
    }
    first_drawn..out.items.len()
}
