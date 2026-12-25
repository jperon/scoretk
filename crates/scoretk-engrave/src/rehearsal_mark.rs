// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tlayout.cpp:4436-4510`
// (`TLayout::layoutRehearsalMark`), `src/engraving/dom/textbase.cpp:1837-1869`
// (`TextBase::layoutFrame`), `src/engraving/rendering/score/tdraw.cpp:1701-1725`
// (`TDraw::drawTextBase`) and `src/engraving/dom/barline.h:41-48` of MuseScore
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

//! Rehearsal-mark horizontal anchor and frame drawing.
//!
//! `TLayout::layoutRehearsalMark` aligns a mark on its measure's bar line,
//! except at the first measure of a system with a header and no start repeat,
//! where it starts at the right edge of the header element (`tlayout.cpp:
//! 4449-4492`). The frame is `TextBase::layoutFrame` (`textbase.cpp:
//! 1837-1869`): the text bbox grown by `padding + 0.5 * frameWidth`, then by
//! half a pen for the item bbox; `TDraw::drawTextBase` strokes it with
//! `frameWidth` (`tdraw.cpp:1701-1725`), rounded by `frameRound` for a square
//! frame and an ellipse for a circle frame.

use scoretk_core::model::RehearsalFrame;

use crate::atoms::{Atom, AtomKind, DirectionAtom, MeasureAtom};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};

/// PT of the rehearsal-mark frame; `tlayout.cpp:4449-4492` abscissa.
///
/// Returns `None` when the mark is not on a measure-start segment: keep the
/// segment x. Otherwise returns the page x anchor in use by
/// `TLayout::layoutRehearsalMark`: the bar line (measure start) or, at the
/// first measure of a system without start repeat and with a header, the
/// right edge of the last header element before the first chord/rest.
pub(crate) fn anchor_x(
    atom: &MeasureAtom,
    direction: &DirectionAtom,
    events: &[(i32, &Atom)],
    event_offset: usize,
    measure_x: i32,
    is_system_first: bool,
    style: &crate::header_layout::HeaderStyle,
) -> Option<i32> {
    // `TLayout::layoutRehearsalMark` (`tlayout.cpp:4445-4448`): only the
    // first segment of a measure (`s->rtick().isZero()`) moves.
    if direction.tick != 0 {
        return None;
    }
    let measure_start = measure_x;
    let repeat = matches!(atom.start_bar.0, 4 | 6);
    if !is_system_first || repeat {
        return Some(measure_start);
    }
    // `header = s->prev()`, skipping CHORD_REST_OR_TIME_TICK_TYPE segments
    // (`tlayout.cpp:4453-4457`): the header elements are the Clef/KeySig/
    // TimeSig events before the measure's first chord/rest.
    let mut header: Option<(i32, i32)> = None;
    for (index, event) in atom.events.iter().enumerate() {
        if matches!(
            event.kind,
            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
        ) {
            break;
        }
        if matches!(
            event.kind,
            AtomKind::Clef { .. } | AtomKind::KeySig { .. } | AtomKind::TimeSig { .. }
        ) {
            let x = events
                .get(event_offset + index)
                .map_or(measure_x + event.x, |entry| entry.0);
            let width = crate::header_layout::element_width(event, style);
            header = Some((x, width));
        }
    }
    // `if (!header || repeat || !systemFirst)` (`tlayout.cpp:4474-4479`):
    // align with the bar line. At a system start without a header, the
    // measure start is that bar line.
    let Some((x, width)) = header else {
        return Some(measure_start);
    };
    // `e = header->element(item->track()); w = e ? e->bbox().width() :
    // header->bbox().width(); posX = header->x() + w - s->x()`.
    Some(x + width)
}

