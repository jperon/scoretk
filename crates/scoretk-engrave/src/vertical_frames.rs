// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/boxlayout.cpp`,
// `systemlayout.cpp` et `pagelayout.cpp` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Vertical (`<VBox>`) and text (`<TBox>`) frames: each one is a "system"
//! without staves in the pagination (`System::vbox`, `system.cpp:217-223`).
//!
//! The frames are placed between the systems by [`arrange`], following
//! `PageLayout::collectPage` (`pagelayout.cpp:172-270`) and
//! `SystemLayout::minDistance` (`systemlayout.cpp:2900-2930`). A score whose
//! only frame is the leading title `VBox` keeps the title-frame path of
//! `credits.rs`.

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{Credit, CreditJustify, FrameText, Score, VerticalFrameKind};

use crate::atoms::MeasureAtom;
use crate::breaking::{PageRange, SystemPlan};
use crate::display::{DisplayList, ItemKind};
use crate::layout::{text_cap_height, text_descent, PageSpec};
use crate::options::EngraveOptions;
use crate::skyline::Skyline;
use crate::staffs::StaffInfo;
use crate::style::SP;

/// `paddingToNotationAbove` and `paddingToNotationBelow`
/// (`styledef.cpp:141-142`).
const PADDING_TO_NOTATION: i32 = 2 * SP;
/// The spatium of the leading title frame, which does not follow the score's
/// (`Box::absoluteFromSpatium`, `sizeIsSpatiumDependent`): 5 points.
const DEFAULT_SPATIUM_MM: f64 = 5.0 * 25.4 / 72.0;
/// Ascent of Edwin per 1000 em, the height of an empty `TBox`
/// (`boxlayout.cpp:346-347`), measured on MuseScore 4.7.4.
const EDWIN_ASCENT: i32 = 737;
/// Descent of Edwin per 1000 em (`hhea` table of the font).
const EDWIN_DESCENT: i32 = 263;
/// Line spacing of Edwin per 10000 em (`FontMetrics::lineSpacing`, used by
/// `TextLayout`), measured on MuseScore 4.7.4.
const EDWIN_LINE_SPACING: i32 = 12025;

/// One line of a `TBox`, relative to the frame's top and the page's left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameLine {
    text: String,
    x: i32,
    y: i32,
    em: i32,
    align: u8,
    bold: bool,
}

/// One vertical or text frame, measured.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBox {
    /// Index of the measure atom that follows the frame.
    atom: usize,
    height: i32,
    top_gap: i32,
    bottom_gap: i32,
    page_break: bool,
    /// A horizontal frame alone between two frames: a system without
    /// measures, which takes room and breaks but shows nothing.
    empty: bool,
    credits: Vec<Credit>,
    lines: Vec<FrameLine>,
}

/// Where one frame stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    frame: usize,
    page: usize,
    y: i32,
}

/// Whether the frames of `score` are placed one by one. A lone leading `VBox`
/// is the title frame, handled by `credits.rs`.
pub(crate) fn active(score: &Score) -> bool {
    let frames = &score.engraving.vertical_frames;
    match frames.as_slice() {
        [] => false,
        [only] if only.kind == VerticalFrameKind::Vertical && only.measure == 0 => false,
        _ => true,
    }
}

/// Records on `atom` the break that the frames following it force: a frame is
/// a system of its own (`systemlayout.cpp:199-204`).
pub(crate) fn attach(score: &Score, atom: &mut MeasureAtom, next: Option<usize>) {
    if active(score)
        && score
            .engraving
            .vertical_frames
            .iter()
            .any(|frame| Some(frame.measure) == next && frame.measure > 0)
    {
        atom.line_break = true;
    }
}

fn units(sp: f64) -> i32 {
    (sp * f64::from(SP) + 0.5) as i32
}

/// Whether a paged engraving with `options` lays the frames of `score` out.
/// Host page sizes and measure ranges keep the title frame of the frameless
/// layout.
pub(crate) fn applies(score: &Score, options: &EngraveOptions) -> bool {
    active(score)
        && options.page_width_px.is_none()
        && options.page_height_px.is_none()
        && options.measure_range.is_none()
        && !options.one_system_per_page
}

