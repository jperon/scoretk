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

//! Title frame of an engraved score, apart from its systems.

use crate::{Engraver, SvgOptions, TitleSvg};

/// The title frame of the first page as an SVG cropped to its ink, companion of
/// [`crate::engrave_page_system_svgs`]; `None` without a title.
pub fn engrave_title_svg(engraver: &Engraver, render: &SvgOptions) -> Option<TitleSvg> {
    scoretk_render_svg::render_title(&engraver.page(0), engraver.spec(), render)
}