/// Frame of a rehearsal mark: outer box from the ink bbox, style padding and
/// pen. Returns the outer right edge for autoplace bookkeeping.
//
// `TextBase::layoutFrame` (`dom/textbase.cpp:1837-1869`):
// frame = ink bbox; square: widen to height; circle: make square;
// adjust by (padding + frameWidth/2); bbox by frameWidth/2.
// `TDraw::drawTextBase` (`tdraw.cpp:1701-1725`): pen of frameWidth, no brush;
// rounded rect of radius frameRound, or ellipse for circle.
pub(crate) fn draw_frame(
    out: &mut DisplayList,
    frame: RehearsalFrame,
    ink: Option<(i32, i32, i32, i32)>,
    pad: i32,
    stroke: i32,
    round: i32,
) -> Option<i32> {
    if frame == RehearsalFrame::NoFrame || stroke <= 0 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = match ink {
        Some((x0, y0, x1, y1)) => (
            x0 - pad - stroke,
            y0 - pad - stroke,
            x1 + pad + stroke,
            y1 + pad + stroke,
        ),
        None => return None,
    };
    if frame == RehearsalFrame::Circle {
        // `textbase.cpp:1854-1861`: circle makes the frame square.
        let side = (x1 - x0).max(y1 - y0);
        let cx = (x0 + x1) / 2;
        let cy = (y0 + y1) / 2;
        x0 = cx - side / 2;
        x1 = cx + (side + 1) / 2;
        y0 = cy - side / 2;
        y1 = cy + (side + 1) / 2;
        draw_circle_frame(out, x0, y0, x1, y1, stroke);
    } else {
        // `textbase.cpp:1849-1853`: a square frame is at least as wide as
        // high (`if (frame.height() > frame.width())` widen both sides).
        if y1 - y0 > x1 - x0 {
            let extra = (y1 - y0 - (x1 - x0)) / 2;
            x0 -= extra;
            x1 += extra;
        }
        if round <= 0 {
            // Four thin rectangles keep the existing SVG/raster backends
            // faithful to the pen (`tdraw.cpp:1711`, square frame).
            out.push(DisplayItem::rect(
                ItemKind::RehearsalMark,
                x0,
                y0,
                x1 - x0,
                stroke,
            ));
            out.push(DisplayItem::rect(
                ItemKind::RehearsalMark,
                x0,
                y1 - stroke,
                x1 - x0,
                stroke,
            ));
            out.push(DisplayItem::rect(
                ItemKind::RehearsalMark,
                x0,
                y0,
                stroke,
                y1 - y0,
            ));
            out.push(DisplayItem::rect(
                ItemKind::RehearsalMark,
                x1 - stroke,
                y0,
                stroke,
                y1 - y0,
            ));
        } else {
            draw_rounded_frame(out, x0, y0, x1, y1, stroke, round);
        }
    }
    Some(x1)
}

/// Rounded square frame: four side rectangles and four filled cubic corner
/// paths (`Geometry::Curve`, the existing tie/slur path primitive; no new
/// public geometry kind). The outer bound is exactly `x0..x1, y0..y1`, the
/// stroke band has radius `r` on its centerline and width `stroke`.
fn draw_rounded_frame(
    out: &mut DisplayList,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    stroke: i32,
    radius: i32,
) {
    let r = radius
        .min((x1 - x0 - stroke).max(0) / 2)
        .min((y1 - y0 - stroke).max(0) / 2)
        .max(0);
    if r <= 0 {
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x0,
            y0,
            x1 - x0,
            stroke,
        ));
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x0,
            y1 - stroke,
            x1 - x0,
            stroke,
        ));
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x0,
            y0,
            stroke,
            y1 - y0,
        ));
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x1 - stroke,
            y0,
            stroke,
            y1 - y0,
        ));
        return;
    }
    let half = stroke / 2;
    let left = x0 + half;
    let right = x1 - half;
    let top = y0 + half;
    let bottom = y1 - half;
    // Straight sides, from one tangent point to the other.
    let top_w = right - r - (left + r);
    if top_w > 0 {
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            left + r,
            y0,
            top_w,
            stroke,
        ));
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            left + r,
            y1 - stroke,
            top_w,
            stroke,
        ));
    }
    let side_h = bottom - r - (top + r);
    if side_h > 0 {
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x0,
            top + r,
            stroke,
            side_h,
        ));
        out.push(DisplayItem::rect(
            ItemKind::RehearsalMark,
            x1 - stroke,
            top + r,
            stroke,
            side_h,
        ));
    }
    // Four corners, each a filled cubic crescent from one outer tangent to
    // the next (outer bound exact, inner bound at the inner arc).
    for (cx, cy, sx, sy) in [
        (left + r, top + r, -1, -1),
        (right - r, top + r, 1, -1),
        (right - r, bottom - r, 1, 1),
        (left + r, bottom - r, -1, 1),
    ] {
        out.push(DisplayItem::curve(
            ItemKind::RehearsalMark,
            corner_path(cx, cy, r, stroke, sx, sy),
        ));
    }
}

