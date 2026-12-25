// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Rendering options for a host that places the drawing in its own page.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use scoretk_engrave::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use scoretk_engrave::identity::SourceRef;
use scoretk_engrave::layout::PageSpec;
use scoretk_smufl::{text_glyph, units_to_fixed, Edge, EDGES, GLYPHS, TEXT_EDGES, UPEM};

use crate::{write_grouped_items, write_item};

/// What the SVG contains besides the music. The default is the output of
/// [`crate::render_page`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgOptions {
    /// Draw written text as `<path>` outlines of the embedded Edwin subset,
    /// for readers that ignore `<text>`.
    pub text_outlines: bool,
    /// Paint the white page background.
    pub background: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            text_outlines: false,
            background: true,
        }
    }
}

/// Outline of one Edwin character, relative to its pen origin, in 1/1024 sp
/// with y downwards. Empty when the subset has no such character.
///
/// Same scaling as the raster backend (`scoretk-render-raster`,
/// `Geometry::Text`): each delta is truncated on its own.
pub(crate) fn text_edges(
    codepoint: u16,
    size: i32,
    bold: bool,
    italic: bool,
) -> impl Iterator<Item = Edge32> {
    let edges = text_glyph(codepoint, bold, italic).map_or(&TEXT_EDGES[..0], |glyph| {
        let start = usize::from(glyph.edges.0);
        &TEXT_EDGES[start..start + usize::from(glyph.edges.1)]
    });
    let scale = move |value: i16| i32::from(value) * size / i32::from(UPEM);
    let mut cursor = (0, 0);
    edges.iter().map(move |edge| match *edge {
        Edge::Move(x, y) => {
            cursor = (scale(x), -scale(y));
            Edge32::Move(cursor)
        }
        Edge::Line(dx, dy) => {
            cursor = (cursor.0 + scale(dx), cursor.1 - scale(dy));
            Edge32::Line(cursor)
        }
        Edge::Quad(qx, qy, x, y) => {
            let control = (cursor.0 + scale(qx), cursor.1 - scale(qy));
            cursor = (cursor.0 + scale(x), cursor.1 - scale(y));
            Edge32::Quad(control, cursor)
        }
    })
}

/// One outline segment with absolute points.
pub(crate) enum Edge32 {
    Move((i32, i32)),
    Line((i32, i32)),
    Quad((i32, i32), (i32, i32)),
}

/// Writes one character as a `<path>`. A character missing from the subset
/// draws nothing, as in the raster backend. White space (the subset has no
/// glyph for it) writes no element; any other missing character stays visible
/// in the markup as an empty path carrying its codepoint in `data-missing`.
pub(crate) fn write_text_outline(
    out: &mut String,
    class: &str,
    codepoint: u16,
    (x, y): (i32, i32),
    size: i32,
    bold: bool,
    italic: bool,
) {
    let glyph = text_glyph(codepoint, bold, italic);
    if glyph.is_none() && is_blank(codepoint) {
        return;
    }
    let _ = write!(
        out,
        "<path class=\"{class}\" transform=\"translate({x},{y})\""
    );
    if glyph.is_none() {
        let _ = write!(out, " data-missing=\"U+{codepoint:04X}\" d=\"\"/>");
        return;
    }
    out.push_str(" d=\"");
    let mut drawn = false;
    for edge in text_edges(codepoint, size, bold, italic) {
        drawn = true;
        let _ = match edge {
            Edge32::Move((x, y)) => write!(out, "M{x},{y}"),
            Edge32::Line((x, y)) => write!(out, "L{x},{y}"),
            Edge32::Quad((cx, cy), (x, y)) => write!(out, "Q{cx},{cy} {x},{y}"),
        };
    }
    // A space has no contour: a lone `Z` would be invalid path data.
    if drawn {
        out.push('Z');
    }
    out.push_str("\"/>");
}

fn is_blank(codepoint: u16) -> bool {
    char::from_u32(u32::from(codepoint)).is_some_and(char::is_whitespace)
}

