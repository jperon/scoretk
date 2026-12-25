// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Données de `fonts/leland/` de MuseScore Studio 4.7.4, Copyright (C)
// MuseScore BVBA and Klaus Rettinghaus, sous SIL Open Font License 1.1, et
// des glyphes de tête de note de `fonts/bravura/` (même étiquette),
// Copyright © 2015 Steinberg Media Technologies GmbH, sous SIL Open Font
// License 1.1, converties en Rust (fichier généré) en 2026.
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

//! Sous-ensemble SMuFL Leland (et glyphes de tête et de respiration de repli Bravura) pour la
//! gravure sur appareils contraints.
//!
//! `no_std`, sans dépendance : le tableau [`glyphs`] est généré par
//! `scripts/gen-smufl-subset.py` à partir des polices livrées par MuseScore
//! 4.7.4 et n'est jamais édité à la main. Les coordonnées sont des font units
//! (em = 1000, une portée = [`SPATIUM_UNITS`] unités) ; les valeurs de
//! [`DEFAULTS`] sont en fixed point 1/1024 de portée.
//!
//! Un contour est une suite de [`Edge`] : [`Edge::Move`] est absolu, les
//! autres sont relatifs au point courant. Aucune allocation n'est nécessaire
//! pour parcourir une police.

#![no_std]

pub mod glyphs;
pub mod text;

pub use glyphs::{
    Anchor, Default, Edge, Glyph, ANCHORS, ANCHOR_NAMES, DEFAULTS, EDGES, GLYPHS, SPATIUM_UNITS,
    UPEM,
};
pub use text::{TextGlyph, EDWIN_BOLD, EDWIN_BOLD_ITALIC, EDWIN_ITALIC, EDWIN_ROMAN, TEXT_EDGES};

/// Cherche un glyphe par son nom SMuFL (table triée par nom).
pub fn glyph(name: &str) -> Option<&'static Glyph> {
    GLYPHS
        .binary_search_by(|glyph| glyph.name.cmp(name))
        .ok()
        .map(|index| &GLYPHS[index])
}

/// Index d'un glyphe dans [`GLYPHS`], pour les listes d'affichage.
pub fn glyph_index(name: &str) -> Option<u16> {
    GLYPHS
        .binary_search_by(|glyph| glyph.name.cmp(name))
        .ok()
        .and_then(|index| u16::try_from(index).ok())
}

/// Préfixe des glyphes de `Leland Text` dans [`GLYPHS`].
pub const TEXT_SYMBOL_PREFIX: &str = "text.";

/// Cherche un symbole musical de texte (`Leland Text`, `musicalTextFont`)
/// par son nom SMuFL. MuseScore dessine un `<sym>` inséré dans un texte avec
/// cette variante de la police, plus petite que la notation à même taille de
/// point (`TextFragment::font`, `dom/textbase.cpp:900-902`).
pub fn text_symbol(name: &str) -> Option<&'static Glyph> {
    text_symbol_index(name).and_then(|index| GLYPHS.get(usize::from(index)))
}

/// Index d'un symbole musical de texte dans [`GLYPHS`].
///
/// La table est triée par nom complet ; le préfixe [`TEXT_SYMBOL_PREFIX`]
/// n'est pas un nom SMuFL, donc une recherche linéaire limitée aux variantes
/// texte est suffisante (quelques dizaines d'entrées) et évite une allocation.
pub fn text_symbol_index(name: &str) -> Option<u16> {
    GLYPHS
        .iter()
        .position(|glyph| glyph.name.strip_prefix(TEXT_SYMBOL_PREFIX) == Some(name))
        .and_then(|index| u16::try_from(index).ok())
}

/// Table and space advance of the Edwin face for a bold/italic style
/// (`Edwin-Roman`, `-Bold`, `-Italic`, `-BdIta`).
fn face(bold: bool, italic: bool) -> (&'static [TextGlyph], i32) {
    match (bold, italic) {
        (false, false) => (&EDWIN_ROMAN, text::EDWIN_ROMAN_SPACE),
        (true, false) => (&EDWIN_BOLD, text::EDWIN_BOLD_SPACE),
        (false, true) => (&EDWIN_ITALIC, text::EDWIN_ITALIC_SPACE),
        (true, true) => (&EDWIN_BOLD_ITALIC, text::EDWIN_BOLD_ITALIC_SPACE),
    }
}

