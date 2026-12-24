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

//! The title frame of a page as a drawing of its own, for a host that renders
//! the systems separately (see [`crate::render_systems`], which leaves it out).

use alloc::string::String;

use scoretk_engrave::display::DisplayList;
use scoretk_engrave::layout::PageSpec;

use crate::options::{add_ink, title_frame_len, write_header, Ink};
use crate::{write_item, SvgOptions};

/// The title frame as a standalone drawing, in the units of
/// [`crate::SystemSvg`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleSvg {
    /// Left edge of the ink box in the page.
    pub x: i32,
    /// Top edge of the ink box in the page.
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub svg: String,
}

/// Renders the title frame of a page, cropped to the ink of its texts and at
/// the scale of the page; `None` when the page has no title text with ink.
///
/// The box comes from the embedded Edwin outlines, not from the frame height
/// or the page width. With `<text>` (the default), a viewer that draws with
/// another font may overflow it.
pub fn render_title(list: &DisplayList, spec: &PageSpec, options: &SvgOptions) -> Option<TitleSvg> {
    let items = &list.items[..title_frame_len(list)];
    let mut ink = Ink::EMPTY;
    for item in items {
        add_ink(&mut ink, item, options);
    }
    if ink.right <= ink.left || ink.bottom <= ink.top {
        return None;
    }
    let (width, height) = (ink.right - ink.left, ink.bottom - ink.top);
    let mut svg = String::new();
    write_header(
        &mut svg,
        spec,
        (ink.left, ink.top, width, height),
        "",
        options,
    );
    for item in items {
        write_item(&mut svg, item, options);
    }
    svg.push_str("\n</svg>\n");
    Some(TitleSvg {
        x: ink.left,
        y: ink.top,
        width,
        height,
        svg,
    })
}