/// Measures the frames of `score` for the print page `spec`. Empty when the
/// score keeps the title-frame path: screen geometries do so, the continuous
/// view laying out no `VBox` (`scorehorizontalviewlayout.cpp:270-299`).
pub(crate) fn prepare(
    score: &Score,
    spec: &PageSpec,
    atoms: &[Vec<MeasureAtom>],
    staffs: &[StaffInfo],
    options: &EngraveOptions,
) -> Vec<FrameBox> {
    if spec.screen || !applies(score, options) {
        return Vec::new();
    }
    let Some(staff) = atoms.first() else {
        return Vec::new();
    };
    let style = &score.engraving.style;
    let mm = |value: f64| units(value / spec.spatium_mm.max(0.1));
    let atom_before = |measure: usize| {
        staff
            .iter()
            .position(|atom| atom.ordinal >= measure)
            .unwrap_or(staff.len())
    };
    let mut frames: Vec<FrameBox> = score
        .engraving
        .vertical_frames
        .iter()
        .enumerate()
        .map(|(index, frame)| {
            let title =
                index == 0 && frame.measure == 0 && frame.kind == VerticalFrameKind::Vertical;
            let scale = if title {
                DEFAULT_SPATIUM_MM / spec.spatium_mm.max(0.1)
            } else {
                1.0
            };
            // `box.cpp:51-52`: the gaps default to the style distances.
            let top_gap = units(frame.top_gap.unwrap_or(style.system_frame_distance_sp) * scale);
            let bottom_gap =
                units(frame.bottom_gap.unwrap_or(style.frame_system_distance_sp) * scale);
            let mut credits: Vec<Credit> = score
                .engraving
                .credits
                .iter()
                .skip(frame.first_credit)
                .take(frame.credit_count)
                .cloned()
                .collect();
            for credit in &mut credits {
                credit.page = 1;
            }
            let (height, lines) = match frame.kind {
                VerticalFrameKind::Text => {
                    let left = mm(frame.left_margin);
                    let right = mm(frame.right_margin);
                    let top = mm(frame.top_margin);
                    let (height, lines) = text_lines(
                        frame.texts.first(),
                        spec,
                        style.frame_font_size,
                        left,
                        right,
                        top,
                    );
                    (height + top + mm(frame.bottom_margin), lines)
                }
                // Wrapped credits can make the title frame grow; the other
                // frames keep their stored height.
                VerticalFrameKind::Vertical if title && !credits.is_empty() => (
                    crate::credits::title_frame_height(&credits, spec, style.spatium_mm.max(0.1))
                        - spec.frame_system_distance,
                    Vec::new(),
                ),
                VerticalFrameKind::Vertical => (units(frame.height * scale), Vec::new()),
            };
            FrameBox {
                atom: atom_before(frame.measure),
                height,
                top_gap,
                bottom_gap,
                page_break: frame.page_break,
                empty: false,
                credits,
                lines,
            }
        })
        .collect();
    // A `HBox` that ends its system right after a vertical frame stands alone
    // (`collectSystem` ends a system on a `VBox`, `systemlayout.cpp:199-204`).
    let height = crate::staffs::system_geometry(staffs, spec).1;
    for frame in &score.engraving.horizontal_frames {
        if !(frame.after_vertical_frame && frame.ends_system() && frame.measure > 0) {
            continue;
        }
        let atom = atom_before(frame.measure);
        let at = frames.partition_point(|other| other.atom <= atom);
        frames.insert(
            at,
            FrameBox {
                atom,
                height,
                top_gap: 0,
                bottom_gap: 0,
                page_break: frame.page_break,
                empty: true,
                credits: Vec::new(),
                lines: Vec::new(),
            },
        );
    }
    frames
}

