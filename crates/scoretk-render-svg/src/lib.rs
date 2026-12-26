// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/tdraw.cpp:177-330` and
// `paint.cpp:38-70` of MuseScore Studio 4.7.4 (tag v4.7.4), Copyright
// (C) MuseScore Limited and others, modified (rewritten in Rust) in 2026:
// one `<path>`/`<rect>` per display-list item instead of a typed
// `EngravingItem` dispatch over the whole document. The SVG structure and
// glyph deduplication idea follow Verovio's `svgdevicecontext.cpp:103-128`
// (LGPL-3.0-or-later, architecture only, no code copied).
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

//! SVG backend for `scoretk-engrave`'s display list. `no_std` + `alloc`.
//!
//! Coordinates in the SVG are fixed-point units of 1/1024 staff space, so
//! the geometry oracle can compare them to MuseScore's SVG in staff spaces
//! without any floating-point rounding in the layout stage.

#![no_std]

extern crate alloc;

mod options;
mod title;

pub use options::{render_page_with, render_systems, SvgOptions, SystemSvg};
pub use title::{render_title, TitleSvg};

use alloc::collections::BTreeSet;
use alloc::fmt::Write;
use alloc::string::String;

use scoretk_engrave::display::{DisplayItem, DisplayList, Geometry, ItemKind};
use scoretk_engrave::layout::PageSpec;
use scoretk_smufl::{units_to_fixed, Edge, GLYPHS};

/// Appends the quadratic outline of a SMuFL glyph, in fixed 1/1024 sp units.
///
/// // Port of `tdraw.cpp:2595-2630`: SMuFL glyph coordinates and anchors have
/// y increasing upwards, while MuseScore's painter (and our SVG viewBox) has
/// y increasing downwards. Negating y here keeps the glyph upright.
fn write_outline(out: &mut String, glyph_index: u16) {
    let Some(glyph) = GLYPHS.get(usize::from(glyph_index)) else {
        return;
    };
    let start = usize::from(glyph.edges.0);
    let end = start + usize::from(glyph.edges.1);
    let mut cx = 0i32;
    let mut cy = 0i32;
    for edge in &scoretk_smufl::EDGES[start..end] {
        match *edge {
            Edge::Move(x, y) => {
                cx = units_to_fixed(x);
                cy = -units_to_fixed(y);
                let _ = write!(out, "M{cx},{cy}");
            }
            Edge::Line(dx, dy) => {
                cx += units_to_fixed(dx);
                cy -= units_to_fixed(dy);
                let _ = write!(out, "L{cx},{cy}");
            }
            Edge::Quad(qx, qy, x, y) => {
                let control_x = cx + units_to_fixed(qx);
                let control_y = cy - units_to_fixed(qy);
                cx += units_to_fixed(x);
                cy -= units_to_fixed(y);
                let _ = write!(out, "Q{control_x},{control_y} {cx},{cy}");
            }
        }
    }
    let _ = write!(out, "Z");
}

/// Writes one character as XML text (the display list only holds BMP
/// codepoints, but `&`, `<`, `>` and quotes still need escaping).
fn write_xml_char(out: &mut String, character: char) {
    match character {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&apos;"),
        '\u{0}'..='\u{1f}' | '\u{7f}' | '\u{FFFE}' | '\u{FFFF}' => out.push('\u{fffd}'),
        _ => out.push(character),
    }
}

/// Writes a 1/1024 fixed-point ratio as a decimal SVG number.
fn write_ratio(out: &mut String, value: i32) {
    let magnitude = value.unsigned_abs();
    let _ = write!(
        out,
        "{}{}.{:04}",
        if value < 0 { "-" } else { "" },
        magnitude / 1024,
        (magnitude % 1024) * 10000 / 1024
    );
}