/// Cherche un glyphe de texte Edwin par codepoint Unicode, dans la face
/// (gras, italique) demandée : métriques et contours de cette face.
pub fn text_glyph(codepoint: u16, bold: bool, italic: bool) -> Option<&'static TextGlyph> {
    let (table, _) = face(bold, italic);
    table
        .binary_search_by_key(&codepoint, |glyph| glyph.codepoint)
        .ok()
        .map(|index| &table[index])
}

/// Avance d'un texte Edwin en 1/1024 de portée, pour un em de `em_fixed`
/// unités (une portée = 1024, un em = 4 portées = 1000 font units).
pub fn text_advance(codepoint: u16, em_fixed: i32, bold: bool, italic: bool) -> i32 {
    // The generated subset omits the outline-less space glyph (the generic
    // fallback would be half an em): its `hmtx` advance is generated apart.
    if codepoint == u16::from(b' ') {
        return face(bold, italic).1 * em_fixed / i32::from(UPEM);
    }
    text_glyph(codepoint, bold, italic).map_or(em_fixed / 2, |glyph| {
        i32::from(glyph.advance) * em_fixed / i32::from(UPEM)
    })
}

/// Largeur d'un texte Edwin en 1/1024 de portée.
pub fn text_width(text: &str, em_fixed: i32, bold: bool, italic: bool) -> i32 {
    text.chars()
        .filter_map(|character| u16::try_from(character).ok())
        .map(|codepoint| text_advance(codepoint, em_fixed, bold, italic))
        .sum()
}

/// Cherche un glyphe de notation par son codepoint Unicode privé SMuFL.
///
/// Les variantes texte (`text.` dans [`GLYPHS`]) partagent le codepoint de
/// leur glyphe de notation : elles sont ignorées ici.
pub fn glyph_by_codepoint(codepoint: u16) -> Option<&'static Glyph> {
    GLYPHS
        .iter()
        .find(|glyph| !glyph.name.starts_with("text.") && glyph.codepoint == codepoint)
}

/// Ancre SMuFL d'un glyphe, en font units relatifs à l'origine du glyphe.
pub fn anchor(glyph: &Glyph, name: &str) -> Option<(i16, i16)> {
    let name_index = ANCHOR_NAMES
        .iter()
        .position(|candidate| *candidate == name)?;
    let start = usize::from(glyph.anchors.0);
    let end = start + usize::from(glyph.anchors.1);
    ANCHORS[start..end]
        .iter()
        .find(|anchor| usize::from(anchor.name) == name_index)
        .map(|anchor| (anchor.x, anchor.y))
}

/// Valeur d'un `engravingDefaults` SMuFL, en fixed point 1/1024 de portée.
pub fn default(name: &str) -> Option<i16> {
    DEFAULTS
        .iter()
        .find(|value| value.name == name)
        .map(|value| value.value)
}

