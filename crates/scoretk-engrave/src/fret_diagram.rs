// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `TLayout::layoutFretDiagram` (`engraving/rendering/score/tlayout.cpp:2399-2569`),
// `TDraw::draw(const FretDiagram*)` (`engraving/rendering/score/tdraw.cpp:1331-1522`),
// `FretDiagram::mainWidth` (`engraving/dom/fret.cpp:263-272`) and the fret
// style defaults of MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited
// and others, modified (rewritten in Rust) in 2026.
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

//! Fretboard diagrams (`FretDiagram`): geometry, drawing and extent.
//!
//! The geometry follows the 4.7.4 C++ (`TLayout::layoutFretDiagram`,
//! `tlayout.cpp:2399-2569`; `TDraw::draw(const FretDiagram*)`,
//! `tdraw.cpp:1331-1522`). The number and fingering fonts are FreeSans in
//! MuseScore; this module uses Edwin (the only text face embedded here),
//! which is documented as a limit.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{FretDiagram, FretDot, FretDotType, FretMarkerType, FretOrientation};
use scoretk_core::model::{StyleSettings, UserOffset};

use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::layout::{
    text_cap_height, text_descent, text_em, text_ink_bounds, text_run_width, PageSpec,
};
use crate::style::SP;

/// Style values needed by the fretboard-diagram geometry.
struct Params<'a> {
    fret_y: i32,
    string_spacing: i32,
    fret_spacing: i32,
    dot_spatium_size: i32,
    nut_thickness: i32,
    num_pos: i32,
    use_custom_suffix: bool,
    custom_suffix: &'a str,
    style_extended: bool,
    barre_line_width: f64,
    barre_appearance_slur: bool,
    num_font_size: f64,
    num_font_spatium_dependent: bool,
    fingering_font_size: f64,
    fingering_font_spatium_dependent: bool,
    spatium_mm: f64,
}

impl<'a> Params<'a> {
    fn from_style(style: &'a StyleSettings) -> Self {
        let fixed = |value: f64| (value * SP as f64).round() as i32;
        Self {
            fret_y: fixed(style.fret_y_sp),
            string_spacing: fixed(style.fret_string_spacing_sp),
            fret_spacing: fixed(style.fret_fret_spacing_sp),
            dot_spatium_size: fixed(style.fret_dot_spatium_size_sp),
            nut_thickness: fixed(style.fret_nut_thickness_sp),
            num_pos: style.fret_num_pos,
            use_custom_suffix: style.fret_use_custom_suffix,
            custom_suffix: &style.fret_custom_suffix,
            style_extended: style.fret_style_extended,
            barre_line_width: style.barre_line_width,
            barre_appearance_slur: style.barre_appearance_slur,
            num_font_size: style.fret_num_font_size,
            num_font_spatium_dependent: style.fret_num_font_spatium_dependent,
            fingering_font_size: style.fret_fingering_font_size,
            fingering_font_spatium_dependent: style.fret_fingering_font_spatium_dependent,
            spatium_mm: style.spatium_mm.max(0.1),
        }
    }

    fn from_page(spec: &'a PageSpec) -> Self {
        Self {
            fret_y: spec.fret_y,
            string_spacing: spec.fret_string_spacing,
            fret_spacing: spec.fret_fret_spacing,
            dot_spatium_size: spec.fret_dot_spatium_size,
            nut_thickness: spec.fret_nut_thickness,
            num_pos: spec.fret_num_pos,
            use_custom_suffix: spec.fret_use_custom_suffix,
            custom_suffix: &spec.fret_custom_suffix,
            style_extended: spec.fret_style_extended,
            barre_line_width: spec.barre_line_width,
            barre_appearance_slur: spec.barre_appearance_slur,
            num_font_size: spec.fret_num_font_size,
            num_font_spatium_dependent: spec.fret_num_font_spatium_dependent,
            fingering_font_size: spec.fret_fingering_font_size,
            fingering_font_spatium_dependent: spec.fret_fingering_font_spatium_dependent,
            spatium_mm: spec.spatium_mm.max(0.1),
        }
    }
}

