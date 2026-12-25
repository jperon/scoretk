// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp`
// (`layoutTextLineBaseSegment`, `layoutSystemSLine`), of
// `src/engraving/rendering/score/tdraw.cpp` (`drawTextLineBaseSegment`), of
// `src/engraving/rendering/score/autoplace.cpp` (`autoplaceSpannerSegment`),
// of `src/engraving/rendering/score/systemlayout.cpp` (`processLines`) and of
// `src/engraving/dom/ottava.cpp`, `pedal.cpp` and `trill.cpp` (`linePos`,
// `symbolLine`) of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Ottava, pedal and trill lines: [`attach`] stores each one of a staff in the measures it
//! spans, as [`crate::hairpins`] does, and [`place_system`] draws the part
//! on a system. The split between systems and the anchors are those of the
//! hairpins (`SLine` in MuseScore).
//!
//! Pedal texts are drawn from their `<sym>` symbols only; arrow line ends are
//! not drawn, nor are the upper and down prall lines; a pure line draws
//! nothing, as in MuseScore.

use alloc::vec::Vec;

use scoretk_core::model::{
    HookType, OttavaType, PedalInfo, Placement, Score, SpannerNotation, SpannerType, TrillType,
};
use scoretk_smufl::{glyph, glyph_index, units_to_fixed, Glyph, GLYPHS};

use crate::atoms::{accidental_name, MeasureAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::folded_line_ends::{ottava_ends_in_folded_rest, pedal_end_anchor, trill_end_anchor};
use crate::folded_measures::{atom_covers_span, begins_on_system, ends_on_system};
use crate::hairpins::{segment_before_in, start_anchor_in, HairpinAnchor, HairpinPage};
use crate::layout::{skyline_from_items, staff_len};
use crate::ornaments::ACCIDENTAL_MARGIN;
use crate::skyline::Skyline;
use crate::style::{SP, STAFF_HEIGHT};

/// `ottavaPosAbove`/`ottavaPosBelow` (`styledef.cpp:671-672`): 2 sp from the
/// top line or from the bottom line.
const OTTAVA_OFFSET: i32 = 2 * SP;
/// `ottavaLineWidth` (0.11 sp, `styledef.cpp:675`).
const LINE_WIDTH: i32 = SP * 11 / 100;
/// `ottavaHookAbove`/`ottavaHookBelow` (1 sp, `styledef.cpp:673-674`).
const OTTAVA_HOOK: i32 = SP;
/// `ottavaDashLineLen` and `ottavaDashGapLen` (`styledef.cpp:677-678`), in
/// line widths.
const DASH: i32 = 6;
const GAP: i32 = 6;
/// `gapBetweenTextAndLine` (`TextLineBase`, 0.5 sp).
const TEXT_GAP: i32 = SP / 2;
/// `ottavaMinDistance` (0.7 sp, `styledef.cpp:1964`).
const OTTAVA_MIN_DISTANCE: i32 = SP * 7 / 10;

/// `pedalPosAbove` -1 sp from the top line, `pedalPosBelow` 2.5 sp from the
/// bottom one (`styledef.cpp:317-318`).
const PEDAL_ABOVE: i32 = -SP;
const PEDAL_BELOW: i32 = STAFF_HEIGHT + SP * 5 / 2;
/// `pedalHookHeight` (1.2 sp, `styledef.cpp:323`).
const PEDAL_HOOK: i32 = SP * 12 / 10;
/// `pedalMinDistance` (0.7 sp, `styledef.cpp:1966`).
const PEDAL_MIN_DISTANCE: i32 = SP * 7 / 10;
/// `pedalContinueText` (`styledef.cpp:341-342`): the symbols of "(Ped)".
const PEDAL_CONTINUE: [&str; 3] = [
    "keyboardPedalParensLeft",
    "keyboardPedalPed",
    "keyboardPedalParensRight",
];

/// One ottava, pedal or trill, stored in every measure it spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineAtom {
    /// Unique within one staff.
    pub id: u32,
    pub kind: LineKind,
    pub start: HairpinAnchor,
    /// Ottava: the last chord/rest segment before the end. Pedal: the end
    /// segment, or the bar line before it.
    pub end: HairpinAnchor,
    /// The first chord/rest segment from the end of the line on.
    pub next: Option<HairpinAnchor>,
    /// Ottava whose last covered chord/rest is a folded multi-measure rest:
    /// the end segment draws the text alone (`tlayout.cpp:5921-5924`).
    pub text_only: bool,
}

