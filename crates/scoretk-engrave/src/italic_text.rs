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

/// Whether a staff, system or expression text is drawn in italic.
///
/// `staffTextFontStyle` and `systemTextFontStyle` are normal
/// (`styledef.cpp:1316`, `:1294`), `expressionFontStyle` is italic (`:1132`).
/// A `<StaffText>` given the expression style keeps its element kind in the
/// model; only the italic flag of its fragments says so. Mixed rich text is
/// drawn with the face of its element style.
pub(crate) fn drawn_italic(annotation: &Annotation) -> bool {
    let (expression, text) = match annotation {
        Annotation::Expression(text) => (true, &text.text),
        Annotation::StaffText(text) => (false, &text.text),
        Annotation::SystemText(text) => (false, &text.text),
        _ => return false,
    };
    expression || all_italic(text)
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