/// FreeSans `hhea` ascent (900/1000 em) and descent depth (200/1000 em):
/// the fret-number face is FreeSans (`styledef.cpp:1346`), and the
/// horizontal number in `TDraw::draw` (`tdraw.cpp:1487-1498`) is anchored by
/// its line top/bottom, so its baseline sits this far from the anchor.
const NUMBER_ASCENT_EM: f64 = 0.9;
const NUMBER_DESCENT_EM: f64 = 0.2;

/// `TLayout::layoutFretDiagram` local geometry, in fixed staff spaces.
struct Metrics {
    string_line_width: i32,
    nut_line_width: i32,
    nut_y: i32,
    string_dist: i32,
    fret_dist: i32,
    marker_size: i32,
    marker_y: i32,
    string_extend_top: i32,
    string_extend_bottom: i32,
    dot_diameter: i32,
    /// Full shape rectangle in item-local coordinates, including fingerings.
    shape_x: i32,
    shape_y: i32,
    shape_w: i32,
    shape_h: i32,
    /// Horizontal orientation (`Orientation::HORIZONTAL`).
    horizontal: bool,
    /// Bottom of the grid rectangle after the horizontal swap (`y + h`)
    /// before fingering boxes; the vertical fingering baseline hangs from it.
    grid_bottom: i32,
    /// Right edge of the grid rectangle after the swap (`x + w`) before
    /// fingering boxes; the horizontal fingerings start past it
    /// (`tlayout.cpp:2480-2491`).
    grid_right: i32,
    /// `FretDiagram::mainWidth` (`fret.cpp:263-272`).
    main_width: i32,
    fret_num_padding: i32,
    fret_text: Option<String>,
    fret_num_em: i32,
    fingering_em: i32,
    user_mag: f64,
}

impl Metrics {
    fn shape_bottom(&self) -> i32 {
        self.shape_y + self.shape_h
    }
}

