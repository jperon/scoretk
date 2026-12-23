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

use scoretk_engrave::display::{DisplayItem, DisplayList};
use scoretk_engrave::layout::PageSpec;
use scoretk_smufl::{text_glyph, Edge, TEXT_EDGES, UPEM};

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
/// `Geometry::Text`): each delta is truncated on its own, and italic text
/// keeps the upright outline since the subset carries no italic face.
pub(crate) fn text_edges(codepoint: u16, size: i32, bold: bool) -> impl Iterator<Item = Edge32> {
    let edges = text_glyph(codepoint, bold).map_or(&TEXT_EDGES[..0], |glyph| {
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
) {
    let glyph = text_glyph(codepoint, bold);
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
    for edge in text_edges(codepoint, size, bold) {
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

/// Groups the items of a page by system, writing those without one (title
/// frame) directly into `out`.
pub(crate) fn split_systems<'a>(
    list: &'a DisplayList,
    mut without_system: impl FnMut(&'a DisplayItem),
) -> BTreeMap<usize, Vec<&'a DisplayItem>> {
    let mut systems: BTreeMap<usize, Vec<&DisplayItem>> = BTreeMap::new();
    for item in &list.items {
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
    write_header(&mut out, (0, 0, width, height), options);
    // Group without reordering any item inside a (system, measure, staff)
    // bucket: the paths/rects and their coordinates stay byte-identical.
    let systems = split_systems(list, |item| write_item(&mut out, item, options));
    for (system, items) in systems {
        write_system(&mut out, list, system, &items, options);
    }
    out.push_str("\n</svg>\n");
    out
}

/// XML declaration, `<svg>` opening tag showing the box `(x, y, w, h)` of the
/// page at page scale, and the background if asked for.
pub(crate) fn write_header(
    out: &mut String,
    (x, y, width, height): (i32, i32, i32, i32),
    options: &SvgOptions,
) {
    let width_mm = PageSpec::fixed_to_mm(width);
    let height_mm = PageSpec::fixed_to_mm(height);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width_mm:.3}mm\" \
         height=\"{height_mm:.3}mm\" viewBox=\"{x} {y} {width} {height}\">"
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
pub(crate) fn write_system(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_page;
    use scoretk_engrave::display::ItemKind;

    fn text(codepoint: char, x: i32, bold: bool) -> DisplayItem {
        DisplayItem::text(ItemKind::Lyrics, codepoint as u16, x, 4000, 2048, bold)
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