/// Groups items by system, handing those without one to `without_system`.
fn split_systems<'a>(
    items: &'a [DisplayItem],
    mut without_system: impl FnMut(&'a DisplayItem),
) -> BTreeMap<usize, Vec<&'a DisplayItem>> {
    let mut systems: BTreeMap<usize, Vec<&DisplayItem>> = BTreeMap::new();
    for item in items {
        match item.source.system_index() {
            Some(system) => systems.entry(system).or_default().push(item),
            None => without_system(item),
        }
    }
    systems
}

/// Renders one page with the given options; see [`crate::render_page`].
pub fn render_page_with(list: &DisplayList, spec: &PageSpec, options: &SvgOptions) -> String {
    let width = spec.printable_width + 2 * spec.margin_left;
    let height = spec.page_height;
    let mut out = String::new();
    write_header(&mut out, spec, (0, 0, width, height), "", options);
    // Group without reordering any item inside a (system, measure, staff)
    // bucket: the paths/rects and their coordinates stay byte-identical.
    let systems = split_systems(&list.items, |item| write_item(&mut out, item, options));
    for (system, items) in systems {
        write_system(&mut out, list, system, &items, options);
    }
    out.push_str("\n</svg>\n");
    out
}

/// XML declaration, `<svg>` opening tag showing the box `(x, y, w, h)` of the
/// page at page scale, and the background if asked for. `attributes` is added
/// to the opening tag. The box is converted to millimetres with the page's own
/// [`PageSpec::fixed_to_mm`], hence its own staff space.
pub(crate) fn write_header(
    out: &mut String,
    spec: &PageSpec,
    (x, y, width, height): (i32, i32, i32, i32),
    attributes: &str,
    options: &SvgOptions,
) {
    let width_mm = spec.fixed_to_mm(width);
    let height_mm = spec.fixed_to_mm(height);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width_mm:.3}mm\" \
         height=\"{height_mm:.3}mm\" viewBox=\"{x} {y} {width} {height}\"{attributes}>"
    );
    out.push('\n');
    if options.background {
        let _ = write!(
            out,
            "<rect class=\"Page\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"#fff\"/>"
        );
    }
}

/// The `<g class="system">` group of one system.
fn write_system(
    out: &mut String,
    list: &DisplayList,
    system: usize,
    items: &[&DisplayItem],
    options: &SvgOptions,
) {
    let _ = write!(out, "<g class=\"system\" data-system=\"{system}\">");
    write_grouped_items(out, list, items, options);
    out.push_str("</g>");
}

/// One system of a page as a standalone drawing. Lengths are in the page's
/// 1/1024 staff space units; [`PageSpec::fixed_to_mm`] converts them at the
/// page's display spatium.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSvg {
    /// Index of the system on its page (`data-system`).
    pub system: usize,
    /// Left edge of the ink box in the page.
    pub x: i32,
    /// Top edge of the ink box in the page.
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Centre of the topmost staff line of the system, in page coordinates
    /// (also `data-staff-top` on `<svg>`); `None` when no staff line is drawn.
    pub staff_top: Option<i32>,
    pub svg: String,
}

/// Renders each system of a page as its own SVG, cropped to the ink of its
/// elements and at the scale of the page. The title frame belongs to no system
/// and is left out, and a system without ink gives no drawing. The
/// background option paints the cropped box only.
///
/// The box comes from the embedded outlines. With `<text>` (the default), a
/// viewer that draws with another font than Edwin may overflow it.
pub fn render_systems(list: &DisplayList, spec: &PageSpec, options: &SvgOptions) -> Vec<SystemSvg> {
    let mut drawings = Vec::new();
    let music = &list.items[title_frame_len(list)..];
    for (system, items) in split_systems(music, |_| {}) {
        let mut ink = Ink::EMPTY;
        for item in &items {
            add_ink(&mut ink, item, options);
        }
        if ink.right <= ink.left || ink.bottom <= ink.top {
            continue;
        }
        let (width, height) = (ink.right - ink.left, ink.bottom - ink.top);
        let staff_top = items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| match item.geometry {
                Geometry::Rect { y, h, .. } => Some(y + h / 2),
                _ => None,
            })
            .min();
        let mut attributes = String::new();
        if let Some(value) = staff_top {
            let _ = write!(attributes, " data-staff-top=\"{value}\"");
        }
        let mut svg = String::new();
        write_header(
            &mut svg,
            spec,
            (ink.left, ink.top, width, height),
            &attributes,
            options,
        );
        write_system(&mut svg, list, system, &items, options);
        svg.push_str("\n</svg>\n");
        drawings.push(SystemSvg {
            system,
            x: ink.left,
            y: ink.top,
            width,
            height,
            staff_top,
            svg,
        });
    }
    drawings
}