fn metrics(diagram: &FretDiagram, params: &Params) -> Option<Metrics> {
    let horizontal = diagram.orientation == FretOrientation::Horizontal;
    let mag = if diagram.mag.is_finite() && diagram.mag > 0.0 {
        diagram.mag
    } else {
        1.0
    };
    let round = |value: f64| value.round() as i32;
    let spatium = round(SP as f64 * mag);
    let string_line_width = round(spatium as f64 * 0.08);
    let nut_line_width = if diagram.fret_offset != 0 || !diagram.show_nut {
        string_line_width
    } else {
        round(params.nut_thickness as f64 * mag)
    };
    let nut_y = round(-0.5 * (nut_line_width - string_line_width) as f64);
    let string_dist = round(params.string_spacing as f64 * mag);
    let fret_dist = round(params.fret_spacing as f64 * mag);
    let marker_size = round(string_dist as f64 * 0.8);
    let marker_y =
        nut_y - round(0.5 * nut_line_width as f64) - marker_size - round(0.20 * spatium as f64);
    let string_extend_top = if diagram.fret_offset != 0 && params.style_extended {
        round(-spatium as f64 * 0.2)
    } else {
        0
    };
    let string_extend_bottom = if params.style_extended {
        round(0.5 * fret_dist as f64)
    } else {
        0
    };
    let dot_diameter = round(params.dot_spatium_size as f64 * mag);
    let strings = i32::from(diagram.strings);
    let frets = i32::from(diagram.frets);
    let string_span = string_dist * (strings - 1).max(0);
    let shape_margin_above = round(1.5 * fret_dist as f64);
    let mut w = string_span + marker_size;
    let mut h = frets * fret_dist
        + string_extend_bottom
        + round(0.5 * string_line_width as f64)
        + shape_margin_above;
    let mut x = -round(marker_size as f64 * 0.5);
    let mut y = -shape_margin_above;
    let num_em_base = text_em(
        params.num_font_size,
        params.spatium_mm,
        params.num_font_spatium_dependent,
        1.0,
    );
    let fret_num_em = round(num_em_base as f64 * mag);
    let fingering_base = text_em(
        params.fingering_font_size,
        params.spatium_mm,
        params.fingering_font_spatium_dependent,
        1.0,
    );
    let fingering_em = round(fingering_base as f64 * mag);

    let mut fret_num_padding = 0;
    let mut fret_text = None;
    if diagram.fret_offset > 0 {
        let mut padding = 0.4 * string_dist as f64;
        for barre in &diagram.barres {
            if barre.start < 0 {
                continue;
            }
            let start = i32::from(barre.start);
            let end = i32::from(barre.end);
            if (start == 0 && params.num_pos == 0)
                || ((end == -1 || end == strings - 1) && params.num_pos == 1)
            {
                padding += 0.20 * dot_diameter as f64 * params.barre_line_width;
                break;
            }
        }
        let mut text = format!("{}", diagram.fret_offset + 1);
        if params.use_custom_suffix {
            text.push_str(params.custom_suffix);
        }
        // `tlayout.cpp:2434-2446`: in horizontal orientation the number
        // reserves the tight ink height of its text, not its width.
        let numw = if horizontal {
            text_cap_height(&text, fret_num_em, false) + text_descent(&text, fret_num_em, false)
        } else {
            text_run_width(&text, fret_num_em, false, false)
        };
        let padding = round(padding);
        let xdiff = numw + padding;
        w += xdiff;
        // `(numPos == 0) == isVertical` (`tlayout.cpp:2445-2447`): the shift
        // applies for numPos 0 when vertical, for numPos 1 when horizontal.
        if (params.num_pos == 0) == !horizontal {
            x -= xdiff;
        }
        fret_num_padding = padding;
        fret_text = Some(text);
    }
    if horizontal {
        // `tlayout.cpp:2449-2456`: swap (w, h) and (x, y) wholesale.
        core::mem::swap(&mut w, &mut h);
        core::mem::swap(&mut x, &mut y);
    }
    // `layoutFretDiagram` adds each fingering's tight bounding rectangle to
    // the shape before `setPos(..., -(shape().bottom() + fretY))`
    // (`tlayout.cpp:2458-2517`). Their positions stay computed from the
    // grid's own edges, not from the enlarged shape.
    let grid_bottom = y + h;
    let grid_right = x + w;
    let mut shape_left = x;
    let mut shape_top = y;
    let mut shape_right = x + w;
    let mut shape_bottom = grid_bottom;
    if diagram.show_fingering && !diagram.fingering.is_empty() {
        let padding = round(0.2 * SP as f64 * mag);
        for (index, &finger) in diagram.fingering.iter().enumerate() {
            if finger == 0 {
                continue;
            }
            let text = format!("{}", finger);
            let cap = text_cap_height(&text, fingering_em, false);
            let descent = text_descent(&text, fingering_em, false);
            // `tlayout.cpp:2478-2491`: vertical centres each digit under its
            // string and drops it below the grid; horizontal puts the pen
            // left edge past the swapped grid's right edge, on the line of
            // item index `i`, half the tight ink height down from it.
            let (pen, baseline) = if horizontal {
                (
                    grid_right + padding,
                    index as i32 * string_dist + round(0.5 * (cap + descent) as f64),
                )
            } else {
                let string = strings - 1 - index as i32;
                let center_x = string_dist * string;
                let advance = text_run_width(&text, fingering_em, false, false);
                (center_x - advance / 2, grid_bottom + cap + padding)
            };
            let (ink_left, ink_right) = text_ink_bounds(&text, fingering_em, false, false);
            shape_left = shape_left.min(pen + ink_left);
            shape_top = shape_top.min(baseline - cap);
            shape_right = shape_right.max(pen + ink_right);
            shape_bottom = shape_bottom.max(baseline + descent);
        }
    }
    Some(Metrics {
        string_line_width,
        nut_line_width,
        nut_y,
        string_dist,
        fret_dist,
        marker_size,
        marker_y,
        string_extend_top,
        string_extend_bottom,
        dot_diameter,
        shape_x: shape_left,
        shape_y: shape_top,
        shape_w: shape_right - shape_left,
        shape_h: shape_bottom - shape_top,
        horizontal,
        grid_bottom,
        grid_right,
        // `FretDiagram::mainWidth` (`fret.cpp:263-272`).
        main_width: if horizontal {
            fret_dist * frets
        } else {
            string_span
        },
        fret_num_padding,
        fret_text,
        fret_num_em,
        fingering_em,
        user_mag: mag,
    })
}

