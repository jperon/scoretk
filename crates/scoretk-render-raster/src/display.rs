// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tdraw.cpp:177-330` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026: the typed painter dispatch becomes a
// walk over the display list. The scanline fill is ours (P0 spike).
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

//! Draws a `scoretk-engrave` display list into a caller-owned `Gray8` buffer.
//!
//! Layout coordinates are 1/1024 staff space; the rasteriser works in 1/256
//! pixel. `staff_px` is the staff height in pixels (14 on the Kobo at ~200
//! ppi). Lines are snapped to the pixel grid, glyphs use the generated Leland
//! quadratic outlines.

use scoretk_engrave::display::{DisplayItem, DisplayList, Geometry};
use scoretk_smufl::{text_glyph, units_to_fixed, Edge, GLYPHS, TEXT_EDGES, UPEM};

use crate::{Gray8, Path, Point, ONE};

/// Converts a layout coordinate (1/1024 sp) to rasteriser units (1/256 px).
fn to_pixels(fixed: i32, staff_px: i32) -> i32 {
    (i64::from(fixed) * i64::from(staff_px) * i64::from(ONE) / 1024) as i32
}

/// Rounds a rasteriser coordinate (1/256 px) to a whole pixel.
///
/// `Gray8::fill_rect` takes integer pixels, unlike `fill_path` which takes
/// the fixed-point `Point`s produced by `to_pixels`. Rects (staff lines,
/// stems, bar lines, ledger lines) must therefore be converted here, or
/// their 1/256-px coordinates land far outside the framebuffer and are
/// entirely clipped by `fill_rect`.
fn to_whole_pixels(units: i32) -> i32 {
    (units + ONE / 2) / ONE
}

/// One coordinate of a cubic Bézier at `t` (1/1024), in fixed staff spaces.
fn cubic_point(
    p0: (i32, i32),
    p1: (i32, i32),
    p2: (i32, i32),
    p3: (i32, i32),
    t: i32,
) -> (i32, i32) {
    let t = i64::from(t);
    let mt = 1024 - t;
    let a = mt * mt * mt;
    let b = 3 * mt * mt * t;
    let c = 3 * mt * t * t;
    let d = t * t * t;
    let denominator = 1024i64 * 1024 * 1024;
    let axis = |p0: i32, p1: i32, p2: i32, p3: i32| {
        ((a * i64::from(p0) + b * i64::from(p1) + c * i64::from(p2) + d * i64::from(p3))
            / denominator) as i32
    };
    (axis(p0.0, p1.0, p2.0, p3.0), axis(p0.1, p1.1, p2.1, p3.1))
}