/// Convertit des font units en 1/1024 de portée (arrondi au plus proche).
pub const fn units_to_fixed(units: i16) -> i32 {
    (units as i32 * 1024 + SPATIUM_UNITS as i32 / 2) / SPATIUM_UNITS as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_glyphs_are_present() {
        for name in [
            "noteheadBlack",
            "noteheadHalf",
            "noteheadWhole",
            "noteheadDoubleWhole",
            "gClef",
            "fClef",
            "cClef",
            "accidentalSharp",
            "accidentalFlat",
            "accidentalNatural",
            "restQuarter",
            "restWhole",
            "flag8thUp",
            "augmentationDot",
            "timeSig0",
        ] {
            assert!(glyph(name).is_some(), "glyph absent : {name}");
        }
    }

    #[test]
    fn edwin_o_has_its_first_contour_arc() {
        // The CFF generator used to skip `contour[0]`, replacing the first
        // arc by a straight chord: Edwin's lowercase `o` appeared slashed
        // in titles ("Recreati n"). The first quadratic must end near the
        // top-left on-curve point, not across the whole glyph.
        let glyph = text_glyph(u32::from(b'o') as u16, false, false).unwrap();
        let start = usize::from(glyph.edges.0);
        let end = start + usize::from(glyph.edges.1);
        let mut y = 0i32;
        let mut first_quad = None;
        for edge in &TEXT_EDGES[start..end] {
            match *edge {
                Edge::Move(_, my) => y = i32::from(my),
                Edge::Line(_, dy) => y += i32::from(dy),
                Edge::Quad(_, _, _, ey) => {
                    y += i32::from(ey);
                    if first_quad.is_none() {
                        first_quad = Some(y);
                    }
                }
            }
        }
        let top = 481; // on-curve top of Edwin's `o`
        assert!(first_quad.is_some_and(|end| (end - top).abs() < 300));
    }

    #[test]
    fn outlines_are_well_formed() {
        for g in &GLYPHS {
            let start = usize::from(g.edges.0);
            let end = start + usize::from(g.edges.1);
            assert!(end <= EDGES.len(), "{} : arêtes hors limites", g.name);
            let mut x = 0i32;
            let mut y = 0i32;
            let mut has_move = false;
            for edge in &EDGES[start..end] {
                match *edge {
                    Edge::Move(mx, my) => {
                        has_move = true;
                        x = i32::from(mx);
                        y = i32::from(my);
                    }
                    Edge::Line(dx, dy) => {
                        assert!(has_move, "{} : ligne sans Move", g.name);
                        x += i32::from(dx);
                        y += i32::from(dy);
                    }
                    Edge::Quad(qx, qy, ex, ey) => {
                        assert!(has_move, "{} : courbe sans Move", g.name);
                        assert!(x + i32::from(qx) < 1 << 16, "{} : qx déborde", g.name);
                        assert!(y + i32::from(qy) < 1 << 16, "{} : qy déborde", g.name);
                        x += i32::from(ex);
                        y += i32::from(ey);
                    }
                }
            }
            assert!(
                x.abs() < 1 << 16 && y.abs() < 1 << 16,
                "{} : point final déborde",
                g.name
            );
        }
    }

    #[test]
    fn edwin_text_metrics_are_real_advances() {
        // Edwin 0.54 : 'A' avance 722 font units (Roman) et 759 (Bold).
        let a = text_glyph(b'A' as u16, false, false).unwrap();
        assert_eq!(a.advance, 722);
        assert_eq!(text_glyph(b'A' as u16, true, false).unwrap().advance, 759);
        assert_eq!(text_advance(b'A' as u16, 4096, false, false), 2957);
        assert!(text_width("AAA", 4096, false, false) > text_width("A", 4096, false, false));
        let start = usize::from(a.edges.0);
        let end = start + usize::from(a.edges.1);
        assert!(end <= TEXT_EDGES.len());
    }

    #[test]
    fn edwin_space_advance_depends_on_the_face() {
        assert_eq!(text_advance(b' ' as u16, 1000, false, false), 278);
        assert_eq!(text_advance(b' ' as u16, 1000, true, false), 287);
        assert_eq!(text_advance(b' ' as u16, 4096, false, false), 1138);
        assert_eq!(text_advance(b' ' as u16, 4096, true, false), 1175);
    }

    #[test]
    fn known_metrics_match_smufl() {
        // Leland : em 1000, une portée = 250 font units, tête de noire large
        // de 1.3 sp (valeurs de `leland_metadata.json`).
        assert_eq!(SPATIUM_UNITS, 250);
        let black = glyph("noteheadBlack").unwrap();
        assert_eq!(black.advance, 325);
        assert_eq!(black.bbox, [0, -133, 325, 132]);
        assert_eq!(units_to_fixed(125), 512); // 0.5 sp
        assert_eq!(default("stemThickness"), Some(102)); // 0.1 sp
    }
}