/// What sort of line a [`LineAtom`] is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    Ottava(OttavaType),
    Pedal(PedalLine),
    Trill(TrillLine),
}

/// The drawing properties of a trill line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrillLine {
    /// `TrillLine` or `PrallPrallLine`; the other sorts are not drawn.
    pub kind: TrillType,
    /// Glyph of the accidental over the sign.
    pub accidental: Option<u16>,
    /// An odd voice puts its trill below the staff.
    pub below: bool,
}

/// The drawing properties of a pedal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PedalLine {
    pub above: bool,
    pub line_visible: bool,
    /// Glyphs of the text at the start, on the following systems and at the
    /// end.
    pub begin: Vec<u16>,
    pub continued: Vec<u16>,
    pub finish: Vec<u16>,
    /// The start text is the `Ped` sign alone.
    pub sign: bool,
    pub begin_hook: Hook,
    pub end_hook: Hook,
    /// Another pedal of the staff starts where this one ends.
    pub followed: bool,
}

/// `HookType` of `textlinebase.h`. The model's variants are read from the
/// `.mscx` number, which in 4.7.4 is 1 for a 90 degree hook, 2 for a 45
/// degree one and 3 for a T.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hook {
    None,
    Straight,
    Slanted,
    Tee,
}

impl From<HookType> for Hook {
    fn from(hook: HookType) -> Self {
        match hook {
            HookType::Hook90 => Self::Straight,
            HookType::Hook90T => Self::Slanted,
            HookType::Arrow => Self::Tee,
            HookType::None | HookType::ArrowFilled => Self::None,
        }
    }
}

/// The glyphs of the `<sym>` elements of a line text.
fn text_symbols(text: &str) -> Vec<u16> {
    text.split("<sym>")
        .skip(1)
        .filter_map(|part| glyph_index(part.split_once("</sym>")?.0))
        .collect()
}

/// Resolves the ottavas, pedals and trills of one staff.
pub(crate) fn attach(score: &Score, staff: usize, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        if !spanner.visible
            || spanner.start.track.staff().index() != staff
            || crate::measure_repeat::spanner_is_copied(score, spanner)
        {
            continue;
        }
        let tick = spanner.end.tick;
        let mut text_only = false;
        let (kind, end) = match spanner.kind {
            SpannerType::Ottava(kind) => {
                text_only = ottava_ends_in_folded_rest(score, atoms, tick);
                (
                    LineKind::Ottava(kind),
                    segment_before_in(score, atoms, tick),
                )
            }
            SpannerType::Pedal => {
                let info = spanner.pedal.clone().unwrap_or_else(PedalInfo::new);
                let followed = score.spanners.iter().any(|other| {
                    other.kind == SpannerType::Pedal
                        && other.start.track.staff().index() == staff
                        && other.start.tick == tick
                });
                (
                    LineKind::Pedal(pedal_line(&info, followed)),
                    pedal_end_anchor(score, atoms, spanner.start.tick, tick),
                )
            }
            SpannerType::Trill => {
                let (kind, accidental) = match &spanner.notation {
                    Some(SpannerNotation::Trill(trill)) => (trill.kind, trill.accidental),
                    _ => (TrillType::TrillLine, None),
                };
                if !trill_drawn(kind) {
                    continue;
                }
                let trill = TrillLine {
                    kind,
                    accidental: accidental
                        .filter(|accidental| accidental.visible)
                        .and_then(|accidental| glyph_index(accidental_name(accidental.kind)?)),
                    below: spanner.start.track.voice() % 2 == 1,
                };
                (
                    LineKind::Trill(trill),
                    trill_end_anchor(score, atoms, spanner.start.tick, tick),
                )
            }
            _ => continue,
        };
        let (Some(start), Some(end)) = (start_anchor_in(score, atoms, spanner.start.tick), end)
        else {
            continue;
        };
        let line = LineAtom {
            id,
            kind,
            start,
            end,
            next: start_anchor_in(score, atoms, tick),
            text_only,
        };
        id += 1;
        for atom in atoms.iter_mut() {
            if atom_covers_span(atom, start.measure, end.measure) {
                atom.lines.push(line.clone());
            }
        }
    }
}

/// Whether the trill lines of this sort are drawn.
pub(crate) fn trill_drawn(kind: TrillType) -> bool {
    matches!(kind, TrillType::TrillLine | TrillType::PrallPrallLine)
}

