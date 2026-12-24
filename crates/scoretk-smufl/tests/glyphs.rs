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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

#![cfg(test)]

use scoretk_smufl::{text_advance, text_glyph, text_width, TEXT_EDGES};

#[test]
fn common_latin_glyphs_exist() {
    let cps = [
        0x00C0u16, 0x00E0, 0x00D6, 0x00F6, 0x0152, 0x0153, 0x00C6, 0x00E6, 0x0160, 0x0161, 0x017D,
        0x017E, 0xAB, 0xBB, 0xFB01, 0xFB02,
    ];
    for cp in cps {
        let g = text_glyph(cp, false, false).expect("glyphe roman absent");
        assert!(g.edges.1 > 0, "U+{:04X} sans arêtes (roman)", cp);
        let g = text_glyph(cp, true, false).expect("glyphe gras absent");
        assert!(g.edges.1 > 0, "U+{:04X} sans arêtes (gras)", cp);
    }
}

/// `hmtx` advances of `Edwin-Italic.otf` and `Edwin-BdIta.otf` (MuseScore
/// 4.7.4, `fonts/edwin/`), read from the fonts themselves.
#[test]
fn italic_advances_are_those_of_the_italic_fonts() {
    for (character, italic, bold_italic) in [
        (b'A', 704, 741),
        (b'a', 574, 667),
        (b'f', 333, 389),
        (b'c', 444, 537),
        (b'r', 444, 519),
        (b'3', 556, 574),
    ] {
        let code = u16::from(character);
        let advance = |bold| text_glyph(code, bold, true).unwrap().advance;
        assert_eq!(advance(false), italic, "{}", char::from(character));
        assert_eq!(advance(true), bold_italic, "{}", char::from(character));
    }
    assert_eq!(text_advance(u16::from(b' '), 1000, false, true), 278);
    assert_eq!(text_advance(u16::from(b' '), 1000, true, true), 287);
    assert_ne!(
        text_width("cresc.", 4096, false, true),
        text_width("cresc.", 4096, false, false)
    );
}

#[test]
fn italic_outlines_differ_from_upright_ones() {
    let outline = |italic| {
        let glyph = text_glyph(u16::from(b'a'), false, italic).unwrap();
        let start = usize::from(glyph.edges.0);
        &TEXT_EDGES[start..start + usize::from(glyph.edges.1)]
    };
    assert_ne!(outline(false), outline(true));
}
