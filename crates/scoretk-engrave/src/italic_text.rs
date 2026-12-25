// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/style/styledef.cpp` of MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified (rewritten
// in Rust) in 2026.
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

//! Which face a free text of a segment is drawn with.

use scoretk_core::model::{Annotation, RichText};

/// Whether a staff, system or expression text is drawn in italic by default.
///
/// `staffTextFontStyle` and `systemTextFontStyle` are normal
/// (`styledef.cpp:1314`, `:1294`), `expressionFontStyle` is italic (`:1132`).
/// For texts read from MuseScore, `style_italic` is the style face after the
/// `<italic>` property (before markup); the fragments carry their own
/// `<i>`/`</i>` state (`rich_text::split_lines`). A `<StaffText>` given the
/// expression style keeps its element kind in the model; `style_italic` and
/// its fragment tags decide its face. Mixed rich text is decided per fragment.
pub(crate) fn drawn_italic(annotation: &Annotation) -> bool {
    match annotation {
        Annotation::Expression(text) => text.style_italic.unwrap_or(true),
        Annotation::StaffText(text) => text.style_italic.unwrap_or_else(|| all_italic(&text.text)),
        Annotation::SystemText(text) => all_italic(&text.text),
        _ => false,
    }
}

/// Whether a rich text has visible fragments and all of them are italic.
pub(crate) fn all_italic(text: &RichText) -> bool {
    let mut visible = text
        .fragments()
        .iter()
        .filter(|fragment| !fragment.text.trim().is_empty())
        .peekable();
    visible.peek().is_some() && visible.all(|fragment| fragment.format.italic)
}
