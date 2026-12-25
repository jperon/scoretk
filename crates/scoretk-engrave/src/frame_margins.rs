// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/textlayout.cpp`
// (`TextLayout::layoutBaseTextBase1`) et `engraving/rendering/score/boxlayout.cpp`
// de MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! The four margins of a `VBox` holding frame texts, in millimetres.
//!
//! `Box::leftMargin()`… are read from `<leftMargin>`, `<rightMargin>`,
//! `<topMargin>` and `<bottomMargin>` (`dom/box.cpp:260-264`,
//! `rw/read400/tread.cpp`) and stored on [`VerticalFrame`]. Only the print
//! title frame uses them: `TextLayout::layoutBaseTextBase1`
//! (`textlayout.cpp:88-97,111-119`) places each `Text` child inside the frame's
//! margins, while `textHorizontalLayout` (`textlayout.cpp:181-188`) subtracts
//! the horizontal margins from the usable width. The screen and host-size
//! geometries keep their historical title layout.

/// Millimetre margins of the leading title `VBox`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameMargins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}