/// Whether everything a pedal asks for is drawn: its texts are symbols of the
/// font subset only, and its ends are no arrows.
pub(crate) fn pedal_drawn(info: &PedalInfo) -> bool {
    let symbols_only = |text: &str| {
        text.split("</sym>").all(|part| {
            part.is_empty()
                || part
                    .strip_prefix("<sym>")
                    .is_some_and(|name| glyph_index(name).is_some())
        })
    };
    symbols_only(&info.begin_text)
        && symbols_only(&info.end_text)
        && ![info.begin_hook, info.end_hook].contains(&HookType::ArrowFilled)
}

fn pedal_line(info: &PedalInfo, followed: bool) -> PedalLine {
    let sign = info.begin_text == "<sym>keyboardPedalPed</sym>";
    PedalLine {
        above: info.placement == Placement::Above,
        line_visible: info.line_visible,
        begin: text_symbols(&info.begin_text),
        // The model keeps no `continueText`: a pedal with the sign takes the
        // style's one, another none (as a file without a sign reads).
        continued: if sign {
            PEDAL_CONTINUE
                .iter()
                .filter_map(|name| glyph_index(name))
                .collect()
        } else {
            Vec::new()
        },
        finish: text_symbols(&info.end_text),
        sign,
        begin_hook: info.begin_hook.into(),
        end_hook: info.end_hook.into(),
        followed,
    }
}

/// A box of a segment, in the coordinates of its items.
pub(crate) type Box4 = (i32, i32, i32, i32);

/// The part of a line on one system, built around `y = 0` on the line axis
/// and moved to its place by [`autoplace`].
struct Segment {
    measure: usize,
    /// y of the line axis from the top line of the staff.
    axis: i32,
    items: Vec<DisplayItem>,
    boxes: Vec<Box4>,
}

/// `trillPosAbove` -0.5 sp from the top line, `trillPosBelow` 2 sp from the
/// bottom one (`styledef.cpp:349-350`).
const TRILL_ABOVE: i32 = -SP / 2;
const TRILL_BELOW: i32 = STAFF_HEIGHT + 2 * SP;
/// `trillMinDistance` (0.5 sp, `styledef.cpp:1970`).
const TRILL_MIN_DISTANCE: i32 = SP / 2;
/// Magnitude of the trill's accidental: a trill line's accidental is laid
/// out as an ornament's (`TLayout::layoutOrnament`).
const TRILL_ACCIDENTAL_MAG: i32 = crate::ornaments::accidental_mag(1024);

/// Draws the trill lines of one staff of a system. MuseScore lays them out
/// before the dynamics and the other lines (`systemlayout.cpp:1261`).
pub(crate) fn place_trills(
    out: &mut DisplayList,
    page: &HairpinPage<'_>,
    skyline: &Skyline,
) -> core::ops::Range<usize> {
    let first_drawn = out.items.len();
    let mut segments = Vec::new();
    for line in system_lines(page) {
        let LineKind::Trill(trill) = &line.kind else {
            continue;
        };
        let Some(mut segment) = trill_segment(page, line, trill) else {
            continue;
        };
        let offset = if trill.below {
            TRILL_BELOW
        } else {
            TRILL_ABOVE
        };
        segment.axis = autoplace(
            skyline,
            &segment.boxes,
            offset,
            !trill.below,
            TRILL_MIN_DISTANCE,
        );
        segments.push(segment);
    }
    for segment in segments {
        emit(out, page, segment);
    }
    first_drawn..out.items.len()
}