/// Number of title-frame items. The engraver pushes them first, before any
/// placement is set; their empty [`SourceRef`] reads as system 0.
pub(crate) fn title_frame_len(list: &DisplayList) -> usize {
    list.items
        .iter()
        .take_while(|item| item.kind == ItemKind::Text && item.source == SourceRef::none())
        .count()
}

/// Bounding box of the points drawn so far.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

impl Ink {
    pub(crate) const EMPTY: Self = Self {
        left: i32::MAX,
        top: i32::MAX,
        right: i32::MIN,
        bottom: i32::MIN,
    };

    fn point(&mut self, x: i32, y: i32) {
        self.span((x, x), (y, y));
    }

    fn span(&mut self, (left, right): (i32, i32), (top, bottom): (i32, i32)) {
        self.left = self.left.min(left);
        self.right = self.right.max(right);
        self.top = self.top.min(top);
        self.bottom = self.bottom.max(bottom);
    }
}

/// Floor and ceiling of `numerator / denominator` (`denominator > 0`).
fn outward(numerator: i64, denominator: i64) -> (i32, i32) {
    let floor = numerator.div_euclid(denominator);
    let ceil = floor + i64::from(numerator.rem_euclid(denominator) != 0);
    (floor as i32, ceil as i32)
}

/// Adds the outline of a SMuFL glyph placed at `(x, y)` with 1/1024 scales.
fn add_glyph(ink: &mut Ink, index: u16, (x, y): (i32, i32), (sx, sy): (i32, i32)) {
    let Some(glyph) = GLYPHS.get(usize::from(index)) else {
        return;
    };
    let start = usize::from(glyph.edges.0);
    let mut add = |px: i32, py: i32| {
        let (left, right) = outward(i64::from(px) * i64::from(sx), 1024);
        let (top, bottom) = outward(i64::from(py) * i64::from(sy), 1024);
        ink.span((x + left, x + right), (y + top, y + bottom));
    };
    let (mut cx, mut cy) = (0, 0);
    for edge in &EDGES[start..start + usize::from(glyph.edges.1)] {
        match *edge {
            Edge::Move(dx, dy) => {
                (cx, cy) = (units_to_fixed(dx), -units_to_fixed(dy));
            }
            Edge::Line(dx, dy) => {
                (cx, cy) = (cx + units_to_fixed(dx), cy - units_to_fixed(dy));
            }
            Edge::Quad(qx, qy, dx, dy) => {
                add(cx + units_to_fixed(qx), cy - units_to_fixed(qy));
                (cx, cy) = (cx + units_to_fixed(dx), cy - units_to_fixed(dy));
            }
        }
        add(cx, cy);
    }
}

/// Adds a cubic Bézier, sampled: its control points lie well outside the ink of
/// a slur. 64 steps miss an extremum by less than one unit.
fn add_cubic(ink: &mut Ink, points: [(i32, i32); 4]) {
    const STEPS: i64 = 64;
    for step in 0..=STEPS {
        let rest = STEPS - step;
        let weights = [
            rest * rest * rest,
            3 * rest * rest * step,
            3 * rest * step * step,
            step * step * step,
        ];
        let (mut x, mut y) = (0i64, 0i64);
        for (point, weight) in points.iter().zip(weights) {
            x += i64::from(point.0) * weight;
            y += i64::from(point.1) * weight;
        }
        let x = outward(x, STEPS * STEPS * STEPS);
        let y = outward(y, STEPS * STEPS * STEPS);
        ink.span(x, y);
    }
}