/// Local top-left of the diagram item: `(noteheadWidth - mainWidth) / 2`,
/// `-(shape.bottom() + fretY)` (`tlayout.cpp:2515-2517`).
fn item_origin(
    diagram: &FretDiagram,
    metrics: &Metrics,
    params: &Params,
    head_width: i32,
) -> (i32, i32) {
    let offset = diagram.offset.unwrap_or(UserOffset { x: 0.0, y: 0.0 });
    let dx = (offset.x * SP as f64).round() as i32;
    let dy = (offset.y * SP as f64).round() as i32;
    (
        (head_width - metrics.main_width) / 2 + dx,
        -(metrics.shape_bottom() + params.fret_y) + dy,
    )
}

/// Bounds of the diagram shape relative to its segment x and the staff top
/// (`TLayout::layoutFretDiagram` shape + position), in fixed staff spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Extent {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// Extent of a visible diagram, for the horizontal spacing pass.
pub(crate) fn extent(
    diagram: &FretDiagram,
    style: &StyleSettings,
    head_width: i32,
) -> Option<Extent> {
    if !diagram.visible {
        return None;
    }
    let params = Params::from_style(style);
    let metrics = metrics(diagram, &params)?;
    let (x, y) = item_origin(diagram, &metrics, &params, head_width);
    let left = x + metrics.shape_x;
    Some(Extent {
        left,
        right: left + metrics.shape_w,
        top: y + metrics.shape_y,
        bottom: y + metrics.shape_bottom(),
    })
}

/// Whether this diagram is drawn (visible, either orientation); used by
/// the omitted report.
pub(crate) fn drawn(diagram: &FretDiagram) -> bool {
    diagram.visible
}

/// Item-local page frame. In horizontal orientation `TDraw::draw` applies
/// `rotate(-90)` then `translate(-L, 0)` (`tdraw.cpp:1335-1339`), so a point
/// `(x, y)` of the vertical drawing lands at `(y, L - x)` in item-local
/// coordinates (`L = stringDist * (strings - 1)`, string 0 at the bottom);
/// a rectangle `(x, y, w, h)` becomes `(y, L - x - w, h, w)`.
#[derive(Clone, Copy)]
struct Frame {
    ox: i32,
    oy: i32,
    span: i32,
    horizontal: bool,
}

impl Frame {
    fn point(&self, x: i32, y: i32) -> (i32, i32) {
        if self.horizontal {
            (self.ox + y, self.oy + self.span - x)
        } else {
            (self.ox + x, self.oy + y)
        }
    }

    /// Barre-path point: local coordinates are rounded first, as before.
    fn point_rounded(&self, x: f64, y: f64) -> (i32, i32) {
        self.point(x.round() as i32, y.round() as i32)
    }

    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32, i32, i32) {
        if self.horizontal {
            (self.ox + y, self.oy + self.span - x - w, h, w)
        } else {
            (self.ox + x, self.oy + y, w, h)
        }
    }
}

fn h_line(out: &mut DisplayList, frame: &Frame, x0: i32, x1: i32, y: i32, width: i32) {
    let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (x, y, w, h) = frame.rect(a, y - width / 2, (b - a).max(1), width.max(1));
    out.push(DisplayItem::rect(ItemKind::FretDiagram, x, y, w, h));
}

fn v_line(out: &mut DisplayList, frame: &Frame, x: i32, y0: i32, y1: i32, width: i32) {
    let (a, b) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let (x, y, w, h) = frame.rect(x - width / 2, a, width.max(1), (b - a).max(1));
    out.push(DisplayItem::rect(ItemKind::FretDiagram, x, y, w, h));
}

