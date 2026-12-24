// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the SVG header/footer option at the facade.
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

//! Default SVG output is byte-identical when the header/footer option is
//! absent or false; the option adds the page texts on page 4 of `moonlight`.

#![cfg(feature = "engrave")]

use scoretk::{read, write_svg, write_svg_with_options, EngraveOptions, Format};

#[test]
fn header_footer_option_absent_keeps_the_svg_byte_identical() {
    let moonlight = read(
        include_bytes!("../../../tests/corpus/v3/moonlight.mscx"),
        Format::Mscx,
    )
    .expect("read moonlight");
    for page in [0usize, 3] {
        let absent = write_svg(&moonlight, &Default::default(), page).expect("default svg");
        let default_options = write_svg_with_options(&moonlight, &EngraveOptions::default(), page)
            .expect("default options svg");
        let explicit_false = write_svg_with_options(
            &moonlight,
            &EngraveOptions {
                header_footer: false,
                ..EngraveOptions::default()
            },
            page,
        )
        .expect("explicit false svg");
        assert_eq!(absent, default_options);
        assert_eq!(absent, explicit_false);
    }
}

#[test]
fn header_footer_option_adds_the_page_number_to_moonlight_page_four() {
    let moonlight = read(
        include_bytes!("../../../tests/corpus/v3/moonlight.mscx"),
        Format::Mscx,
    )
    .expect("read moonlight");
    let plain = write_svg(&moonlight, &Default::default(), 3).expect("plain svg");
    let with_header_footer = write_svg_with_options(
        &moonlight,
        &EngraveOptions {
            header_footer: true,
            ..EngraveOptions::default()
        },
        3,
    )
    .expect("header/footer svg");
    assert_ne!(plain, with_header_footer);
    let text = String::from_utf8(with_header_footer).expect("UTF-8");
    assert!(text.contains('>'), "SVG has text");
    // The footer "4" is a single Edwin text glyph near the bottom of the page.
    assert!(
        text.contains("font-family=\"Edwin\"") && text.contains(">4</text>"),
        "page 4 number drawn"
    );
}