/// The segment of a trill on this system (`Trill::linePos`,
/// `TLayout::layoutTrillSegment` and `TrillSegment::symbolLine`).
fn trill_segment(page: &HairpinPage<'_>, line: &LineAtom, trill: &TrillLine) -> Option<Segment> {
    let (first, last) = (page.atoms.first()?, page.atoms.last()?);
    let begins = begins_on_system(first, line.start.measure);
    let ends = ends_on_system(last, line.end.measure);
    let mag = page.staff_mag;
    let x = if begins {
        page.x(line.start)?
    } else {
        page.continuation_x
    };
    let end = if ends {
        page.x(line.end)? - staff_len(SP, mag)
    } else {
        page.open_end_x()
    };
    let fill = glyph_index("wiggleTrill")?;
    let sign = match trill.kind {
        TrillType::TrillLine if begins => glyph_index("ornamentTrill")?,
        _ => fill,
    };
    let advance = |index: u16| staff_len(units_to_fixed(GLYPHS[usize::from(index)].advance), mag);
    let count = ((end - x - advance(sign) + advance(fill) / 2).div_euclid(advance(fill))).max(0);
    let mut segment = Segment {
        measure: if begins {
            line.start.measure
        } else {
            first.ordinal
        },
        axis: 0,
        items: Vec::new(),
        boxes: Vec::new(),
    };
    let mut pen = x;
    for index in core::iter::once(sign).chain((0..count).map(|_| fill)) {
        let [left, bottom, right, top] = GLYPHS[usize::from(index)].bbox.map(units_to_fixed);
        segment
            .items
            .push(DisplayItem::glyph(ItemKind::Trill, index, pen, 0));
        segment.boxes.push((
            pen + staff_len(left, mag),
            -top,
            pen + staff_len(right, mag),
            -bottom,
        ));
        pen += advance(index);
    }
    if let Some(index) = trill.accidental.filter(|_| begins) {
        let [left, bottom, right, top] = GLYPHS[usize::from(index)].bbox.map(units_to_fixed);
        let small = |v: i32| v * TRILL_ACCIDENTAL_MAG / 1024;
        let [sign_left, _, sign_right, sign_top] =
            GLYPHS[usize::from(sign)].bbox.map(units_to_fixed);
        // Centred on the first symbol, its foot 0.35 sp above it.
        let at = x + staff_len((sign_right - sign_left - small(right - left)) / 2, mag);
        let baseline = -sign_top - ACCIDENTAL_MARGIN + small(bottom);
        segment.items.push(DisplayItem::glyph_mag(
            ItemKind::Trill,
            index,
            at,
            baseline,
            TRILL_ACCIDENTAL_MAG,
        ));
        segment.boxes.push((
            at + staff_len(small(left), mag),
            baseline - small(top),
            at + staff_len(small(right), mag),
            baseline - small(bottom),
        ));
    }
    Some(segment)
}

/// The lines of a system, each one once, in score order.
fn system_lines<'a>(page: &HairpinPage<'a>) -> Vec<&'a LineAtom> {
    let mut lines: Vec<&LineAtom> = Vec::new();
    for atom in page.atoms {
        for line in &atom.lines {
            if !lines.iter().any(|l| l.id == line.id) {
                lines.push(line);
            }
        }
    }
    lines.sort_by_key(|l| l.id);
    lines
}

/// Draws the ottavas then the pedals of one staff of a system (the order of
/// `SystemLayout::layoutSystemElements`, `systemlayout.cpp:1294-1295`).
/// `skyline` holds the ink of the staff; `staff_start` is the index of the
/// staff's first display item. Returns the range of the items drawn.
pub(crate) fn place_system(
    out: &mut DisplayList,
    page: &HairpinPage<'_>,
    skyline: &Skyline,
    staff_start: usize,
) -> core::ops::Range<usize> {
    let first_drawn = out.items.len();
    let lines = system_lines(page);
    if lines.is_empty() {
        return first_drawn..first_drawn;
    }
    // `SystemLayout::processLines`: the segments are autoplaced one by one,
    // then all of them enter the skyline.
    let mut segments = Vec::new();
    for line in &lines {
        let LineKind::Ottava(kind) = line.kind else {
            continue;
        };
        let Some(mut segment) = ottava(out, page, line, kind, staff_start..first_drawn) else {
            continue;
        };
        let above = matches!(kind, OttavaType::OctaveUp | OttavaType::FifteenthUp);
        let offset = if above {
            -OTTAVA_OFFSET
        } else {
            STAFF_HEIGHT + OTTAVA_OFFSET
        };
        segment.axis = autoplace(skyline, &segment.boxes, offset, above, OTTAVA_MIN_DISTANCE);
        segments.push(segment);
    }
    for segment in segments {
        emit(out, page, segment);
    }
    let mut skyline = skyline.clone();
    skyline.merge(skyline_from_items(
        &out.items[first_drawn..],
        out,
        page.y,
        page.spec,
        true,
    ));
    // The pedals of one side are then aligned (`processLines` with `align`):
    // all take the greatest y.
    let mut sides = [None::<i32>; 2];
    let mut pedals = Vec::new();
    for line in &lines {
        let LineKind::Pedal(pedal) = &line.kind else {
            continue;
        };
        let Some(mut segment) = pedal_segment(page, line, pedal) else {
            continue;
        };
        let offset = if pedal.above {
            PEDAL_ABOVE
        } else {
            PEDAL_BELOW
        };
        segment.axis = autoplace(
            &skyline,
            &segment.boxes,
            offset,
            pedal.above,
            PEDAL_MIN_DISTANCE,
        );
        let side = &mut sides[usize::from(pedal.above)];
        *side = Some(side.map_or(segment.axis, |y| y.max(segment.axis)));
        pedals.push((pedal.above, segment));
    }
    for (above, mut segment) in pedals {
        segment.axis = sides[usize::from(above)].unwrap_or(segment.axis);
        emit(out, page, segment);
    }
    first_drawn..out.items.len()
}

