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

use scoretk_smufl::text_glyph;

#[test]
fn common_latin_glyphs_exist() {
    let cps = [
        0x00C0u16, 0x00E0, 0x00D6, 0x00F6, 0x0152, 0x0153, 0x00C6, 0x00E6, 0x0160, 0x0161, 0x017D,
        0x017E, 0xAB, 0xBB, 0xFB01, 0xFB02,
    ];
    for cp in cps {
        let g = text_glyph(cp, false).expect("glyphe roman absent");
        assert!(g.edges.1 > 0, "U+{:04X} sans arêtes (roman)", cp);
        let g = text_glyph(cp, true).expect("glyphe gras absent");
        assert!(g.edges.1 > 0, "U+{:04X} sans arêtes (gras)", cp);
    }
}
