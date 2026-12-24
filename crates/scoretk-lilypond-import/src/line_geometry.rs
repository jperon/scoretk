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

//! Line geometry of `\paper` and `\layout`: `line-width`, `indent`,
//! `ragged-right`, `ragged-last`, and the horizontal page variables they
//! depend on.
//!
//! The rules are those of `scm/lily/define-paper-variables.scm` and
//! `ly/paper-defaults-init.ly` (LilyPond 2.27), completed by measurements of
//! LilyPond's own output where the documentation says nothing: see
//! `docs/agents/lilypond.md`.

use scoretk_core::model::{RaggedLines, Score};

use crate::lexer::{Kind, Token};

/// Default `left-margin` and `right-margin`, in millimetres
/// (`define-paper-variables.scm`).
const DEFAULT_MARGIN_MM: f64 = 15.0;

/// Variables read from one or several `\paper` or `\layout` blocks. Lengths
/// are in millimetres; `None` means "not written".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LineSettings {
    paper_width: Option<f64>,
    left_margin: Option<f64>,
    right_margin: Option<f64>,
    line_width: Option<f64>,
    indent: Option<f64>,
    ragged_right: Option<bool>,
    ragged_last: Option<bool>,
    check_consistency: Option<bool>,
}

impl LineSettings {
    /// Applies `later` over `self`: a variable written again wins.
    pub(crate) fn merge(&mut self, later: Self) {
        self.paper_width = later.paper_width.or(self.paper_width);
        self.left_margin = later.left_margin.or(self.left_margin);
        self.right_margin = later.right_margin.or(self.right_margin);
        self.line_width = later.line_width.or(self.line_width);
        self.indent = later.indent.or(self.indent);
        self.ragged_right = later.ragged_right.or(self.ragged_right);
        self.ragged_last = later.ragged_last.or(self.ragged_last);
        self.check_consistency = later.check_consistency.or(self.check_consistency);
    }
}

/// What the reader ignores in a block, at the position of `(line, column)`.
pub(crate) type Ignored = (u32, u32, String);

/// Reads the `{ … }` block made of `tokens`. Only the assignments at the top
/// level of the block are read (nested `\context` and `\with` are not).
pub(crate) fn read_block(tokens: &[Token]) -> (LineSettings, Vec<Ignored>) {
    let mut settings = LineSettings::default();
    let mut ignored = Vec::new();
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let mut ignore = |message: String| ignored.push((token.line, token.column, message));
        match token.kind {
            Kind::Punct('{') => depth += 1,
            Kind::Punct('}') => depth = depth.saturating_sub(1),
            Kind::Command if token.text == "omit" => {
                ignore("\\omit dans un bloc de sortie ignoré".to_owned());
            }
            Kind::Command if token.text == "remove" => {
                // `Timing_translator` is read elsewhere (polymetry).
                let name = tokens.get(index + 1).map_or("", |next| next.text.as_str());
                if name != "Timing_translator" {
                    ignore(format!("retrait du graveur {name} ignoré"));
                }
            }
            Kind::Word
                if depth == 1 && tokens.get(index + 1).is_some_and(|next| next.is_punct('=')) =>
            {
                let name = token.text.as_str();
                if name == "system-count" {
                    ignore("system-count ignoré".to_owned());
                    continue;
                }
                let value = &tokens[index + 2..];
                let read = match name {
                    "paper-width" => assign(&mut settings.paper_width, positive(value)),
                    "left-margin" => assign(&mut settings.left_margin, not_negative(value)),
                    "right-margin" => assign(&mut settings.right_margin, not_negative(value)),
                    "line-width" => assign(&mut settings.line_width, positive(value)),
                    "indent" => assign(&mut settings.indent, not_negative(value)),
                    "ragged-right" => assign(&mut settings.ragged_right, boolean(value)),
                    "ragged-last" => assign(&mut settings.ragged_last, boolean(value)),
                    "check-consistency" => assign(&mut settings.check_consistency, boolean(value)),
                    _ => true,
                };
                if !read {
                    ignore(format!("valeur de {name} non lue"));
                }
            }
            _ => {}
        }
    }
    (settings, ignored)
}

/// Stores `value` when it was understood, and says whether it was.
fn assign<T>(target: &mut Option<T>, value: Option<T>) -> bool {
    let read = value.is_some();
    if read {
        *target = value;
    }
    read
}

/// A literal boolean, `##t` or `##f`.
fn boolean(value: &[Token]) -> Option<bool> {
    let token = value.first().filter(|token| token.kind == Kind::Scheme)?;
    match token.text.as_str() {
        "#t" | "#true" => Some(true),
        "#f" | "#false" => Some(false),
        _ => None,
    }
}