fn emit(out: &mut DisplayList, page: &HairpinPage<'_>, segment: Segment) {
    out.set_measure(segment.measure, page.part);
    out.set_note(None);
    for mut item in segment.items {
        item.translate_y(page.y + segment.axis);
        out.push(item);
    }
}

/// Appends the symbols of a line text from `x`, on the baseline `y`; returns
/// its width.
fn push_text(
    segment: &mut Segment,
    kind: ItemKind,
    symbols: &[u16],
    x: i32,
    y: i32,
    mag: i32,
) -> i32 {
    let mut pen = 0;
    for &index in symbols {
        let symbol = &GLYPHS[usize::from(index)];
        let [left, bottom, right, top] = symbol.bbox.map(units_to_fixed);
        let at = x + staff_len(pen, mag);
        segment.items.push(DisplayItem::glyph(kind, index, at, y));
        segment.boxes.push((
            at + staff_len(left, mag),
            y - top,
            at + staff_len(right, mag),
            y - bottom,
        ));
        pen += units_to_fixed(symbol.advance);
    }
    staff_len(text_width(symbols), mag)
}

/// Width of a run of symbols: the advances, and the ink of the last one.
fn text_width(symbols: &[u16]) -> i32 {
    let Some((&last, first)) = symbols.split_last() else {
        return 0;
    };
    first
        .iter()
        .map(|&index| units_to_fixed(GLYPHS[usize::from(index)].advance))
        .sum::<i32>()
        + units_to_fixed(GLYPHS[usize::from(last)].bbox[2])
}