#[allow(clippy::too_many_arguments)]
fn line(
    out: &mut DisplayList,
    frame: &Frame,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    width: i32,
    round_cap: bool,
) {
    let (x1, y1) = frame.point(x1, y1);
    let (x2, y2) = frame.point(x2, y2);
    out.push(DisplayItem::line(
        ItemKind::FretDiagram,
        x1,
        y1,
        x2,
        y2,
        width.max(1),
        round_cap,
    ));
}

fn ellipse(out: &mut DisplayList, frame: &Frame, x: i32, y: i32, w: i32, h: i32, stroke: i32) {
    let (x, y, w, h) = frame.rect(x, y, w.max(1), h.max(1));
    out.push(DisplayItem::ellipse(
        ItemKind::FretDiagram,
        x,
        y,
        w,
        h,
        stroke,
    ));
}

fn apply_barres(diagram: &FretDiagram, slur_style: bool) -> Vec<FretDot> {
    let mut dots = diagram.dots.clone();
    let strings = i32::from(diagram.strings);
    for barre in &diagram.barres {
        if barre.start < 0 {
            continue;
        }
        let start = i32::from(barre.start);
        let end = if barre.end == -1 {
            strings - 1
        } else {
            i32::from(barre.end)
        };
        if end < start {
            continue;
        }
        if slur_style {
            // `FretDiagram::addDotForDotStyleBarre` (`dom/fret.cpp:398-403`).
            for string in start..=end {
                if !dots.iter().any(|dot| i32::from(dot.string) == string) {
                    dots.push(FretDot {
                        string: string as u8,
                        fret: barre.fret,
                        kind: FretDotType::Normal,
                    });
                }
            }
        } else {
            // `FretDiagram::removeDotForDotStyleBarre` (`dom/fret.cpp:405-408`).
            dots.retain(|dot| {
                !(i32::from(dot.string) >= start
                    && i32::from(dot.string) <= end
                    && dot.fret == barre.fret)
            });
        }
    }
    dots
}

fn barre_paths(diagram: &FretDiagram, metrics: &Metrics, frame: &Frame) -> Vec<CurvePath> {
    let mut paths = Vec::new();
    let strings = i32::from(diagram.strings);
    let round = |value: f64| value.round() as i32;
    let string_dist = metrics.string_dist as f64;
    let fret_dist = metrics.fret_dist as f64;
    let slw = metrics.string_line_width as f64;
    let nut = metrics.nut_line_width as f64;
    for barre in &diagram.barres {
        if barre.start < 0 {
            continue;
        }
        let start = barre.start;
        let end = if barre.end == -1 {
            strings - 1
        } else {
            i32::from(barre.end)
        };
        let fret = i32::from(barre.fret);
        let length = end - i32::from(start);
        let inset_x = if length < 2 { 1.25 } else { 2.0 } * slw;
        let inset_y = if fret == 1 {
            nut + slw
        } else if length < 2 {
            2.0 * slw
        } else {
            inset_x
        };
        let start_x = string_dist * i32::from(start) as f64 + inset_x;
        let end_x = string_dist * end as f64 - inset_x;
        let shoulder_x = 0.2 * (end_x - start_x);
        let start_end_y = fret_dist * (fret - 1) as f64 - inset_y;
        let shoulder_y = start_end_y
            - (if length < 2 {
                0.3
            } else if length < 3 {
                0.4
            } else {
                0.5
            }) * fret_dist;
        let slur_thickness = (if length < 2 { 0.08 } else { 0.1 }) * SP as f64 * metrics.user_mag;
        let shoulder_y_for = shoulder_y - slur_thickness;
        let shoulder_y_back = shoulder_y + slur_thickness;
        let point = |x: f64, y: f64| frame.point_rounded(x, y);
        paths.push(CurvePath {
            start: point(start_x, start_end_y),
            end: point(end_x, start_end_y),
            c1: point(start_x + shoulder_x, shoulder_y_for),
            c2: point(end_x - shoulder_x, shoulder_y_for),
            back1: point(start_x + shoulder_x, shoulder_y_back),
            back2: point(end_x - shoulder_x, shoulder_y_back),
            // `pen.setWidthF(0.25 * stringLineWidth)` (`tdraw.cpp:1455`).
            stroke: round(0.25 * slw),
        });
    }
    paths
}