fn write_item(out: &mut String, item: &DisplayItem, options: &SvgOptions) {
    let class = item.kind.as_str();
    match item.geometry {
        Geometry::Rect { x, y, w, h } => {
            let _ = write!(
                out,
                "<rect class=\"{class}\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/>"
            );
        }
        Geometry::Beam {
            x1,
            y1,
            x2,
            y2,
            width,
        } => {
            let _ = write!(
                out,
                "<path class=\"{class}\" d=\"M{x1},{y1} L{x2},{y2} \
                 L{x2},{bottom2} L{x1},{bottom1} Z\"/>",
                bottom1 = y1 + width,
                bottom2 = y2 + width,
            );
        }
        Geometry::Text {
            codepoint,
            x,
            y,
            size,
            bold,
            italic,
        } => {
            // Emit a real text run in the same Edwin font the layout measured
            // with (`text_advance`). The browser then rasterises the font at
            // its own hinted size instead of downscaling a quadratic outline,
            // which made small lyrics and indications look washed out. One
            // element per glyph keeps the pen positions and widths identical
            // to the display list (no kerning or ligatures are applied).
            if options.text_outlines {
                options::write_text_outline(out, class, codepoint, (x, y), size, bold, italic);
            } else if let Some(character) = char::from_u32(u32::from(codepoint)) {
                let _ = write!(
                    out,
                    "<text class=\"{class}\" font-family=\"Edwin\" font-size=\"{size}\" \
                     font-weight=\"{}\"{} x=\"{x}\" y=\"{y}\">",
                    if bold { 700 } else { 400 },
                    if italic { " font-style=\"italic\"" } else { "" }
                );
                write_xml_char(out, character);
                out.push_str("</text>");
            }
        }
        Geometry::Scaled {
            glyph,
            x,
            y,
            sx,
            sy,
        } => {
            let _ = write!(
                out,
                "<path class=\"{class}\" transform=\"translate({x},{y}) scale("
            );
            write_ratio(out, sx);
            out.push(',');
            write_ratio(out, sy);
            let _ = write!(out, ")\" d=\"");
            // `write_outline` already flips SMuFL's y axis, so a positive
            // scale in both directions keeps the brace upright.
            write_outline(out, glyph);
            out.push_str("\"/>");
        }
        Geometry::Curve(path) => {
            // `TDraw::draw(SlurSegment*)` and `draw(TieSegment*)`
            // (`tdraw.cpp:2666, 3112`): a filled outline with an `endWidth`
            // round-capped contour stroke; other curves have stroke 0.
            if path.stroke > 0 {
                let _ = write!(
                    out,
                    "<path class=\"{class}\" stroke=\"#000000\" stroke-width=\"{}\" \
                     stroke-linecap=\"round\" stroke-linejoin=\"round\" \
                     fill-rule=\"evenodd\" d=\"M{},{} C{},{} {},{} {},{} C{},{} {},{} {},{} Z\"/>",
                    path.stroke,
                    path.start.0,
                    path.start.1,
                    path.c1.0,
                    path.c1.1,
                    path.c2.0,
                    path.c2.1,
                    path.end.0,
                    path.end.1,
                    path.back2.0,
                    path.back2.1,
                    path.back1.0,
                    path.back1.1,
                    path.start.0,
                    path.start.1,
                );
            } else {
                let _ = write!(
                    out,
                    "<path class=\"{class}\" d=\"M{},{} C{},{} {},{} {},{} C{},{} {},{} {},{} Z\"/>",
                    path.start.0,
                    path.start.1,
                    path.c1.0,
                    path.c1.1,
                    path.c2.0,
                    path.c2.1,
                    path.end.0,
                    path.end.1,
                    path.back2.0,
                    path.back2.1,
                    path.back1.0,
                    path.back1.1,
                    path.start.0,
                    path.start.1,
                );
            }
        }
        Geometry::Stroke {
            start,
            c1,
            c2,
            end,
            width,
        } => {
            // `TDraw::draw(const ChordLine*)` (`tdraw.cpp:1161-1172`): an open
            // path with a square cap, bevel joins and no fill. `TDraw::draw(
            // const StemSlash*)` (`tdraw.cpp:2866-2872`) uses `PenCapStyle::
            // FlatCap`, which SVG spells `butt`.
            let cap = if item.kind == ItemKind::StemSlash {
                "butt"
            } else {
                "square"
            };
            let _ = write!(
                out,
                "<path class=\"{class}\" fill=\"none\" stroke=\"#000000\" \
                 stroke-width=\"{width}\" stroke-linecap=\"{cap}\" \
                 stroke-linejoin=\"bevel\" fill-rule=\"evenodd\" \
                 d=\"M{},{} C{},{} {},{} {},{}\"/>",
                start.0, start.1, c1.0, c1.1, c2.0, c2.1, end.0, end.1,
            );
        }
        Geometry::Rotated {
            glyph,
            x,
            y,
            mag,
            cos,
            sin,
        } => {
            let _ = write!(out, "<path class=\"{class}\" transform=\"matrix(");
            for value in [cos, sin, -sin, cos] {
                write_ratio(out, value * mag / 1024);
                out.push(' ');
            }
            let _ = write!(out, "{x} {y})\" d=\"");
            write_outline(out, glyph);
            out.push_str("\"/>");
        }
        Geometry::Line {
            x1,
            y1,
            x2,
            y2,
            width,
            round_cap,
        } => {
            let _ = write!(
                out,
                "<line class=\"{class}\" x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" \
                 stroke=\"#000000\" stroke-width=\"{width}\" stroke-linecap=\"{}\" />",
                if round_cap { "round" } else { "butt" }
            );
        }
        Geometry::Ellipse { x, y, w, h, stroke } => {
            let cx = x + w / 2;
            let cy = y + h / 2;
            let rx = w / 2;
            let ry = h / 2;
            if stroke <= 0 {
                let _ = write!(
                    out,
                    "<ellipse class=\"{class}\" cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" \
                     ry=\"{ry}\" fill=\"#000000\" />"
                );
            } else {
                let _ = write!(
                    out,
                    "<ellipse class=\"{class}\" cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" \
                     ry=\"{ry}\" fill=\"none\" stroke=\"#000000\" stroke-width=\"{stroke}\" />"
                );
            }
        }
        Geometry::Box { .. } => {}
        Geometry::Glyph { glyph, x, y, mag } | Geometry::Path { glyph, x, y, mag } => {
            if mag == 1024 {
                let _ = write!(
                    out,
                    "<path class=\"{class}\" transform=\"translate({x},{y})\" d=\""
                );
            } else {
                let _ = write!(
                    out,
                    "<path class=\"{class}\" transform=\"translate({x},{y}) scale("
                );
                write_ratio(out, mag);
                let _ = write!(out, ")\" d=\"");
            }
            write_outline(out, glyph);
            out.push_str("\"/>");
        }
    }
}