/// The segment of a pedal on this system (`Pedal::linePos`,
/// `layoutTextLineBaseSegment` and `layoutPedalSegment`). Its axis is the
/// baseline of its texts.
fn pedal_segment(page: &HairpinPage<'_>, line: &LineAtom, pedal: &PedalLine) -> Option<Segment> {
    let (first, last) = (page.atoms.first()?, page.atoms.last()?);
    let begins = begins_on_system(first, line.start.measure);
    let ends = ends_on_system(last, line.end.measure);
    let mag = page.staff_mag;
    let sp = staff_len(SP, mag);
    let width = staff_len(LINE_WIDTH, mag);
    let half_head = glyph("noteheadBlack").map_or(SP / 2, |head| {
        units_to_fixed(head.bbox[2] - head.bbox[0]) / 2
    });
    let x = if begins {
        let x = page.x(line.start)?;
        if pedal.sign {
            x - sp / 2
        } else {
            match pedal.begin_hook {
                Hook::Straight | Hook::Tee => x + width / 2,
                Hook::Slanted => x + staff_len(half_head, mag),
                Hook::None => x,
            }
        }
    } else {
        page.continuation_x
    };
    let end = if !ends {
        page.open_end_x()
    } else if pedal.followed && pedal.end_hook == Hook::Slanted {
        page.x(line.end)? + staff_len(half_head, mag)
    } else {
        // Before a following pedal, further from a note than from a bar line.
        let back = if pedal.followed && line.end.segment.is_some() {
            5 * sp / 4
        } else {
            3 * sp / 4
        };
        page.x(line.end)? - back
    };
    let text = if begins {
        &pedal.begin
    } else {
        &pedal.continued
    };
    let finish: &[u16] = if ends { &pedal.finish } else { &[] };
    let mut segment = Segment {
        measure: if begins {
            line.start.measure
        } else {
            first.ordinal
        },
        axis: 0,
        items: Vec::new(),
        boxes: Vec::new(),
    };
    let text_length = push_text(&mut segment, ItemKind::Pedal, text, x, 0, mag);
    let gap = staff_len(TEXT_GAP, mag);
    let mut to = end;
    if !finish.is_empty() {
        let at = (end - staff_len(text_width(finish), mag)).max(x + text_length);
        push_text(&mut segment, ItemKind::Pedal, finish, at, 0, mag);
        to = at - gap;
    }
    if !pedal.line_visible {
        return Some(segment);
    }
    let mut from = if text.is_empty() {
        x
    } else {
        x + text_length + gap
    };
    let slant = staff_len(PEDAL_HOOK * 2 / 5, mag);
    let begin_hook = if begins { pedal.begin_hook } else { Hook::None };
    let end_hook = if ends { pedal.end_hook } else { Hook::None };
    if begin_hook == Hook::Slanted {
        from += slant;
    }
    if end_hook == Hook::Slanted {
        to -= slant;
    }
    if !text.is_empty() && from > to {
        return Some(segment);
    }
    // `alignBaseLine`: a line beside a text is half its width higher.
    let y = if text.is_empty() && finish.is_empty() {
        0
    } else {
        -LINE_WIDTH / 2
    };
    // Hooks go towards the staff.
    let height = if pedal.above { PEDAL_HOOK } else { -PEDAL_HOOK };
    let (mut line_from, mut line_to) = (from, to);
    for (hook, x, side) in [(begin_hook, from, -1), (end_hook, to, 1)] {
        let (top, bottom) = match hook {
            Hook::None => continue,
            Hook::Straight if height > 0 => (y - LINE_WIDTH / 2, y + height),
            Hook::Straight => (y + height, y + LINE_WIDTH / 2),
            Hook::Tee => (y - PEDAL_HOOK, y + PEDAL_HOOK),
            Hook::Slanted => {
                // A beam has a vertical thickness: that of the slope.
                let thickness = LINE_WIDTH * 2693 / 1000;
                let tip = x + side * slant;
                segment.items.push(DisplayItem::beam(
                    ItemKind::Pedal,
                    x,
                    y - thickness / 2,
                    tip,
                    y + height - thickness / 2,
                    thickness,
                ));
                segment
                    .boxes
                    .push((x.min(tip), y.min(y + height), x.max(tip), y.max(y + height)));
                continue;
            }
        };
        segment.items.push(DisplayItem::rect(
            ItemKind::Pedal,
            x - width / 2,
            top,
            LINE_WIDTH,
            bottom - top,
        ));
        segment
            .boxes
            .push((x - width / 2, top, x + width / 2, bottom));
        // The corner of the miter join.
        if side < 0 {
            line_from = x - width / 2;
        } else {
            line_to = x + width / 2;
        }
    }
    segment.items.push(DisplayItem::beam(
        ItemKind::Pedal,
        line_from,
        y - LINE_WIDTH / 2,
        line_to,
        y - LINE_WIDTH / 2,
        LINE_WIDTH,
    ));
    segment
        .boxes
        .push((line_from, y - LINE_WIDTH / 2, line_to, y + LINE_WIDTH / 2));
    Some(segment)
}

/// `Autoplace::autoplaceSpannerSegment`: the axis of a segment at its style
/// `offset`, pushed away from the staff until every box of its shape clears
/// the skyline by `distance`. Boxes are relative to the axis.
pub(crate) fn autoplace(
    skyline: &Skyline,
    boxes: &[Box4],
    offset: i32,
    above: bool,
    distance: i32,
) -> i32 {
    boxes.iter().fold(offset, |axis, &(x0, y0, x1, y1)| {
        if above {
            skyline
                .north()
                .min_at(x0, x1, 0)
                .map_or(axis, |top| axis.min(top - distance - y1))
        } else {
            skyline
                .south()
                .max_at(x0, x1, 0)
                .map_or(axis, |bottom| axis.max(bottom + distance - y0))
        }
    })
}

