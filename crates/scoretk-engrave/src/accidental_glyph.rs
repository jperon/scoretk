// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/tlayout.cpp` (`TLayout::layoutAccidental`)
// et de `engraving/dom/accidental.h` (`AccidentalBracket`) de MuseScore Studio
// 4.7.4, Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust)
// en 2026.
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

//! Layout of one accidental as one, two or three SMuFL glyphs: its main sign
//! and, when requested, a left and a right parenthesis or square bracket
//! (`TLayout::layoutAccidental`, `rendering/score/tlayout.cpp:521-618`).

use alloc::vec::Vec;

use scoretk_core::model::Accidental as ModelAccidental;
use scoretk_smufl::{glyph, units_to_fixed};

use crate::accidentals::{glyph_box, glyph_shape, Rect};
use crate::style::SP;

/// `AccidentalBracket` (`engraving/dom/accidental.h:218-223`), reduced to the
/// two kinds this engraver can draw. `BRACE` is deprecated upstream and the
/// model does not represent it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccidentalBracket {
    #[default]
    None,
    Parenthesis,
    Bracket,
}

impl AccidentalBracket {
    /// The pivot model stores two booleans where MuseScore has one enum. When
    /// both are set, follow the MusicXML export's precedence: brackets win
    /// (`musicxml-export/src/exportmusicxml.rs:3653-3664`).
    pub(crate) fn of(accidental: &ModelAccidental) -> Self {
        if accidental.bracket {
            Self::Bracket
        } else if accidental.parentheses {
            Self::Parenthesis
        } else {
            Self::None
        }
    }

    fn glyphs(self) -> Option<(&'static str, &'static str)> {
        // `TLayout::layoutAccidental`, `tlayout.cpp:553-559`.
        match self {
            Self::None => None,
            Self::Parenthesis => Some(("accidentalParensLeft", "accidentalParensRight")),
            Self::Bracket => Some(("accidentalBracketLeft", "accidentalBracketRight")),
        }
    }
}

/// One placed glyph of an accidental, relative to the accidental's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlacedGlyph {
    pub name: &'static str,
    pub x: i32,
}

/// The glyphs and the collision shape of one accidental, at magnitude 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub glyphs: Vec<PlacedGlyph>,
    pub shape: Vec<Rect>,
    pub bbox: Rect,
}

fn union(rects: &[Rect]) -> Rect {
    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
    for rect in rects {
        left = left.min(rect.left);
        top = top.min(rect.top);
        right = right.max(rect.right);
        bottom = bottom.max(rect.bottom);
    }
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

/// `EngravingItem::symAdvance` (`dom/engravingitem.cpp:1797-1800`): the
/// glyph's advance, not its bounding-box width.
fn advance(name: &str) -> i32 {
    glyph(name).map_or(SP, |g| units_to_fixed(g.advance))
}

/// `TLayout::layoutAccidental` (`rendering/score/tlayout.cpp:521-618`).
/// `padding` is `bracketedAccidentalPadding` in fixed staff spaces.
///
/// The single-glyph parenthesized variants (`accidentalFlatParens`, …,
/// `tlayout.cpp:537-550`) are ligature glyphs in Leland, absent from the
/// standalone CFF glyph table of this subset, so the multi-glyph branch is
/// taken, exactly as MuseScore itself does when the font does not provide the
/// combined glyph.
pub(crate) fn layout(main: &'static str, bracket: AccidentalBracket, padding: i32) -> Layout {
    let mut glyphs = Vec::new();
    let mut shape = Vec::new();
    if let Some((left, right)) = bracket.glyphs() {
        // `tlayout.cpp:579-615`: left bracket at 0, main after its advance plus
        // the style margin, right bracket after the main advance plus another
        // margin. The main glyph contributes its cut-out shape; the brackets
        // contribute their plain bounding boxes (`tlayout.cpp:585, 604`).
        let left_x = 0;
        glyphs.push(PlacedGlyph {
            name: left,
            x: left_x,
        });
        shape.push(glyph_box(left).moved(left_x, 0));

        let main_x = advance(left) + padding;
        glyphs.push(PlacedGlyph {
            name: main,
            x: main_x,
        });
        shape.extend(
            glyph_shape(main)
                .into_iter()
                .map(|rect| rect.moved(main_x, 0)),
        );

        let right_x = main_x + advance(main) + padding;
        glyphs.push(PlacedGlyph {
            name: right,
            x: right_x,
        });
        shape.push(glyph_box(right).moved(right_x, 0));
    } else {
        glyphs.push(PlacedGlyph { name: main, x: 0 });
        shape = glyph_shape(main);
    }
    let bbox = union(&shape);
    Layout {
        glyphs,
        shape,
        bbox,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accidentals::{glyph_box, glyph_shape};

    #[test]
    fn a_plain_accidental_keeps_the_same_shape_and_bbox_as_before() {
        for name in [
            "accidentalFlat",
            "accidentalNatural",
            "accidentalSharp",
            "accidentalDoubleFlat",
            "accidentalDoubleSharp",
            "accidentalNaturalFlat",
            "accidentalNaturalSharp",
            "accidentalTripleFlat",
            "accidentalTripleSharp",
        ] {
            let layout = layout(name, AccidentalBracket::None, 179);
            assert_eq!(layout.shape, glyph_shape(name), "{name}");
            assert_eq!(layout.bbox, glyph_box(name), "{name}");
            assert_eq!(layout.glyphs, [PlacedGlyph { name, x: 0 }], "{name}");
        }
    }

    #[test]
    fn brackets_follow_the_tlayout_advances_and_padding() {
        let padding = 179;
        let layout = layout("accidentalFlat", AccidentalBracket::Parenthesis, padding);
        let left = layout.glyphs[0];
        let main = layout.glyphs[1];
        let right = layout.glyphs[2];
        assert_eq!(left.name, "accidentalParensLeft");
        assert_eq!(main.name, "accidentalFlat");
        assert_eq!(right.name, "accidentalParensRight");
        assert_eq!(left.x, 0);
        assert_eq!(main.x, advance("accidentalParensLeft") + padding);
        assert_eq!(right.x, main.x + advance("accidentalFlat") + padding);
    }
}