/// Lays out the text of a `TBox` and returns the height of its bounding box,
/// from the top of the first line's ink to the bottom of the last one's.
/// // Port of `boxlayout.cpp:337-362`; the text is aligned on the frame's top
/// (`textlayout.cpp:85`).
fn text_lines(
    text: Option<&FrameText>,
    spec: &PageSpec,
    style_size: f64,
    left: i32,
    right: i32,
    top: i32,
) -> (i32, Vec<FrameLine>) {
    let ascent = crate::credits::frame_text_em(spec, style_size) * EDWIN_ASCENT / 1000;
    let Some(text) = text else {
        return (ascent, Vec::new());
    };
    let base = text.font_size.unwrap_or(style_size);
    let mut runs: Vec<(String, f64, bool)> = alloc::vec![(String::new(), base, true)];
    for fragment in text.text.fragments() {
        for (index, part) in fragment.text.split('\n').enumerate() {
            if index > 0 {
                runs.push((String::new(), base, true));
            }
            if let Some(run) = runs.last_mut() {
                if !part.is_empty() {
                    if run.0.is_empty() {
                        run.1 = fragment.format.font_size.unwrap_or(base);
                    }
                    run.0.push_str(part);
                    run.2 &= fragment.format.bold;
                }
            }
        }
    }
    let (x, align) = match text.justify {
        CreditJustify::Left => (spec.margin_left + left, 0),
        CreditJustify::Center => (spec.margin_left + spec.printable_width / 2, 1),
        CreditJustify::Right => (spec.margin_left + spec.printable_width - right, 2),
    };
    let mut lines = Vec::new();
    let mut baseline = 0;
    let mut height = 0;
    for (index, (run, size, bold)) in runs.into_iter().enumerate() {
        let bold = bold && !run.is_empty() && spec.credit_bold_runs;
        let em = crate::credits::frame_text_em(spec, size);
        let cap = text_cap_height(&run, em, bold);
        baseline += if index == 0 {
            cap
        } else {
            em * EDWIN_LINE_SPACING / 10000
        };
        // An empty line still has a box, from its ascent down to the descent
        // of the font (`textlayout.cpp:308-310`).
        if !run.is_empty() {
            height = baseline + text_descent(&run, em, false);
        } else if index > 0 {
            height = height.max(baseline - em * (EDWIN_ASCENT - EDWIN_DESCENT) / 1000);
        }
        lines.push(FrameLine {
            y: top + baseline - cap,
            text: run,
            x,
            em,
            align,
            bold,
        });
    }
    (height, lines)
}

/// The previous item of a page.
#[derive(Clone, Copy)]
enum Previous {
    Frame(i32),
    System(i32),
}

/// The running position of `collectPage`.
#[derive(Clone, Copy)]
struct Cursor {
    bottom: i32,
    page: usize,
    previous: Option<Previous>,
    forced: bool,
}

impl Cursor {
    fn start() -> Self {
        Self {
            bottom: 0,
            page: 0,
            previous: None,
            forced: false,
        }
    }

    fn after_system(system: &SystemPlan) -> Self {
        Self {
            bottom: system.y + system.height,
            page: system.page,
            previous: Some(Previous::System(system.min_bottom)),
            forced: system.page_break,
        }
    }

    /// Places a frame and returns its top. // Port of `minDistance`
    /// (`systemlayout.cpp:2911-2930`); two frames add their gaps in
    /// MuseScore 4.7.4 (measured, the reference), where the development
    /// sources take the larger one. A first frame stands at the top margin
    /// (`pagelayout.cpp:181-184`).
    fn frame(&mut self, spec: &PageSpec, frame: &FrameBox) -> i32 {
        if frame.empty {
            let ink = Ink {
                height: frame.height,
                min_top: 0,
                min_bottom: 0,
                page_break: frame.page_break,
            };
            return self.system(spec, ink, spec.min_system_distance);
        }
        let distance = self.previous.map(|previous| match previous {
            Previous::Frame(gap) => gap + frame.top_gap,
            Previous::System(min_bottom) => frame.top_gap.max(min_bottom + PADDING_TO_NOTATION),
        });
        let end = spec.page_bottom(self.page);
        let y = match distance {
            Some(distance) if !self.forced && self.bottom + distance + frame.height < end => {
                self.bottom + distance
            }
            Some(_) => {
                self.page += 1;
                spec.margin_top + spec.header_extra(self.page)
            }
            None => spec.margin_top + spec.header_extra(self.page),
        };
        self.bottom = y + frame.height;
        self.previous = Some(Previous::Frame(frame.bottom_gap));
        self.forced = frame.page_break;
        y
    }

