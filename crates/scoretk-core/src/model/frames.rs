// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/box.{h,cpp}` de
// MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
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

//! Horizontal frames (`<HBox>`), part of the L5 engraving layer.
//!
//! A frame is not a measure: it only records where it stands in the measure
//! list, so that MusicXML and MIDI exports are unaffected.

/// Default width of an `HBox`, in spatium units (`HBox::propertyDefault`,
/// `box.cpp:593-603`).
pub const DEFAULT_HBOX_WIDTH: f64 = 5.0;

/// A horizontal frame standing between two measures.
#[derive(Clone, Debug, PartialEq)]
pub struct HorizontalFrame {
    /// Index of the model measure that follows the frame; equal to the number
    /// of measures for a trailing frame.
    pub measure: usize,
    /// `<width>` in spatium units (`Box::boxWidth`).
    pub width: f64,
    /// `<topGap>`: the left gap of a horizontal frame (`box.cpp:71-74`).
    pub top_gap: f64,
    /// `<bottomGap>`: the right gap of a horizontal frame.
    pub bottom_gap: f64,
    /// `<createSystemHeader>`: clef and key are drawn again after a frame
    /// standing inside a system (`box.h`, `m_createSystemHeader`).
    pub create_system_header: bool,
    /// The frame carries a `<LayoutBreak>` line.
    pub line_break: bool,
    /// The frame carries a `<LayoutBreak>` page.
    pub page_break: bool,
    /// The frame carries a `<LayoutBreak>` section. The model also records it
    /// as `section_break_before` on the following measure.
    pub section_break: bool,
    /// The frame directly follows a vertical or text frame, which ended the
    /// system: it does not stand in the system of the previous measure
    /// (`collectSystem` ends a system on a `VBox`,
    /// `systemlayout.cpp:199-204, 308`).
    pub after_vertical_frame: bool,
}

impl Default for HorizontalFrame {
    fn default() -> Self {
        Self {
            measure: 0,
            width: DEFAULT_HBOX_WIDTH,
            top_gap: 0.0,
            bottom_gap: 0.0,
            create_system_header: true,
            line_break: false,
            page_break: false,
            section_break: false,
            after_vertical_frame: false,
        }
    }
}

impl HorizontalFrame {
    /// Space taken in the system, in spatium units. // Port of
    /// `HBox::computeMinWidth` (`box.cpp:71-74`).
    pub fn total_width(&self) -> f64 {
        self.width + self.top_gap + self.bottom_gap
    }

    /// Whether a system ends with this frame.
    pub fn ends_system(&self) -> bool {
        self.line_break || self.page_break || self.section_break
    }
}
