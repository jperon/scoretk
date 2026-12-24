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

//! Sizes, weight and frame height of the title texts of a LilyPond source
//! (`ly/titling-init.ly`), where the source does not fix a size itself.

use scoretk_core::model::{CreditStyle, RichText, Score, TextFormat};
use scoretk_lilypond_common::titling::{header_style, header_text_size_pt};

use crate::ast::HeaderAst;

/// `\\override #'(baseline-skip . 3.5)` of `bookTitleMarkup`.
const BASELINE_SKIP_SP: f64 = 3.5;
/// Cap height of the text font, in em: the engraver puts the baseline of a
/// line that far below the top of its box.
const CAP_HEIGHT_EM: f64 = 0.7;
/// Font-size step of an unshifted text in staff spaces.
const TEXT_SIZE_SP: f64 = 2.2;

/// Applies the LilyPond sizes to the credits built from `\\header`; `fields`
/// names the field of each credit, in order. A size set by the source (the
/// private `scoretk…FontSize` fields or `\\fontsize`) leaves the whole frame as
/// it was, and a source without a title text keeps the model's styles.
pub(crate) fn apply(score: &mut Score, header: &HeaderAst, fields: &[&str]) {
    let fixed = [
        "scoretkTitleFontSize",
        "scoretkComposerFontSize",
        "scoretkLyricistFontSize",
    ]
    .iter()
    .any(|name| header.get(name).is_some())
        || !header.font_sizes.is_empty();
    if fixed || fields.is_empty() {
        return;
    }
    let spatium_mm = score.engraving.style.spatium_mm;
    let size = |field: &str| header_text_size_pt(header_style(field).0, spatium_mm);
    let style = &mut score.engraving.style;
    style.title_font_size = size("title");
    style.subtitle_font_size = size("subtitle");
    style.composer_font_size = size("composer");
    style.lyricist_font_size = size("poet");
    style.credit_bold_runs = true;

    // Rows of the frame: one per top-aligned text, then the composer and poet
    // line, one baseline skip below the last of them.
    let mut rows = 0_u32;
    let mut first_em = 0.0;
    let mut top_em = 0.0;
    let mut bottom_em = 0.0_f64;
    for (credit, field) in score.engraving.credits.iter_mut().zip(fields) {
        let (step, bold) = header_style(field);
        let points = header_text_size_pt(step, spatium_mm);
        credit.font_size = Some(points);
        if bold {
            let format = TextFormat {
                bold: true,
                ..TextFormat::default()
            };
            credit.text = RichText::from_markup_with(credit.text.plain(), &format);
        }
        let em = TEXT_SIZE_SP * points / header_text_size_pt(0, spatium_mm);
        if matches!(credit.style, CreditStyle::Composer | CreditStyle::Lyricist) {
            bottom_em = bottom_em.max(em);
        } else {
            if rows == 0 {
                first_em = em;
            }
            top_em = em;
            rows += 1;
        }
    }
    let height = match (rows, bottom_em > 0.0) {
        (0, _) => bottom_em,
        (_, true) => {
            CAP_HEIGHT_EM * first_em
                + BASELINE_SKIP_SP * f64::from(rows)
                + (1.0 - CAP_HEIGHT_EM) * bottom_em
        }
        (_, false) => {
            CAP_HEIGHT_EM * first_em
                + BASELINE_SKIP_SP * f64::from(rows - 1)
                + (1.0 - CAP_HEIGHT_EM) * top_em
        }
    };
    if height > 0.0 {
        for credit in &mut score.engraving.credits {
            credit.vbox_height = height;
        }
    }
}