pub(crate) fn add_ink(ink: &mut Ink, item: &DisplayItem, options: &SvgOptions) {
    match item.geometry {
        Geometry::Rect { x, y, w, h } => {
            // SVG draws nothing for an empty rectangle.
            if w > 0 && h > 0 {
                ink.span((x, x + w), (y, y + h));
            }
        }
        Geometry::Beam {
            x1,
            y1,
            x2,
            y2,
            width,
        } => {
            for (x, y) in [(x1, y1), (x2, y2), (x1, y1 + width), (x2, y2 + width)] {
                ink.point(x, y);
            }
        }
        Geometry::Glyph { glyph, x, y, mag } | Geometry::Path { glyph, x, y, mag } => {
            add_glyph(ink, glyph, (x, y), (mag, mag));
        }
        Geometry::Rotated {
            x,
            y,
            mag,
            cos,
            sin,
            glyph,
        } => {
            // The turned corners of the upright ink, about the glyph origin.
            let mut upright = Ink::EMPTY;
            add_glyph(&mut upright, glyph, (0, 0), (mag, mag));
            let Ink {
                left,
                top,
                right,
                bottom,
            } = upright;
            for corner in [(left, top), (right, top), (left, bottom), (right, bottom)] {
                let (dx, dy) = scoretk_engrave::display::rotate(corner, cos, sin);
                ink.point(x + dx, y + dy);
            }
        }
        Geometry::Scaled {
            glyph,
            x,
            y,
            sx,
            sy,
        } => add_glyph(ink, glyph, (x, y), (sx, sy)),
        Geometry::Curve(path) => {
            add_cubic(ink, [path.start, path.c1, path.c2, path.end]);
            add_cubic(ink, [path.end, path.back2, path.back1, path.start]);
        }
        Geometry::Stroke {
            start, c1, c2, end, ..
        } => add_cubic(ink, [start, c1, c2, end]),
        Geometry::Line {
            x1,
            y1,
            x2,
            y2,
            width,
            round_cap,
        } => {
            let half = width / 2;
            ink.point(x1 - half, y1 - half);
            ink.point(x2 + half, y2 + half);
            if round_cap {
                ink.point(x1 + half, y1 + half);
                ink.point(x2 - half, y2 - half);
            }
        }
        Geometry::Ellipse { x, y, w, h, stroke } => {
            let half = stroke.max(0) / 2;
            ink.span((x - half, x + w + half), (y - half, y + h + half));
        }
        Geometry::Box { .. } => {}
        Geometry::Text {
            codepoint,
            x,
            y,
            size,
            bold,
            italic,
        } => {
            // A viewer without the italic face slants an upright one. A third
            // of the height covers an oblique of up to 18 degrees.
            let slanted = italic && !options.text_outlines;
            let mut add = |(px, py): (i32, i32)| {
                ink.point(x + px, y + py);
                if slanted {
                    ink.point(x + px - py / 3, y + py);
                }
            };
            for edge in text_edges(codepoint, size, bold, italic) {
                match edge {
                    Edge32::Move(point) | Edge32::Line(point) => add(point),
                    Edge32::Quad(control, point) => {
                        add(control);
                        add(point);
                    }
                }
            }
            // A `<text>` character missing from the subset is still drawn by
            // the viewer: reserve the em box of its layout advance.
            if !options.text_outlines
                && text_glyph(codepoint, bold, italic).is_none()
                && !is_blank(codepoint)
            {
                ink.span((x, x + size / 2), (y - size, y + size / 4));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_page;
    use scoretk_engrave::display::ItemKind;

    fn text(codepoint: char, x: i32, bold: bool) -> DisplayItem {
        DisplayItem::text(ItemKind::Lyrics, codepoint as u16, x, 4000, 2048, bold)
    }

    /// Every point of the `d` data of the paths, placed by their transform.
    fn path_points(svg: &str) -> Vec<(f64, f64)> {
        let numbers = |text: &str| -> Vec<f64> {
            text.split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
                .filter_map(|n| n.parse().ok())
                .collect()
        };
        let mut points = Vec::new();
        for element in svg.split("<path ").skip(1) {
            let element = element.split("/>").next().unwrap();
            let data = element.split(" d=\"").nth(1).unwrap();
            let mut place = [0.0, 0.0, 1.0, 1.0];
            if let Some(transform) = element.split("translate(").nth(1) {
                let (translate, rest) = transform.split_once(')').unwrap();
                place[..2].copy_from_slice(&numbers(translate));
                if let Some(scale) = rest.split('"').next().unwrap().split("scale(").nth(1) {
                    let scale = numbers(scale);
                    place[2] = scale[0];
                    place[3] = *scale.last().unwrap();
                }
            }
            for pair in numbers(data).chunks(2) {
                points.push((place[0] + pair[0] * place[2], place[1] + pair[1] * place[3]));
            }
        }
        points
    }

    #[test]
    fn system_box_holds_all_ink_and_skips_the_title() {
        let mut list = DisplayList::new(0);
        list.push(DisplayItem::text(
            ItemKind::Text,
            'T' as u16,
            500,
            4000,
            2048,
            true,
        ));
        list.set_system(0);
        list.push(DisplayItem::rect(
            ItemKind::StaffLine,
            2000,
            9950,
            8000,
            100,
        ));
        let head = scoretk_smufl::glyph_index("noteheadBlack").unwrap();
        list.push(DisplayItem::path_mag(
            ItemKind::Notehead,
            head,
            1000,
            9000,
            512,
        ));
        list.push(DisplayItem::curve(
            ItemKind::Slur,
            scoretk_engrave::display::CurvePath {
                start: (3000, 12000),
                end: (9000, 12000),
                c1: (4000, 16000),
                c2: (8000, 16000),
                back1: (4000, 15600),
                back2: (8000, 15600),
                stroke: 0,
            },
        ));
        // A system with nothing to see gives no drawing.
        list.set_system(1);
        list.push(text(' ', 500, false));
        let options = SvgOptions {
            text_outlines: true,
            background: false,
        };
        let drawings = render_systems(&list, &PageSpec::default(), &options);
        assert_eq!(drawings.len(), 1);
        let drawing = &drawings[0];
        assert_eq!(drawing.staff_top, Some(10000));
        assert!(drawing.svg.contains(" data-staff-top=\"10000\""));
        assert!(!drawing.svg.contains("translate(500,"), "title kept");
        let right = drawing.x + drawing.width;
        let bottom = drawing.y + drawing.height;
        assert_eq!(right, 10000);
        assert!(drawing.x >= 990 && drawing.x <= 1000, "{}", drawing.x);
        // The curve peaks at y = 15000, far above its control points' 16000.
        assert_eq!(bottom, 15000);
        let glyphs = drawing.svg.split("<path class=\"Slur\"").next().unwrap();
        let points = path_points(glyphs);
        assert!(!points.is_empty());
        for (x, y) in points {
            assert!(x >= f64::from(drawing.x) && x <= f64::from(right), "x {x}");
            assert!(y >= f64::from(drawing.y) && y <= f64::from(bottom), "y {y}");
        }
        assert!(drawing.svg.contains("scale(0.5000)"));
    }

    #[test]
    fn default_options_give_the_page_of_render_page() {
        let mut list = DisplayList::new(0);
        list.push(text('a', 100, false));
        list.path(ItemKind::Notehead, "noteheadBlack", 30, 40);
        let spec = PageSpec::default();
        assert_eq!(
            render_page(&list, &spec),
            render_page_with(&list, &spec, &SvgOptions::default())
        );
    }

    #[test]
    fn outlined_text_has_no_text_element() {
        let mut list = DisplayList::new(0);
        list.push(text('a', 100, false));
        list.push(text('a', 3000, true));
        list.push(text(' ', 5000, false));
        list.push(text('\u{3b1}', 7000, false));
        let options = SvgOptions {
            text_outlines: true,
            background: false,
        };
        let svg = render_page_with(&list, &PageSpec::default(), &options);
        assert!(!svg.contains("<text"), "{svg}");
        assert!(!svg.contains("class=\"Page\""), "{svg}");
        assert!(svg.contains("<path class=\"Lyrics\" transform=\"translate(100,4000)\" d=\"M"));
        assert!(!svg.contains("translate(5000,4000)"), "{svg}");
        assert!(svg.contains("data-missing=\"U+03B1\""), "{svg}");
        let path = |x: &str| {
            let tail = svg.split(x).nth(1).unwrap();
            String::from(tail.split("\"/>").next().unwrap())
        };
        assert_ne!(
            path("translate(100,4000)"),
            path("translate(3000,4000)"),
            "bold uses its own outlines"
        );
    }
}