/// A literal length in millimetres: a number, followed or not by a unit
/// (`ly/paper-defaults-init.ly`: a bare number is in millimetres). Arithmetic
/// and variables are not evaluated.
fn length(value: &[Token]) -> Option<f64> {
    let negative = value.first()?.is_punct('-');
    let value = &value[usize::from(negative)..];
    let first = value.first()?;
    if !matches!(first.kind, Kind::Number | Kind::Scheme) {
        return None;
    }
    let number: f64 = first.text.parse().ok().filter(|n: &f64| n.is_finite())?;
    let unit = value.get(1).filter(|token| token.kind == Kind::Command);
    let (factor, used) = match unit.map(|token| token.text.as_str()) {
        Some("mm") => (1.0, 2),
        Some("cm") => (10.0, 2),
        Some("in") => (25.4, 2),
        Some("pt") => (25.4 / 72.27, 2),
        Some("bp") => (25.4 / 72.0, 2),
        _ => (1.0, 1),
    };
    let operator = value
        .get(used)
        .is_some_and(|next| matches!(next.kind, Kind::Punct('+' | '-' | '*' | '/')));
    if operator {
        return None;
    }
    let millimetres = number * factor;
    Some(if negative { -millimetres } else { millimetres })
}

fn positive(value: &[Token]) -> Option<f64> {
    length(value).filter(|millimetres| *millimetres > 0.0)
}

fn not_negative(value: &[Token]) -> Option<f64> {
    length(value).filter(|millimetres| *millimetres >= 0.0)
}

/// Writes the line geometry into the style. `paper` holds the `\paper`
/// blocks, `layout` the `\layout` blocks that apply to the engraved score,
/// which win over `\paper`. The spatium must already be set.
pub(crate) fn apply(score: &mut Score, paper: LineSettings, layout: LineSettings) {
    let style = &mut score.engraving.style;
    let mut all = paper;
    all.merge(layout);

    // Always present for a LilyPond source, even when nothing is written:
    // LilyPond's own default differs from MuseScore's.
    style.ragged_lines = Some(RaggedLines {
        right: all.ragged_right,
        last: all.ragged_last,
    });

    if let Some(indent) = all.indent {
        if style.spatium_mm > 0.0 {
            style.first_system_indentation_sp = indent / style.spatium_mm;
            style.enable_indentation_on_first_system = true;
        }
    }

    if let Some(width) = paper.paper_width {
        style.page_width_in = width / 25.4;
    }
    let horizontal = [
        paper.paper_width,
        paper.left_margin,
        paper.right_margin,
        all.line_width,
    ];
    if horizontal.iter().all(Option::is_none) {
        return;
    }
    let page = paper.paper_width.unwrap_or(style.page_width_in * 25.4);
    let (left, right, width) = resolve_paper(page, paper);
    // A `line-width` of `\layout` changes the lines, not the margins.
    let width = layout.line_width.unwrap_or(width);
    if width <= 0.0 {
        return;
    }
    style.page_odd_left_margin_in = left / 25.4;
    style.page_even_left_margin_in = left / 25.4;
    style.page_odd_right_margin_in = right / 25.4;
    style.page_even_right_margin_in = right / 25.4;
    style.page_printable_width_in = width / 25.4;
}

/// `(left-margin, right-margin, line-width)` of the `\paper` block on a page
/// `page` millimetres wide (`define-paper-variables.scm`).
fn resolve_paper(page: f64, paper: LineSettings) -> (f64, f64, f64) {
    let defaults = (
        DEFAULT_MARGIN_MM,
        DEFAULT_MARGIN_MM,
        page - 2.0 * DEFAULT_MARGIN_MM,
    );
    let (left, right) = (paper.left_margin, paper.right_margin);
    let Some(width) = paper.line_width else {
        let left = left.unwrap_or(DEFAULT_MARGIN_MM);
        let right = right.unwrap_or(DEFAULT_MARGIN_MM);
        return (left, right, page - left - right);
    };
    let (left, right) = match (left, right) {
        (None, None) => ((page - width) / 2.0, (page - width) / 2.0),
        (Some(left), None) => (left, page - width - left),
        (None, Some(right)) => (page - width - right, right),
        (Some(left), Some(right)) => {
            let consistent = (left + width + right - page).abs() < 0.01;
            if !consistent && paper.check_consistency != Some(false) {
                return defaults;
            }
            (left, right)
        }
    };
    // LilyPond replaces margins that push the lines off the page.
    if (left < 0.0 || right < 0.0) && paper.check_consistency != Some(false) {
        return defaults;
    }
    (left, right, width)
}