/// Draws one display item into `buf`, translated by `(origin_x, origin_y)`
/// pixels. `ink` is the grey value (0 = black, 255 = white).
fn draw_item(buf: &mut Gray8<'_>, item: &DisplayItem, origin: Point, staff_px: i32, ink: u8) {
    match item.geometry {
        Geometry::Rect { x, y, w, h } => {
            buf.fill_rect(
                to_whole_pixels(origin.x + to_pixels(x, staff_px)),
                to_whole_pixels(origin.y + to_pixels(y, staff_px)),
                to_whole_pixels(to_pixels(w, staff_px)).max(1),
                to_whole_pixels(to_pixels(h, staff_px)).max(1),
                ink,
            );
        }
        Geometry::Beam {
            x1,
            y1,
            x2,
            y2,
            width,
        } => {
            let mut path = Path::new();
            let points = [
                Point::new(
                    origin.x + to_pixels(x1, staff_px),
                    origin.y + to_pixels(y1, staff_px),
                ),
                Point::new(
                    origin.x + to_pixels(x2, staff_px),
                    origin.y + to_pixels(y2, staff_px),
                ),
                Point::new(
                    origin.x + to_pixels(x2, staff_px),
                    origin.y + to_pixels(y2 + width, staff_px),
                ),
                Point::new(
                    origin.x + to_pixels(x1, staff_px),
                    origin.y + to_pixels(y1 + width, staff_px),
                ),
            ];
            path.move_to(points[0]);
            for point in &points[1..] {
                path.line_to(*point);
            }
            path.close();
            buf.fill_path(&path, ink);
        }
        Geometry::Curve(curve) => {
            // The rasteriser only has quadratic edges: flatten each cubic
            // into short line segments, fine enough at staff sizes.
            let to_px = |point: (i32, i32)| {
                Point::new(
                    origin.x + to_pixels(point.0, staff_px),
                    origin.y + to_pixels(point.1, staff_px),
                )
            };
            let mut path = Path::new();
            path.move_to(to_px(curve.start));
            for (a, b, c, d) in [
                (curve.start, curve.c1, curve.c2, curve.end),
                (curve.end, curve.back2, curve.back1, curve.start),
            ] {
                for step in 1..=16 {
                    path.line_to(to_px(cubic_point(a, b, c, d, step * 1024 / 16)));
                }
            }
            path.close();
            buf.fill_path(&path, ink);
            if curve.stroke > 0 {
                // `tdraw.cpp:2666, 3112`: round-capped contour stroke.
                let half = to_pixels(curve.stroke, staff_px) / 2;
                for (a, b, c, d) in [
                    (curve.start, curve.c1, curve.c2, curve.end),
                    (curve.end, curve.back2, curve.back1, curve.start),
                ] {
                    let mut previous = to_px(cubic_point(a, b, c, d, 0));
                    for step in 1..=16 {
                        let point = to_px(cubic_point(a, b, c, d, step * 1024 / 16));
                        let (dx, dy) = (point.x - previous.x, point.y - previous.y);
                        let length = isqrt(
                            (i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64,
                        )
                        .max(1) as i32;
                        let (nx, ny) = (-dy * half / length, dx * half / length);
                        let mut band = Path::new();
                        band.move_to(Point::new(previous.x + nx, previous.y + ny));
                        band.line_to(Point::new(point.x + nx, point.y + ny));
                        band.line_to(Point::new(point.x - nx, point.y - ny));
                        band.line_to(Point::new(previous.x - nx, previous.y - ny));
                        band.close();
                        buf.fill_path(&band, ink);
                        previous = point;
                    }
                }
            }
        }
        Geometry::Stroke {
            start,
            c1,
            c2,
            end,
            width,
        } => {
            // Flatten the cubic into a thick polyline polygon (`TDraw::draw(
            // const ChordLine*)`, `tdraw.cpp:1161-1172`).
            let to_px = |point: (i32, i32)| {
                Point::new(
                    origin.x + to_pixels(point.0, staff_px),
                    origin.y + to_pixels(point.1, staff_px),
                )
            };
            let mut points = alloc::vec::Vec::with_capacity(17);
            for step in 0..=16 {
                points.push(to_px(cubic_point(start, c1, c2, end, step * 1024 / 16)));
            }
            let half = to_pixels(width, staff_px) / 2;
            let mut left = alloc::vec::Vec::with_capacity(points.len());
            let mut right = alloc::vec::Vec::with_capacity(points.len());
            for index in 0..points.len() {
                let previous = points[index.saturating_sub(1)];
                let next = points[(index + 1).min(points.len() - 1)];
                let (dx, dy) = (next.x - previous.x, next.y - previous.y);
                let length =
                    isqrt((i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64)
                        .max(1) as i32;
                let normal_x = -dy * half / length;
                let normal_y = dx * half / length;
                left.push(Point::new(
                    points[index].x + normal_x,
                    points[index].y + normal_y,
                ));
                right.push(Point::new(
                    points[index].x - normal_x,
                    points[index].y - normal_y,
                ));
            }
            let mut path = Path::new();
            path.move_to(left[0]);
            for point in &left[1..] {
                path.line_to(*point);
            }
            for point in right.iter().rev() {
                path.line_to(*point);
            }
            path.close();
            buf.fill_path(&path, ink);
        }
        Geometry::Line {
            x1,
            y1,
            x2,
            y2,
            width,
            round_cap,
        } => {
            draw_line(
                buf,
                origin,
                staff_px,
                ink,
                (x1, y1),
                (x2, y2),
                width,
                round_cap,
            );
        }
        Geometry::Ellipse { x, y, w, h, stroke } => {
            draw_ellipse(buf, origin, staff_px, ink, x, y, w, h, stroke);
        }
        Geometry::Box { .. } => {}
        Geometry::Glyph { glyph, x, y, mag } | Geometry::Path { glyph, x, y, mag } => {
            let Some(g) = GLYPHS.get(usize::from(glyph)) else {
                return;
            };
            let base = Point::new(
                origin.x + to_pixels(x, staff_px),
                origin.y + to_pixels(y, staff_px),
            );
            let fixed = |units: i16| units_to_fixed(units) * mag / 1024;
            let mut path = Path::new();
            let mut cursor = base;
            let start = usize::from(g.edges.0);
            let end = start + usize::from(g.edges.1);
            for edge in &scoretk_smufl::EDGES[start..end] {
                match *edge {
                    // // Port of `tdraw.cpp:2595-2630`: SMuFL y is
                    // up-positive, the framebuffer y is down-positive.
                    Edge::Move(x, y) => {
                        cursor = Point::new(
                            base.x + to_pixels(fixed(x), staff_px),
                            base.y - to_pixels(fixed(y), staff_px),
                        );
                        path.move_to(cursor);
                    }
                    Edge::Line(dx, dy) => {
                        let next = Point::new(
                            cursor.x + to_pixels(fixed(dx), staff_px),
                            cursor.y - to_pixels(fixed(dy), staff_px),
                        );
                        path.line_to(next);
                        cursor = next;
                    }
                    Edge::Quad(qx, qy, x, y) => {
                        let control = Point::new(
                            cursor.x + to_pixels(fixed(qx), staff_px),
                            cursor.y - to_pixels(fixed(qy), staff_px),
                        );
                        let next = Point::new(
                            cursor.x + to_pixels(fixed(x), staff_px),
                            cursor.y - to_pixels(fixed(y), staff_px),
                        );
                        path.quad_to(control, next);
                        cursor = next;
                    }
                }
            }
            path.close();
            buf.fill_path(&path, ink);
        }
        Geometry::Rotated {
            glyph,
            x,
            y,
            mag,
            cos,
            sin,
        } => {
            let Some(g) = GLYPHS.get(usize::from(glyph)) else {
                return;
            };
            let fixed = |units: i16| units_to_fixed(units) * mag / 1024;
            // The outline point (y up) turned about the glyph origin.
            let at = |(px, py): (i32, i32)| {
                let (dx, dy) = scoretk_engrave::display::rotate((px, -py), cos, sin);
                Point::new(
                    origin.x + to_pixels(x + dx, staff_px),
                    origin.y + to_pixels(y + dy, staff_px),
                )
            };
            let mut path = Path::new();
            let mut cursor = (0, 0);
            let start = usize::from(g.edges.0);
            for edge in &scoretk_smufl::EDGES[start..start + usize::from(g.edges.1)] {
                match *edge {
                    Edge::Move(x, y) => {
                        cursor = (fixed(x), fixed(y));
                        path.move_to(at(cursor));
                    }
                    Edge::Line(dx, dy) => {
                        cursor = (cursor.0 + fixed(dx), cursor.1 + fixed(dy));
                        path.line_to(at(cursor));
                    }
                    Edge::Quad(qx, qy, dx, dy) => {
                        let control = (cursor.0 + fixed(qx), cursor.1 + fixed(qy));
                        cursor = (cursor.0 + fixed(dx), cursor.1 + fixed(dy));
                        path.quad_to(at(control), at(cursor));
                    }
                }
            }
            path.close();
            buf.fill_path(&path, ink);
        }
        Geometry::Scaled {
            glyph,
            x,
            y,
            sx,
            sy,
        } => {
            let Some(g) = GLYPHS.get(usize::from(glyph)) else {
                return;
            };
            let base = Point::new(
                origin.x + to_pixels(x, staff_px),
                origin.y + to_pixels(y, staff_px),
            );
            let scale = |value: i32, factor: i32| value * factor / 1024;
            // `sx`/`sy` were computed against fixed-point staff spaces
            // (1/1024 sp), like `Geometry::Glyph`'s `mag`; the CFF edges are
            // in font units, so they must be converted first. Without this the
            // brace was drawn at a quarter of the group's height (the SVG
            // backend already scaled fixed units, which hid the defect there).
            let fixed = |units: i16, factor: i32| scale(units_to_fixed(units), factor);
            let mut path = Path::new();
            let mut cursor = base;
            let start = usize::from(g.edges.0);
            let end = start + usize::from(g.edges.1);
            for edge in &scoretk_smufl::EDGES[start..end] {
                match *edge {
                    Edge::Move(gx, gy) => {
                        cursor = Point::new(
                            base.x + to_pixels(fixed(gx, sx), staff_px),
                            base.y - to_pixels(fixed(gy, sy), staff_px),
                        );
                        path.move_to(cursor);
                    }
                    Edge::Line(dx, dy) => {
                        let next = Point::new(
                            cursor.x + to_pixels(fixed(dx, sx), staff_px),
                            cursor.y - to_pixels(fixed(dy, sy), staff_px),
                        );
                        path.line_to(next);
                        cursor = next;
                    }
                    Edge::Quad(qx, qy, x, y) => {
                        let control = Point::new(
                            cursor.x + to_pixels(fixed(qx, sx), staff_px),
                            cursor.y - to_pixels(fixed(qy, sy), staff_px),
                        );
                        let next = Point::new(
                            cursor.x + to_pixels(fixed(x, sx), staff_px),
                            cursor.y - to_pixels(fixed(y, sy), staff_px),
                        );
                        path.quad_to(control, next);
                        cursor = next;
                    }
                }
            }
            path.close();
            buf.fill_path(&path, ink);
        }
        Geometry::Text {
            codepoint,
            x,
            y,
            size,
            bold,
            italic,
        } => {
            let Some(glyph) = text_glyph(codepoint, bold, italic) else {
                return;
            };
            let base = Point::new(
                origin.x + to_pixels(x, staff_px),
                origin.y + to_pixels(y, staff_px),
            );
            let scale = |value: i16| i32::from(value) * size / i32::from(UPEM);
            let mut path = Path::new();
            let mut cursor = base;
            let start = usize::from(glyph.edges.0);
            let end = start + usize::from(glyph.edges.1);
            for edge in &TEXT_EDGES[start..end] {
                match *edge {
                    Edge::Move(x, y) => {
                        cursor = Point::new(
                            base.x + to_pixels(scale(x), staff_px),
                            base.y - to_pixels(scale(y), staff_px),
                        );
                        path.move_to(cursor);
                    }
                    Edge::Line(dx, dy) => {
                        let next = Point::new(
                            cursor.x + to_pixels(scale(dx), staff_px),
                            cursor.y - to_pixels(scale(dy), staff_px),
                        );
                        path.line_to(next);
                        cursor = next;
                    }
                    Edge::Quad(qx, qy, x, y) => {
                        let control = Point::new(
                            cursor.x + to_pixels(scale(qx), staff_px),
                            cursor.y - to_pixels(scale(qy), staff_px),
                        );
                        let next = Point::new(
                            cursor.x + to_pixels(scale(x), staff_px),
                            cursor.y - to_pixels(scale(y), staff_px),
                        );
                        path.quad_to(control, next);
                        cursor = next;
                    }
                }
            }
            path.close();
            buf.fill_path(&path, ink);
        }
    }
}

/// A straight thick segment in rasterised pixel paths; `round_cap` adds
/// semicircular end caps (`PenCapStyle::RoundCap` of the fret barres).
#[allow(clippy::too_many_arguments)]
fn draw_line(
    buf: &mut Gray8<'_>,
    origin: Point,
    staff_px: i32,
    ink: u8,
    a: (i32, i32),
    b: (i32, i32),
    width: i32,
    round_cap: bool,
) {
    let to_px = |point: (i32, i32)| {
        Point::new(
            origin.x + to_pixels(point.0, staff_px),
            origin.y + to_pixels(point.1, staff_px),
        )
    };
    let a = to_px(a);
    let b = to_px(b);
    let half = to_pixels(width, staff_px) / 2;
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let length =
        isqrt((i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64).max(1) as i32;
    let nx = -dy * 1024 / length;
    let ny = dx * 1024 / length;
    let ux = dx * 1024 / length;
    let uy = dy * 1024 / length;
    let left_a = Point::new(a.x + nx * half / 1024, a.y + ny * half / 1024);
    let left_b = Point::new(b.x + nx * half / 1024, b.y + ny * half / 1024);
    let right_a = Point::new(a.x - nx * half / 1024, a.y - ny * half / 1024);
    let right_b = Point::new(b.x - nx * half / 1024, b.y - ny * half / 1024);
    let mut path = Path::new();
    path.move_to(left_a);
    path.line_to(left_b);
    if round_cap {
        for step in 1..8 {
            let (cos, sin) = cos_sin(step * 1024 / 8);
            path.line_to(Point::new(
                b.x + (nx * cos + ux * sin) * half / (1024 * 1024),
                b.y + (ny * cos + uy * sin) * half / (1024 * 1024),
            ));
        }
    }
    path.line_to(right_b);
    path.line_to(right_a);
    if round_cap {
        for step in 1..8 {
            let (cos, sin) = cos_sin(step * 1024 / 8);
            path.line_to(Point::new(
                a.x + (-nx * cos + ux * sin) * half / (1024 * 1024),
                a.y + (-ny * cos + uy * sin) * half / (1024 * 1024),
            ));
        }
    }
    path.close();
    buf.fill_path(&path, ink);
}

/// Filled or stroked ellipse: a 32-segment polygon, the stroke as the
/// even-odd ring between the outer and inner contours.
#[allow(clippy::too_many_arguments)]
fn draw_ellipse(
    buf: &mut Gray8<'_>,
    origin: Point,
    staff_px: i32,
    ink: u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    stroke: i32,
) {
    let cx = origin.x + to_pixels(x + w / 2, staff_px);
    let cy = origin.y + to_pixels(y + h / 2, staff_px);
    let rx = to_pixels(w / 2, staff_px);
    let ry = to_pixels(h / 2, staff_px);
    let contour = |rx: i32, ry: i32, path: &mut Path, reverse: bool| {
        const STEPS: i32 = 32;
        let mut points = alloc::vec::Vec::with_capacity(STEPS as usize);
        for step in 0..STEPS {
            let (cos, sin) = cos_sin(step * 2048 / STEPS);
            points.push(Point::new(cx + rx * cos / 1024, cy + ry * sin / 1024));
        }
        if reverse {
            points.reverse();
        }
        if let Some(first) = points.first() {
            path.move_to(*first);
            for point in &points[1..] {
                path.line_to(*point);
            }
            path.close();
        }
    };
    let mut path = Path::new();
    if stroke <= 0 {
        contour(rx, ry, &mut path, false);
    } else {
        let half = to_pixels(stroke, staff_px) / 2;
        contour(rx + half, ry + half, &mut path, false);
        contour((rx - half).max(0), (ry - half).max(0), &mut path, true);
    }
    buf.fill_path(&path, ink);
}

/// Fixed-point cosine and sine in 1/1024 for an angle in 0..2048 (full turn).
fn cos_sin(angle: i32) -> (i32, i32) {
    let angle = angle.rem_euclid(2048);
    let quarter = angle / 512;
    let t = angle % 512;
    let curve = |u: i32| u * (1024 - u) / 256;
    let s = curve(t);
    let c = curve(512 - t);
    match quarter {
        0 => (c, s),
        1 => (-s, c),
        2 => (-c, -s),
        _ => (s, -c),
    }
}

/// Draws a full page into `buf` (255 = white background, 0 = black ink).
pub fn draw_display_list(list: &DisplayList, buf: &mut Gray8<'_>, origin: Point, staff_px: i32) {
    buf.clear(255);
    for item in &list.items {
        draw_item(buf, item, origin, staff_px, 0);
    }
}

fn isqrt(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_engrave::display::{DisplayItem, DisplayList, ItemKind};

    #[test]
    fn draws_rectangles_and_glyphs() {
        let mut list = DisplayList::new(0);
        list.push(DisplayItem::rect(
            ItemKind::StaffLine,
            0,
            0,
            100 * 1024,
            113,
        ));
        list.path(ItemKind::Notehead, "noteheadBlack", 8 * 1024, 1024);
        let mut pixels = [255u8; 64 * 32];
        let mut buf = Gray8::new(&mut pixels, 64, 32).unwrap();
        draw_display_list(&list, &mut buf, Point::new(0, 0), 14);
        assert!(buf.as_slice().iter().any(|value| *value < 128));
    }

    #[test]
    fn rectangles_are_in_whole_pixels_not_fixed_point_units() {
        let mut list = DisplayList::new(0);
        // One staff space is 1024 layout units = 14 px at this staff size.
        // `fill_rect` works in whole pixels: a rect at (1 sp, 2 sp), 3 sp
        // wide, translated by (1, 2) px must land at x=15..57, y=30..32.
        list.push(DisplayItem::rect(
            ItemKind::StaffLine,
            1024,
            2048,
            3 * 1024,
            113,
        ));
        let mut pixels = [255u8; 64 * 64];
        let mut buf = Gray8::new(&mut pixels, 64, 64).unwrap();
        draw_display_list(&list, &mut buf, Point::from_pixels(1, 2), 14);
        assert_eq!(pixels[30 * 64 + 14], 255, "left of the rectangle");
        assert_eq!(pixels[30 * 64 + 15], 0, "rectangle starts at x=15");
        assert_eq!(pixels[30 * 64 + 56], 0, "rectangle ends at x=56");
        assert_eq!(pixels[30 * 64 + 57], 255, "right of the rectangle");
        assert_eq!(pixels[29 * 64 + 20], 255, "above the rectangle");
        assert_eq!(pixels[30 * 64 + 20], 0, "rectangle covers row 30");
        assert_eq!(pixels[32 * 64 + 20], 255, "below the rectangle");
    }

    #[test]
    fn an_empty_list_is_a_white_page() {
        let list = DisplayList::new(0);
        let mut pixels = [0u8; 16 * 16];
        let mut buf = Gray8::new(&mut pixels, 16, 16).unwrap();
        draw_display_list(&list, &mut buf, Point::new(0, 0), 14);
        assert!(buf.as_slice().iter().all(|value| *value == 255));
    }
}