/// Class of the group wrapping a note-level item.
fn note_class(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Rest => "rest",
        ItemKind::Lyrics => "lyric",
        _ => "note",
    }
}

fn is_note_level(kind: ItemKind) -> bool {
    matches!(
        kind,
        ItemKind::Notehead
            | ItemKind::Rest
            | ItemKind::Stem
            | ItemKind::Accidental
            | ItemKind::Dot
            | ItemKind::Flag
            | ItemKind::Lyrics
    )
}

/// Writes items in **display-list order**, opening and closing the
/// system/measure/staff/note group stack around them. Since no item moves,
/// the painter order (and hence the rasterised pixels) is unchanged.
fn write_grouped_items(
    out: &mut String,
    list: &DisplayList,
    items: &[&DisplayItem],
    options: &SvgOptions,
) {
    let mut measure: Option<(usize, usize)> = None; // (ordinal, part)
    let mut staff: Option<usize> = None;
    let mut note: Option<(String, &'static str)> = None;
    let mut emitted_measures = BTreeSet::new();
    let mut emitted_notes = BTreeSet::new();
    for item in items {
        let new_measure = item.source.measure_ordinal().zip(item.source.part());
        let new_staff = item.source.staff();
        let new_note = if is_note_level(item.kind) {
            item.source
                .xml_id(&list.sources)
                .map(|id| (id, note_class(item.kind)))
        } else {
            None
        };
        if new_measure != measure {
            if note.is_some() {
                out.push_str("</g>");
                note = None;
            }
            if staff.is_some() {
                out.push_str("</g>");
                staff = None;
            }
            if measure.is_some() {
                out.push_str("</g>");
            }
            measure = new_measure;
            if let Some((ordinal, part)) = new_measure {
                // Some parts repeat a measure group across staves: the
                // `id` appears only on the first group, XML ids stay unique.
                if emitted_measures.insert((part, ordinal)) {
                    let _ = write!(
                        out,
                        "<g class=\"measure\" id=\"p{part}-m{ordinal}\" data-ordinal=\"{ordinal}\">"
                    );
                } else {
                    let _ = write!(out, "<g class=\"measure\" data-ordinal=\"{ordinal}\">");
                }
            }
        }
        if new_staff != staff {
            if note.is_some() {
                out.push_str("</g>");
                note = None;
            }
            if staff.is_some() {
                out.push_str("</g>");
            }
            staff = new_staff;
            if let Some(value) = new_staff {
                let _ = write!(out, "<g class=\"staff\" data-staff=\"{value}\">");
            }
        }
        if new_note != note {
            if note.is_some() {
                out.push_str("</g>");
            }
            note = new_note.clone();
            if let Some((id, class)) = &new_note {
                if emitted_notes.insert(id.clone()) {
                    let _ = write!(out, "<g class=\"{class}\" id=\"{id}\" data-note=\"{id}\">");
                } else {
                    let _ = write!(out, "<g class=\"{class}\" data-note=\"{id}\">");
                }
            }
        }
        write_item(out, item, options);
    }
    if note.is_some() {
        out.push_str("</g>");
    }
    if staff.is_some() {
        out.push_str("</g>");
    }
    if measure.is_some() {
        out.push_str("</g>");
    }
}

/// Renders one page. The output keeps one path/rect per display item so the
/// geometric oracle can extract noteheads, stems and bar lines; groups and
/// identifiers are added around them without changing any coordinate.
pub fn render_page(list: &DisplayList, spec: &PageSpec) -> String {
    render_page_with(list, spec, &SvgOptions::default())
}

/// Renders all pages of an engraver into one SVG string per page.
pub fn render_all(engraver: &scoretk_engrave::Engraver) -> alloc::vec::Vec<String> {
    let mut pages = alloc::vec::Vec::with_capacity(engraver.page_count());
    for page in 0..engraver.page_count() {
        pages.push(render_page(&engraver.page(page), engraver.spec()));
    }
    pages
}

/// Convenience re-export for the oracle's class names.
pub const fn oracle_class(kind: ItemKind) -> &'static str {
    kind.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_engrave::layout::PageSpec;

    fn sample_list() -> DisplayList {
        let mut list = DisplayList::new(0);
        list.push(DisplayItem::rect(ItemKind::StaffLine, 10, 20, 100, 1));
        list.path(ItemKind::Notehead, "noteheadBlack", 30, 40);
        list
    }

    #[test]
    fn svg_has_one_element_per_display_item() {
        let svg = render_page(&sample_list(), &PageSpec::default());
        assert!(svg.contains("class=\"StaffLines\""));
        assert!(svg.contains("class=\"Note\""));
        assert!(svg.contains("<path"));
        assert!(svg.contains("<rect"));
        assert!(svg.contains("viewBox=\"0 0 "));
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn notehead_uses_quadratic_commands() {
        let svg = render_page(&sample_list(), &PageSpec::default());
        let note = svg.split("class=\"Note\"").nth(1).unwrap();
        assert!(
            note.contains('Q'),
            "notehead should have quadratic segments"
        );
    }

    #[test]
    fn text_items_are_drawn_with_the_embedded_edwin_font() {
        // Written text must be a real SVG <text> run: the browser then rasterises
        // the same Edwin font that the layout measured with, with proper
        // hinting, instead of a scale-transformed quadratic outline.
        let mut list = DisplayList::new(0);
        list.push(DisplayItem::text(
            ItemKind::Lyrics,
            u32::from('K') as u16,
            100,
            200,
            2048,
            false,
        ));
        list.push(DisplayItem::text(
            ItemKind::Tempo,
            u32::from('=') as u16,
            300,
            200,
            2048,
            true,
        ));
        let svg = render_page(&list, &PageSpec::default());
        assert!(
            svg.contains(
                "<text class=\"Lyrics\" font-family=\"Edwin\" font-size=\"2048\" \
                 font-weight=\"400\" x=\"100\" y=\"200\">K</text>"
            ),
            "lyrics are not drawn with Edwin: {svg}"
        );
        assert!(
            svg.contains(
                "<text class=\"Tempo\" font-family=\"Edwin\" font-size=\"2048\" \
                 font-weight=\"700\" x=\"300\" y=\"200\">=</text>"
            ),
            "annotations are not drawn with Edwin: {svg}"
        );
        assert!(
            !svg.contains("class=\"Lyrics\" transform"),
            "text still outlined as a path"
        );
    }

    #[test]
    fn bar_lines_are_rectangles_not_paths() {
        let mut list = sample_list();
        list.push(DisplayItem::rect(ItemKind::BarLine, 50, 20, 1, 40));
        let svg = render_page(&list, &PageSpec::default());
        let bar = svg.split("class=\"BarLine\"").nth(1).unwrap();
        assert!(bar.starts_with(" x="));
    }

    #[test]
    fn structured_groups_carry_stable_identifiers() {
        let mut list = DisplayList::new(0);
        list.set_system(2);
        list.set_staff(2, 1, 0);
        list.push(DisplayItem::rect(ItemKind::StaffLine, 0, 0, 100, 1));
        list.set_measure(7, 0);
        list.set_note(Some(scoretk_engrave::NoteIdentity::note(7, 1, 0, 4, 0)));
        list.path(ItemKind::Notehead, "noteheadBlack", 30, 40);
        list.set_note(None);
        list.set_note(Some(scoretk_engrave::NoteIdentity::note(7, 1, 0, 5, 0)));
        list.push(DisplayItem::rect(ItemKind::Rest, 50, 20, 10, 10));
        let svg = render_page(&list, &PageSpec::default());
        assert!(svg.contains("<g class=\"system\" data-system=\"2\">"));
        assert!(svg.contains("<g class=\"measure\" id=\"p0-m7\" data-ordinal=\"7\">"));
        assert!(svg.contains("<g class=\"staff\" data-staff=\"1\">"));
        assert!(svg.contains("<g class=\"note\" id=\"m7-s1-v0-c4-n0\""));
        assert!(svg.contains("<g class=\"rest\" id=\"m7-s1-v0-c5-n0\""));
    }
}
