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

//! Expression texts are drawn in italic, staff texts upright
//! (`expressionFontStyle` `styledef.cpp:1132`, `staffTextFontStyle` `:1316`).

#![cfg(feature = "engrave")]

use scoretk::{read, write, Format, Options};

#[test]
fn expression_text_is_drawn_in_italic_and_staff_text_upright() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/corpus/v4/expression-1.mscx"
    );
    let source = std::fs::read_to_string(path).unwrap();
    let svg = |xml: &str| {
        let score = read(xml.as_bytes(), Format::Mscx).unwrap();
        String::from_utf8(write(&score, Format::Svg, &Options::default()).unwrap()).unwrap()
    };
    let count = |svg: &str| {
        let texts = svg.matches("<text class=\"StaffText\"").count();
        (texts, svg.matches("font-style=\"italic\"").count())
    };
    let (texts, italic) = count(&svg(&source));
    assert!(texts > 0 && italic > 0, "{italic} italic glyphs of {texts}");

    let plain = source
        .replace("<style>expression</style>", "")
        .replace("<i>", "")
        .replace("</i>", "");
    let (texts, italic) = count(&svg(&plain));
    assert!(texts > 0);
    assert_eq!(italic, 0);
}