    /// Places a system, `gap` below a preceding system, and returns its y.
    fn system(&mut self, spec: &PageSpec, ink: Ink, gap: i32) -> i32 {
        // `pagelayout.cpp:186-201`: a header adds its extension and padding
        // to the first system's distance (`:199-201`).
        let extra = spec.header_extra(self.page);
        let first = spec.staff_upper_border.max(ink.min_top + extra);
        let distance = self.previous.map(|previous| match previous {
            Previous::Frame(gap) => gap.max(ink.min_top + PADDING_TO_NOTATION),
            Previous::System(_) => gap,
        });
        let clearance = ink.min_bottom.max(spec.staff_lower_border);
        let end = spec.page_bottom(self.page);
        let y = match distance {
            Some(distance)
                if !self.forced && self.bottom + distance + ink.height + clearance < end =>
            {
                self.bottom + distance
            }
            Some(_) => {
                self.page += 1;
                let extra = spec.header_extra(self.page);
                spec.margin_top + spec.staff_upper_border.max(ink.min_top + extra)
            }
            None => spec.margin_top + first,
        };
        self.bottom = y + ink.height;
        self.previous = Some(Previous::System(ink.min_bottom));
        self.forced = ink.page_break;
        y
    }
}

/// What the pagination needs to know of a system.
#[derive(Clone, Copy)]
struct Ink {
    height: i32,
    min_top: i32,
    min_bottom: i32,
    page_break: bool,
}

/// For the gap above the system `index`: `None` when no frame stands there,
/// `Some(None)` when its height is fixed, `Some(Some(y))` when the space below
/// `y`, the bottom of a system without measures, can still be stretched.
pub(crate) fn gap_above(
    spec: &PageSpec,
    systems: &[SystemPlan],
    index: usize,
) -> Option<Option<i32>> {
    if !separated(spec, systems, index) {
        return None;
    }
    let mut cursor = index.checked_sub(1).map_or_else(Cursor::start, |previous| {
        Cursor::after_system(&systems[previous])
    });
    let mut stretched = None;
    for frame in frames_before(spec, systems, index) {
        let frame = &spec.vertical_frames[frame];
        cursor.frame(spec, frame);
        stretched = frame.empty.then_some(cursor.bottom);
    }
    Some(stretched)
}

/// The items that do not push a system away from the frame above it.
/// Measured on MuseScore 4.7.4: its distance (`systemlayout.cpp:2911-2913`)
/// is the same with or without a tempo or a volta above the staff.
pub(crate) fn ignored_below_frame(kind: ItemKind) -> bool {
    matches!(kind, ItemKind::Tempo | ItemKind::Volta)
}

/// Replaces `min_top` of the systems that stand below a frame, from the
/// skylines built without [`ignored_below_frame`].
pub(crate) fn set_min_tops(
    systems: &mut [SystemPlan],
    spec: &PageSpec,
    skylines: &[Vec<Vec<Skyline>>],
    pages: &[PageRange],
) {
    for (page, range) in skylines.iter().zip(pages) {
        for (offset, staffs) in page.iter().enumerate() {
            let index = range.first + offset;
            if !separated(spec, systems, index) {
                continue;
            }
            if let (Some(system), Some(first)) = (systems.get_mut(index), staffs.first()) {
                system.min_top = (-first.north().max()).max(0);
            }
        }
    }
}

/// Assigns the pages and positions of the systems around the frames.
/// `gaps[i]` is the distance between the systems `i` and `i + 1` when no
/// frame stands between them. Returns the number of pages.
pub(crate) fn arrange(systems: &mut [SystemPlan], spec: &PageSpec, gaps: &[i32]) -> usize {
    let mut cursor = Cursor::start();
    let mut next = 0;
    for (index, system) in systems.iter_mut().enumerate() {
        while let Some(frame) = spec.vertical_frames.get(next) {
            if frame.atom > system.first {
                break;
            }
            cursor.frame(spec, frame);
            next += 1;
        }
        let gap = index
            .checked_sub(1)
            .and_then(|previous| gaps.get(previous).copied())
            .unwrap_or(spec.min_system_distance);
        let ink = Ink {
            height: system.height,
            min_top: system.min_top,
            min_bottom: system.min_bottom,
            page_break: system.page_break,
        };
        system.y = cursor.system(spec, ink, gap);
        system.page = cursor.page;
    }
    for frame in spec.vertical_frames.iter().skip(next) {
        cursor.frame(spec, frame);
    }
    cursor.page + 1
}