fn corner_path(cx: i32, cy: i32, r: i32, stroke: i32, sx: i32, sy: i32) -> CurvePath {
    let rf = f64::from(r);
    let pf = f64::from(stroke);
    let ro = rf + pf / 2.0;
    let ri = (rf - pf / 2.0).max(0.0);
    // Standard 90-degree cubic approximation (`kappa = 4/3*(sqrt(2)-1)`).
    let k = 0.552_284_75;
    // Outer quadrant arc from (ro,0) to (0,ro); return cubic from (0,ro) to
    // (ro,0) passing through (ri/sqrt(2), ri/sqrt(2)).
    let t = (8.0 * ri / core::f64::consts::SQRT_2 - 4.0 * ro) / 3.0;
    let map = |u: f64, v: f64| (cx + sx * u.round() as i32, cy + sy * v.round() as i32);
    CurvePath {
        start: map(ro, 0.0),
        end: map(0.0, ro),
        c1: map(ro, k * ro),
        c2: map(k * ro, ro),
        back2: map(t, ro),
        back1: map(ro, t),
        stroke: 0,
    }
}

/// Circle frame: a stroked ellipse (`tdraw.cpp:1717-1718`: `drawEllipse` with
/// the frame pen). The model has no pen-drawn-outline geometry; reuse the
/// filled `Curve` path as a ring of overlapping curved lenses. The outer
/// boundary is the exact outer circle, the inner return curves meet the
/// inner circle at each lens centre.
fn draw_circle_frame(out: &mut DisplayList, x0: i32, y0: i32, x1: i32, y1: i32, stroke: i32) {
    let cx = f64::from(x0 + x1) / 2.0;
    let cy = f64::from(y0 + y1) / 2.0;
    let ro = (f64::from(x1 - x0) / 2.0).max(1.0);
    let ri = (ro - f64::from(stroke)).max(0.0);
    let n = 32usize;
    let step = core::f64::consts::TAU / n as f64;
    let half = core::f64::consts::PI / 12.0; // 15 degrees half-span
    let k = ri / ro;
    let cos_half = sin_cos(half).1;
    let k_ctrl = (4.0 * k / cos_half - 1.0) / 3.0;
    let handle = (4.0 / 3.0) * tan(half / 2.0);
    let point = |radius: f64, angle: f64| {
        let (s, c) = sin_cos(angle);
        (cx + radius * c, cy + radius * s)
    };
    let pair = |p: (f64, f64)| (p.0.round() as i32, p.1.round() as i32);
    for i in 0..n {
        let theta = i as f64 * step;
        let a = theta - half;
        let b = theta + half;
        let p0 = point(ro, a);
        let p3 = point(ro, b);
        let (sa, ca) = sin_cos(a);
        let (sb, cb) = sin_cos(b);
        let l = handle * ro;
        let c1 = (p0.0 - l * sa, p0.1 + l * ca);
        let c2 = (p3.0 + l * sb, p3.1 - l * cb);
        let q1 = ((p3.0 - cx) * k_ctrl + cx, (p3.1 - cy) * k_ctrl + cy);
        let q2 = ((p0.0 - cx) * k_ctrl + cx, (p0.1 - cy) * k_ctrl + cy);
        out.push(DisplayItem::curve(
            ItemKind::RehearsalMark,
            CurvePath {
                start: pair(p0),
                end: pair(p3),
                c1: pair(c1),
                c2: pair(c2),
                back2: pair(q1),
                back1: pair(q2),
                stroke: 0,
            },
        ));
    }
}

/// Reduced-range sin/cos (`no_std` has no libm), shared by the circle-frame
/// approximation and the parenthesis shape sampling.
pub(crate) fn sin_cos(mut x: f64) -> (f64, f64) {
    const PI: f64 = core::f64::consts::PI;
    while x > PI {
        x -= 2.0 * PI;
    }
    while x < -PI {
        x += 2.0 * PI;
    }
    let x2 = x * x;
    let mut sin = 0.0;
    let mut term = x;
    for i in 1..=11 {
        sin += term;
        term *= -x2 / ((2 * i) as f64 * (2 * i + 1) as f64);
    }
    let mut cos = 0.0;
    let mut term = 1.0;
    for i in 1..=11 {
        cos += term;
        term *= -x2 / ((2 * i - 1) as f64 * (2 * i) as f64);
    }
    (sin, cos)
}

fn tan(x: f64) -> f64 {
    let (s, c) = sin_cos(x);
    if c.abs() < 1e-9 {
        s.signum() * 1e9
    } else {
        s / c
    }
}
