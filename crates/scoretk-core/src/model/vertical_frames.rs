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

//! Vertical (`<VBox>`) and text (`<TBox>`) frames, part of the L5 engraving
//! layer.
//!
//! Every frame of the score is recorded here for engraving, the leading title
//! frame included. The texts read by the other formats stay in
//! `Engraving::credits` and `Engraving::tbox_texts`.

use super::{CreditJustify, RichText};

/// Default height of a `VBox` in spatium units (`box.h`, `Box::BOX_HEIGHT`).
pub const DEFAULT_VBOX_HEIGHT: f64 = 10.0;

/// The kind of a vertical frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerticalFrameKind {
    /// `<VBox>`: its height is stored.
    #[default]
    Vertical,
    /// `<TBox>`: its height follows its text (`boxlayout.cpp:337-362`).
    Text,
}

/// The text of a `TBox`.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameText {
    pub text: RichText,
    /// Horizontal alignment; the frame style aligns left.
    pub justify: CreditJustify,
    /// `<size>` of the text, in points; `None` for the frame style size.
    pub font_size: Option<f64>,
}

/// A vertical or text frame standing between two measures.
#[derive(Clone, Debug, PartialEq)]
pub struct VerticalFrame {
    /// Index of the model measure that follows the frame; equal to the number
    /// of measures for a trailing frame.
    pub measure: usize,
    pub kind: VerticalFrameKind,
    /// `<height>` in spatium units; unused by a text frame.
    pub height: f64,
    /// `<topGap>` in spatium units; `None` for `systemFrameDistance`.
    pub top_gap: Option<f64>,
    /// `<bottomGap>` in spatium units; `None` for `frameSystemDistance`.
    pub bottom_gap: Option<f64>,
    /// `<leftMargin>`, in millimetres.
    pub left_margin: f64,
    /// `<topMargin>`, in millimetres.
    pub top_margin: f64,
    /// `<rightMargin>`, in millimetres.
    pub right_margin: f64,
    /// `<bottomMargin>`, in millimetres.
    pub bottom_margin: f64,
    pub line_break: bool,
    pub page_break: bool,
    pub section_break: bool,
    /// First entry of `Engraving::credits` belonging to this `VBox`.
    pub first_credit: usize,
    /// Number of `Engraving::credits` entries belonging to this `VBox`.
    pub credit_count: usize,
    /// Visible texts of a `TBox`.
    pub texts: Vec<FrameText>,
}

impl Default for VerticalFrame {
    fn default() -> Self {
        Self {
            measure: 0,
            kind: VerticalFrameKind::Vertical,
            height: DEFAULT_VBOX_HEIGHT,
            top_gap: None,
            bottom_gap: None,
            left_margin: 0.0,
            top_margin: 0.0,
            right_margin: 0.0,
            bottom_margin: 0.0,
            line_break: false,
            page_break: false,
            section_break: false,
            first_credit: 0,
            credit_count: 0,
            texts: Vec::new(),
        }
    }
}