/// The frames standing between the systems `index - 1` and `index`
/// (`systems.len()` for the trailing ones).
fn frames_before(spec: &PageSpec, systems: &[SystemPlan], index: usize) -> core::ops::Range<usize> {
    let count = |system: Option<&SystemPlan>| {
        system.map_or(spec.vertical_frames.len(), |system| {
            spec.vertical_frames
                .partition_point(|frame| frame.atom <= system.first)
        })
    };
    let start = index
        .checked_sub(1)
        .map_or(0, |previous| count(systems.get(previous)));
    start..count(systems.get(index))
}

/// Whether frames separate the systems `index - 1` and `index`: the distance
/// is then fixed (`pagelayout.cpp:535-541`, `verticalgapdata.cpp:87-93`).
pub(crate) fn separated(spec: &PageSpec, systems: &[SystemPlan], index: usize) -> bool {
    !spec.vertical_frames.is_empty() && !frames_before(spec, systems, index).is_empty()
}

/// Final positions of the frames, from the final positions of the systems.
pub(crate) fn place(spec: &PageSpec, systems: &[SystemPlan]) -> Vec<Placed> {
    let mut placed = Vec::new();
    for index in 0..=systems.len() {
        let mut cursor = index.checked_sub(1).map_or_else(Cursor::start, |previous| {
            Cursor::after_system(&systems[previous])
        });
        for frame in frames_before(spec, systems, index) {
            let y = cursor.frame(spec, &spec.vertical_frames[frame]);
            placed.push(Placed {
                frame,
                page: cursor.page,
                y,
            });
        }
    }
    placed
}

/// Bottom of the frames that follow the system `last` on its page, with the
/// room to keep below them (`pagelayout.cpp:257-264`, `System::minBottom`,
/// `system.cpp:925-928`).
pub(crate) fn trailing(spec: &PageSpec, systems: &[SystemPlan], last: usize) -> Option<(i32, i32)> {
    if spec.vertical_frames.is_empty() {
        return None;
    }
    let system = systems.get(last)?;
    let mut cursor = Cursor::after_system(system);
    let mut found = None;
    for frame in frames_before(spec, systems, last + 1) {
        let frame = &spec.vertical_frames[frame];
        cursor.frame(spec, frame);
        if cursor.page != system.page {
            break;
        }
        found = Some((cursor.bottom, frame.bottom_gap.max(spec.staff_lower_border)));
    }
    found
}

/// Adds the pages that hold frames only.
pub(crate) fn add_frame_pages(pages: &mut Vec<PageRange>, spec: &PageSpec) {
    for placed in &spec.placed_frames {
        if !pages.iter().any(|range| range.page == placed.page) {
            let at = pages.partition_point(|range| range.page < placed.page);
            let first = pages.get(at).map_or_else(
                || pages.last().map_or(0, |range| range.first + range.count),
                |range| range.first,
            );
            pages.insert(
                at,
                PageRange {
                    page: placed.page,
                    first,
                    count: 0,
                    ys: Vec::new(),
                },
            );
        }
    }
}

/// Draws the frames of one page.
pub(crate) fn draw(out: &mut DisplayList, spec: &PageSpec, page: usize) {
    for placed in spec
        .placed_frames
        .iter()
        .filter(|placed| placed.page == page)
    {
        let frame = &spec.vertical_frames[placed.frame];
        if !frame.credits.is_empty() {
            let mut frame_spec = spec.clone();
            frame_spec.margin_top = placed.y;
            frame_spec.title_frame_height = frame.height + spec.frame_system_distance;
            crate::layout::place_credits(out, &frame.credits, &frame_spec, 0);
        }
        for line in &frame.lines {
            crate::layout::place_text(
                out,
                &line.text,
                line.x,
                placed.y + line.y,
                line.em,
                line.bold,
                line.align,
                1024,
            );
        }
    }
}