/// The segment of an ottava on this system.
fn ottava(
    out: &DisplayList,
    page: &HairpinPage<'_>,
    line: &LineAtom,
    kind: OttavaType,
    staff: core::ops::Range<usize>,
) -> Option<Segment> {
    let (first, last) = (page.atoms.first()?, page.atoms.last()?);
    let begins = begins_on_system(first, line.start.measure);
    let ends = ends_on_system(last, line.end.measure);
    let mag = page.staff_mag;
    let x = if begins {
        page.x(line.start)?
    } else {
        page.continuation_x
    };
    let width = staff_len(LINE_WIDTH, mag);
    // `layoutTextLineBaseSegment` (`tlayout.cpp:5921-5924`): "don't draw
    // backwards lines (or hooks) if text is longer than nominal line
    // length". When the ottava ends on a folded multi-measure rest the
    // reference keeps the text alone; the line variable stays `None`.
    let text_only = line.text_only && ends;
    let end = if text_only {
        None
    } else if ends {
        // `Ottava::linePos(Grip::END)`: one spatium after the end chord,
        // without overlapping the following segment.
        let next = line.next.and_then(|anchor| page.x(anchor));
        let right = out.items[staff]
            .iter()
            .filter(|item| {
                matches!(
                    item.kind,
                    ItemKind::Notehead | ItemKind::Rest | ItemKind::Flag | ItemKind::Dot
                )
            })
            .filter_map(|item| item.bbox(out))
            .filter(|&(x0, _, _, _)| x0 >= x && next.is_none_or(|next| x0 < next))
            .map(|(_, _, x1, _)| x1)
            .max();
        let end = right.or_else(|| page.x(line.end))? + staff_len(SP, mag);
        Some(next.map_or(end, |next| end.min(next)) - width / 2)
    } else {
        Some(page.open_end_x())
    };
    let above = matches!(kind, OttavaType::OctaveUp | OttavaType::FifteenthUp);
    let name = match kind {
        OttavaType::OctaveUp | OttavaType::OctaveDown => "ottava",
        OttavaType::FifteenthUp | OttavaType::FifteenthDown => "quindicesima",
    };
    let symbol: &Glyph = glyph(name)?;
    let index = glyph_index(name)?;
    let [left, bottom, right, top] = symbol.bbox.map(units_to_fixed);
    // `alignBaseLine`: `ottavaTextAlignAbove` is TOP, `...Below` BASELINE.
    let baseline = if above {
        top - LINE_WIDTH / 2
    } else {
        LINE_WIDTH / 2
    };
    let mut segment = Segment {
        measure: if begins {
            line.start.measure
        } else {
            first.ordinal
        },
        axis: 0,
        items: Vec::new(),
        boxes: Vec::new(),
    };
    segment
        .items
        .push(DisplayItem::glyph(ItemKind::Ottava, index, x, baseline));
    segment.boxes.push((
        x + staff_len(left, mag),
        baseline - top,
        x + staff_len(right, mag),
        baseline - bottom,
    ));
    let from = x + staff_len(right + TEXT_GAP, mag);
    // No line when the text leaves no room for it.
    if let Some(end) = end.filter(|&end| from <= end) {
        let hook = ends.then_some(if above { OTTAVA_HOOK } else { -OTTAVA_HOOK });
        // A dashed line goes on by half its width to the corner of the hook.
        let to = if hook.is_some() { end + width / 2 } else { end };
        for (a, b) in dashes(from, to, width, DASH, GAP) {
            segment.items.push(DisplayItem::beam(
                ItemKind::Ottava,
                a,
                -LINE_WIDTH / 2,
                b,
                -LINE_WIDTH / 2,
                LINE_WIDTH,
            ));
        }
        segment
            .boxes
            .push((from, -LINE_WIDTH / 2, to, LINE_WIDTH / 2));
        if let Some(height) = hook {
            let (y0, y1) = if height > 0 {
                (-LINE_WIDTH / 2, height)
            } else {
                (height, LINE_WIDTH / 2)
            };
            segment.items.push(DisplayItem::rect(
                ItemKind::Ottava,
                end - width / 2,
                y0,
                LINE_WIDTH,
                y1 - y0,
            ));
            segment
                .boxes
                .push((end - width / 2, y0, end + width / 2, y1));
        }
    }
    Some(segment)
}

/// `distributedDashPattern` (`tdraw.cpp`): as many dashes of `dash` line
/// widths as fit with gaps of about `gap`, the line starting and ending with
/// one. A line too short for two is solid.
pub(crate) fn dashes(from: i32, to: i32, width: i32, dash: i32, gap: i32) -> Vec<(i32, i32)> {
    let length = to - from;
    let dash = dash * width;
    let count = (length / (dash + gap * width).max(1)).max(1);
    let gap = (length - dash * (count + 1)) / count;
    if gap <= 0 {
        return alloc::vec![(from, to)];
    }
    (0..=count)
        .map(|i| {
            let start = from + i * (dash + gap);
            (start, if i == count { to } else { start + dash })
        })
        .collect()
}