/// Draws one diagram (either orientation) and its chord symbol above it.
/// Returns `false` when the diagram is not visible.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    out: &mut DisplayList,
    diagram: &FretDiagram,
    harmony_text: &str,
    segment_x: i32,
    staff_y: i32,
    head_width: i32,
    spec: &PageSpec,
    staff_mag: i32,
    harmony_em: i32,
) -> bool {
    if !diagram.visible {
        return false;
    }
    let params = Params::from_page(spec);
    let Some(metrics) = metrics(diagram, &params) else {
        return false;
    };
    let (local_x, local_y) = item_origin(diagram, &metrics, &params, head_width);
    let ox = segment_x + local_x;
    let oy = staff_y + local_y;
    let x2 = metrics.string_dist * (i32::from(diagram.strings) - 1).max(0);
    let slw = metrics.string_line_width;
    let frame = Frame {
        ox,
        oy,
        span: x2,
        horizontal: metrics.horizontal,
    };

    // Shape footprint for autoplace and skylines
    // (`TLayout::layoutFretDiagram`, `tlayout.cpp:2458-2465`).
    out.push(DisplayItem::footprint(
        ItemKind::FretDiagram,
        ox + metrics.shape_x,
        oy + metrics.shape_y,
        metrics.shape_w,
        metrics.shape_h,
    ));

    // Nut (`tdraw.cpp:1351-1357`).
    let nut_half = (slw as f64 * 0.5).round() as i32;
    h_line(
        out,
        &frame,
        -nut_half,
        x2 + nut_half,
        metrics.nut_y,
        metrics.nut_line_width,
    );
    // Strings and frets (`tdraw.cpp:1360-1371`).
    let y2 = metrics.fret_dist * i32::from(diagram.frets)
        + (metrics.string_line_width as f64 * 0.5).round() as i32
        + metrics.string_extend_bottom;
    for i in 0..i32::from(diagram.strings) {
        v_line(
            out,
            &frame,
            metrics.string_dist * i,
            metrics.string_extend_top,
            y2,
            slw,
        );
    }
    for i in 1..=i32::from(diagram.frets) {
        h_line(out, &frame, 0, x2, metrics.fret_dist * i, slw);
    }

    let dots = apply_barres(diagram, params.barre_appearance_slur);
    let sym_width_f = slw as f64 * 1.2;
    let sym_width = sym_width_f.round() as i32;
    let dotd = metrics.dot_diameter;
    let dot_half = (dotd as f64 * 0.5).round() as i32;
    for dot in &dots {
        if dot.fret == 0 {
            continue;
        }
        let x = metrics.string_dist * i32::from(dot.string) - dot_half;
        let y = (metrics.fret_dist as f64 * (f64::from(dot.fret) - 0.5)).round() as i32 - dot_half;
        match dot.kind {
            FretDotType::Cross => {
                let width = (sym_width_f * 1.5).round() as i32;
                line(out, &frame, x, y, x + dotd, y + dotd, width, false);
                line(out, &frame, x + dotd, y, x, y + dotd, width, false);
            }
            FretDotType::Square => {
                // `painter->drawRect(RectF(x, y, dotd, dotd))`
                // (`tdraw.cpp:1397-1399`): the pen is centred on the rectangle
                // border, so the ink spans half a pen width outside it on all
                // four sides.
                let half = sym_width / 2;
                h_line(out, &frame, x - half, x + dotd + half, y, sym_width);
                h_line(out, &frame, x - half, x + dotd + half, y + dotd, sym_width);
                v_line(out, &frame, x, y - half, y + dotd + half, sym_width);
                v_line(out, &frame, x + dotd, y - half, y + dotd + half, sym_width);
            }
            FretDotType::Triangle => {
                let half = dotd / 2;
                line(out, &frame, x, y + dotd, x + half, y, sym_width, false);
                line(
                    out,
                    &frame,
                    x + half,
                    y,
                    x + dotd,
                    y + dotd,
                    sym_width,
                    false,
                );
                line(
                    out,
                    &frame,
                    x + dotd,
                    y + dotd,
                    x,
                    y + dotd,
                    sym_width,
                    false,
                );
            }
            _ => {
                ellipse(out, &frame, x, y, dotd, dotd, 0);
            }
        }
    }

    // Markers (`tdraw.cpp:1411-1437`).
    let marker_half = (metrics.marker_size as f64 * 0.5).round() as i32;
    for marker in &diagram.markers {
        let x = metrics.string_dist * i32::from(marker.string) - marker_half;
        let y = metrics.marker_y;
        match marker.kind {
            FretMarkerType::Circle => {
                ellipse(
                    out,
                    &frame,
                    x,
                    y,
                    metrics.marker_size,
                    metrics.marker_size,
                    sym_width,
                );
            }
            FretMarkerType::Cross => {
                line(
                    out,
                    &frame,
                    x,
                    y,
                    x + metrics.marker_size,
                    y + metrics.marker_size,
                    sym_width,
                    false,
                );
                line(
                    out,
                    &frame,
                    x,
                    y + metrics.marker_size,
                    x + metrics.marker_size,
                    y,
                    sym_width,
                    false,
                );
            }
            FretMarkerType::Other => {}
        }
    }

    // Barres (`tdraw.cpp:1442-1477`). En style liaison, `slurPaths` contient
    // un tracé par barré : ne le dessiner qu'une fois, pas dans la boucle des
    // barrés.
    if params.barre_appearance_slur {
        for path in barre_paths(diagram, &metrics, &frame) {
            out.push(DisplayItem::curve(ItemKind::FretDiagram, path));
        }
    } else {
        for barre in &diagram.barres {
            if barre.start < 0 {
                continue;
            }
            let start = i32::from(barre.start);
            let end = if barre.end == -1 {
                i32::from(diagram.strings) - 1
            } else {
                i32::from(barre.end)
            };
            let x1 = metrics.string_dist * start;
            let end_x = metrics.string_dist * end;
            let y = (metrics.fret_dist as f64 * (f64::from(barre.fret) - 0.5)).round() as i32;
            let width = (dotd as f64 * params.barre_line_width).round() as i32;
            line(out, &frame, x1, y, end_x, y, width, true);
        }
    }

    // Fret number (`tdraw.cpp:1479-1505`).
    if diagram.fret_offset > 0 {
        if let Some(text) = &metrics.fret_text {
            if metrics.horizontal {
                // `tdraw.cpp:1487-1498`: the inverse rotation cancels the
                // diagram rotation, so the text is upright in the unrotated
                // item frame, left-aligned at x = 0. numPos 0 anchors the
                // line top at y = L (AlignLeft alone), numPos 1 the line
                // bottom at y = 0 (AlignBottom).
                let baseline = if params.num_pos == 0 {
                    oy + x2 + (NUMBER_ASCENT_EM * metrics.fret_num_em as f64).round() as i32
                } else {
                    oy - (NUMBER_DESCENT_EM * metrics.fret_num_em as f64).round() as i32
                };
                crate::layout::place_text_baseline(
                    out,
                    ItemKind::Text,
                    text,
                    ox,
                    baseline,
                    metrics.fret_num_em,
                    false,
                    false,
                    0,
                    staff_mag,
                );
            } else {
                let cap = text_cap_height(text, metrics.fret_num_em, false);
                let baseline = oy + metrics.fret_dist / 2 + cap / 2;
                if params.num_pos == 0 {
                    crate::layout::place_text_baseline(
                        out,
                        ItemKind::Text,
                        text,
                        ox - metrics.fret_num_padding,
                        baseline,
                        metrics.fret_num_em,
                        false,
                        false,
                        2,
                        staff_mag,
                    );
                } else {
                    crate::layout::place_text_baseline(
                        out,
                        ItemKind::Text,
                        text,
                        ox + x2 + metrics.fret_num_padding,
                        baseline,
                        metrics.fret_num_em,
                        false,
                        false,
                        0,
                        staff_mag,
                    );
                }
            }
        }
    }

    // Fingerings (`tlayout.cpp:2467-2488`, `tdraw.cpp:1507-1520`).
    if diagram.show_fingering && !diagram.fingering.is_empty() {
        let grid_bottom = oy + metrics.grid_bottom;
        let padding = (0.2 * SP as f64 * metrics.user_mag).round() as i32;
        for (index, &finger) in diagram.fingering.iter().enumerate() {
            if finger == 0 {
                continue;
            }
            let text = format!("{}", finger);
            let cap = text_cap_height(&text, metrics.fingering_em, false);
            // Horizontal (`tdraw.cpp:1503-1517`): the inverse rotation
            // cancels too, so the digit is upright at its layout position:
            // pen left edge past the grid's right edge, baseline half the
            // tight ink height below index `i`'s string line.
            let (x, baseline, align) = if metrics.horizontal {
                let descent = text_descent(&text, metrics.fingering_em, false);
                let digit_height = cap + descent;
                (
                    ox + metrics.grid_right + padding,
                    oy + index as i32 * metrics.string_dist
                        + (0.5 * digit_height as f64).round() as i32,
                    0,
                )
            } else {
                let string = i32::from(diagram.strings) - 1 - index as i32;
                (
                    ox + metrics.string_dist * string,
                    grid_bottom + cap + padding,
                    1,
                )
            };
            crate::layout::place_text_baseline(
                out,
                ItemKind::Text,
                &text,
                x,
                baseline,
                metrics.fingering_em,
                false,
                false,
                align,
                staff_mag,
            );
        }
    }

    // Associated chord symbol, aligned to the diagram
    // (`harmonylayout.cpp:75-173`, `tlayout.cpp:2519-2527`).
    if !harmony_text.is_empty() {
        let mut baseline = oy - spec.harmony_fret_dist - metrics.nut_line_width;
        let descent = text_descent(harmony_text, harmony_em, false);
        let shape_top = oy + metrics.shape_y;
        let diff = (shape_top - (baseline + descent)) - spec.min_harmony_distance;
        if diff < 0 {
            baseline += diff;
        }
        let (x, align) = match spec.chord_alignment_to_fretboard {
            scoretk_core::model::AlignH::Left | scoretk_core::model::AlignH::Justify => (ox, 0),
            scoretk_core::model::AlignH::HCenter => (ox + metrics.main_width / 2, 1),
            scoretk_core::model::AlignH::Right => (ox + metrics.main_width, 2),
        };
        crate::layout::place_text_baseline(
            out,
            ItemKind::Harmony,
            harmony_text,
            x,
            baseline,
            harmony_em,
            false,
            false,
            align,
            staff_mag,
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use scoretk_core::model::{FretDiagram, FretOrientation, StyleSettings};

    #[test]
    fn extent_includes_fingering_ink() {
        let mut diagram = FretDiagram {
            show_fingering: true,
            fingering: vec![4, 0, 2, 0, 0, 4],
            ..FretDiagram::default()
        };
        diagram.orientation = FretOrientation::Vertical;
        let style = StyleSettings::default();
        let extent = extent(&diagram, &style, 1331).expect("extent");
        let string_dist = 717;
        let em = 1238;
        let advance = 556 * em / 1000;
        let half = advance / 2;
        let ink4_left = 28 * em / 1000;
        let ink4_right = 527 * em / 1000;
        let shape_left = -half + ink4_left;
        let shape_right = 5 * string_dist - half + ink4_right;
        let panel_bottom = 4 * 717 + 41;
        let cap = 704 * em / 1000;
        let padding = (0.2 * SP as f64).round() as i32;
        let shape_bottom = panel_bottom + cap + padding;
        let shape_top = -1076;
        let item_x = (1331 - 5 * string_dist) / 2;
        let item_y = -(shape_bottom + SP);
        assert_eq!(extent.left, item_x + shape_left);
        assert_eq!(extent.right, item_x + shape_right);
        assert_eq!(extent.top, item_y + shape_top);
        assert_eq!(extent.bottom, item_y + shape_bottom);
    }
}
