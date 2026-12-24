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

//! Title texts of a `.ly` source take the sizes of `ly/titling-init.ly`.

use scoretk_core::model::StyleSettings;
use scoretk_lilypond_import::read_lilypond;

const SOURCE: &str =
    "\\header { title = \"Title\" subtitle = \"Sub\" composer = \"Composer\" }\n{ c'1 }\n";

#[test]
fn title_texts_follow_titling_init() {
    let score = read_lilypond(SOURCE).expect("source read");
    let style = &score.engraving.style;
    // 2.2 staff spaces, in points, then `magstep`.
    let base = 2.2 * style.spatium_mm * 72.0 / 25.4;
    let sizes: Vec<f64> = score
        .engraving
        .credits
        .iter()
        .map(|credit| credit.font_size.expect("size set") / base)
        .collect();
    let steps = [4.0, 1.0, 0.0];
    for (size, step) in sizes.iter().zip(steps) {
        assert!(
            (size - f64::powf(2.0, step / 6.0)).abs() < 1e-9,
            "{sizes:?}"
        );
    }
    assert!((style.title_font_size - sizes[0] * base).abs() < 1e-9);
    let bold: Vec<bool> = score
        .engraving
        .credits
        .iter()
        .map(|credit| credit.text.fragments().iter().all(|f| f.format.bold))
        .collect();
    assert_eq!(bold, [true, true, false]);
    // Title cap height, two baseline skips, composer descent.
    let height = score.engraving.credits[0].vbox_height;
    assert!((height - 10.1).abs() < 0.1, "{height}");
}

#[test]
fn a_size_fixed_by_the_source_leaves_the_frame_alone() {
    let source = "\\header { title = \"Title\" scoretkTitleFontSize = \"24\" }\n{ c'1 }\n";
    let score = read_lilypond(source).expect("source read");
    let credit = &score.engraving.credits[0];
    assert_eq!(credit.font_size, None);
    assert_eq!(credit.vbox_height, 10.0);
    assert_eq!(score.engraving.style.title_font_size, 24.0);
    assert!(!score.engraving.style.credit_bold_runs);
}

#[test]
fn a_source_without_title_texts_keeps_the_default_styles() {
    let score = read_lilypond("{ c'1 }\n").expect("source read");
    let style = &score.engraving.style;
    assert!(!style.credit_bold_runs);
    assert_eq!(
        style.title_font_size,
        StyleSettings::default().title_font_size
    );
}
