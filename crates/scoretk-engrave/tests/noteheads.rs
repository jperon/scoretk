// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/note.cpp:89-318` (`noteHeads`) of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Vérifie la table `noteHeads[2][group][type]` (`dom/note.cpp:89-318`)
//! contre les noms SMuFL du sous-ensemble embarqué.

use scoretk_core::model::{DurationType, NoteHeadGroup, NoteHeadType};
use scoretk_engrave::notehead::head_name;
use scoretk_smufl::glyph;

const COLUMNS: [(NoteHeadType, DurationType); 4] = [
    (NoteHeadType::Whole, DurationType::Whole),
    (NoteHeadType::Half, DurationType::Half),
    (NoteHeadType::Quarter, DurationType::Quarter),
    (NoteHeadType::Breve, DurationType::Breve),
];

/// Eight cells of one row: down stem then up stem, each in `COLUMNS` order.
fn expected_row(group: &NoteHeadGroup) -> [&'static str; 8] {
    match group {
        NoteHeadGroup::Normal => [
            "noteheadWhole",
            "noteheadHalf",
            "noteheadBlack",
            "noteheadDoubleWhole",
            "noteheadWhole",
            "noteheadHalf",
            "noteheadBlack",
            "noteheadDoubleWhole",
        ],
        NoteHeadGroup::Cross => [
            "noteheadXWhole",
            "noteheadXHalf",
            "noteheadXBlack",
            "noteheadXDoubleWhole",
            "noteheadXWhole",
            "noteheadXHalf",
            "noteheadXBlack",
            "noteheadXDoubleWhole",
        ],
        NoteHeadGroup::Plus => [
            "noteheadPlusWhole",
            "noteheadPlusHalf",
            "noteheadPlusBlack",
            "noteheadPlusDoubleWhole",
            "noteheadPlusWhole",
            "noteheadPlusHalf",
            "noteheadPlusBlack",
            "noteheadPlusDoubleWhole",
        ],
        NoteHeadGroup::XCircle => [
            "noteheadCircleXWhole",
            "noteheadCircleXHalf",
            "noteheadCircleX",
            "noteheadCircleXDoubleWhole",
            "noteheadCircleXWhole",
            "noteheadCircleXHalf",
            "noteheadCircleX",
            "noteheadCircleXDoubleWhole",
        ],
        NoteHeadGroup::WithX => [
            "noteheadWholeWithX",
            "noteheadHalfWithX",
            "noteheadVoidWithX",
            "noteheadDoubleWholeWithX",
            "noteheadWholeWithX",
            "noteheadHalfWithX",
            "noteheadVoidWithX",
            "noteheadDoubleWholeWithX",
        ],
        NoteHeadGroup::TriangleUp => [
            "noteheadTriangleUpWhole",
            "noteheadTriangleUpHalf",
            "noteheadTriangleUpBlack",
            "noteheadTriangleUpDoubleWhole",
            "noteheadTriangleUpWhole",
            "noteheadTriangleUpHalf",
            "noteheadTriangleUpBlack",
            "noteheadTriangleUpDoubleWhole",
        ],
        NoteHeadGroup::TriangleDown => [
            "noteheadTriangleDownWhole",
            "noteheadTriangleDownHalf",
            "noteheadTriangleDownBlack",
            "noteheadTriangleDownDoubleWhole",
            "noteheadTriangleDownWhole",
            "noteheadTriangleDownHalf",
            "noteheadTriangleDownBlack",
            "noteheadTriangleDownDoubleWhole",
        ],
        NoteHeadGroup::Slashed1 => [
            "noteheadSlashedWhole1",
            "noteheadSlashedHalf1",
            "noteheadSlashedBlack1",
            "noteheadSlashedDoubleWhole1",
            "noteheadSlashedWhole1",
            "noteheadSlashedHalf1",
            "noteheadSlashedBlack1",
            "noteheadSlashedDoubleWhole1",
        ],
        NoteHeadGroup::Slashed2 => [
            "noteheadSlashedWhole2",
            "noteheadSlashedHalf2",
            "noteheadSlashedBlack2",
            "noteheadSlashedDoubleWhole2",
            "noteheadSlashedWhole2",
            "noteheadSlashedHalf2",
            "noteheadSlashedBlack2",
            "noteheadSlashedDoubleWhole2",
        ],
        NoteHeadGroup::Diamond => [
            "noteheadDiamondWhole",
            "noteheadDiamondHalf",
            "noteheadDiamondBlack",
            "noteheadDiamondDoubleWhole",
            "noteheadDiamondWhole",
            "noteheadDiamondHalf",
            "noteheadDiamondBlack",
            "noteheadDiamondDoubleWhole",
        ],
        NoteHeadGroup::DiamondOld => [
            "noteheadDiamondWholeOld",
            "noteheadDiamondHalfOld",
            "noteheadDiamondBlackOld",
            "noteheadDiamondDoubleWholeOld",
            "noteheadDiamondWholeOld",
            "noteheadDiamondHalfOld",
            "noteheadDiamondBlackOld",
            "noteheadDiamondDoubleWholeOld",
        ],
        NoteHeadGroup::Circled => [
            "noteheadCircledWhole",
            "noteheadCircledHalf",
            "noteheadCircledBlack",
            "noteheadCircledDoubleWhole",
            "noteheadCircledWhole",
            "noteheadCircledHalf",
            "noteheadCircledBlack",
            "noteheadCircledDoubleWhole",
        ],
        NoteHeadGroup::CircledLarge => [
            "noteheadCircledWholeLarge",
            "noteheadCircledHalfLarge",
            "noteheadCircledBlackLarge",
            "noteheadCircledDoubleWholeLarge",
            "noteheadCircledWholeLarge",
            "noteheadCircledHalfLarge",
            "noteheadCircledBlackLarge",
            "noteheadCircledDoubleWholeLarge",
        ],
        NoteHeadGroup::LargeArrow => [
            "noteheadLargeArrowUpWhole",
            "noteheadLargeArrowUpHalf",
            "noteheadLargeArrowUpBlack",
            "noteheadLargeArrowUpDoubleWhole",
            "noteheadLargeArrowDownWhole",
            "noteheadLargeArrowDownHalf",
            "noteheadLargeArrowDownBlack",
            "noteheadLargeArrowDownDoubleWhole",
        ],
        NoteHeadGroup::BrevisAlt => [
            "noteheadWhole",
            "noteheadHalf",
            "noteheadBlack",
            "noteheadDoubleWholeSquare",
            "noteheadWhole",
            "noteheadHalf",
            "noteheadBlack",
            "noteheadDoubleWholeSquare",
        ],
        NoteHeadGroup::Slash => [
            "noteheadSlashWhiteWhole",
            "noteheadSlashWhiteHalf",
            "noteheadSlashHorizontalEnds",
            "noteheadSlashWhiteWhole",
            "noteheadSlashWhiteWhole",
            "noteheadSlashWhiteHalf",
            "noteheadSlashHorizontalEnds",
            "noteheadSlashWhiteDoubleWhole",
        ],
        NoteHeadGroup::LargeDiamond => [
            "noteheadSlashDiamondWhite",
            "noteheadSlashDiamondWhite",
            "noteheadSlashHorizontalEnds",
            "noteheadSlashWhiteWhole",
            "noteheadSlashDiamondWhite",
            "noteheadSlashDiamondWhite",
            "noteheadSlashHorizontalEnds",
            "noteheadSlashWhiteDoubleWhole",
        ],
        NoteHeadGroup::Sol => [
            "noteShapeRoundWhite",
            "noteShapeRoundWhite",
            "noteShapeRoundBlack",
            "noteShapeRoundDoubleWhole",
            "noteShapeRoundWhite",
            "noteShapeRoundWhite",
            "noteShapeRoundBlack",
            "noteShapeRoundDoubleWhole",
        ],
        NoteHeadGroup::La => [
            "noteShapeSquareWhite",
            "noteShapeSquareWhite",
            "noteShapeSquareBlack",
            "noteShapeSquareDoubleWhole",
            "noteShapeSquareWhite",
            "noteShapeSquareWhite",
            "noteShapeSquareBlack",
            "noteShapeSquareDoubleWhole",
        ],
        NoteHeadGroup::Fa => [
            "noteShapeTriangleRightWhite",
            "noteShapeTriangleRightWhite",
            "noteShapeTriangleRightBlack",
            "noteShapeTriangleRightDoubleWhole",
            "noteShapeTriangleLeftWhite",
            "noteShapeTriangleLeftWhite",
            "noteShapeTriangleLeftBlack",
            "noteShapeTriangleLeftDoubleWhole",
        ],
        NoteHeadGroup::Mi => [
            "noteShapeDiamondWhite",
            "noteShapeDiamondWhite",
            "noteShapeDiamondBlack",
            "noteShapeDiamondDoubleWhole",
            "noteShapeDiamondWhite",
            "noteShapeDiamondWhite",
            "noteShapeDiamondBlack",
            "noteShapeDiamondDoubleWhole",
        ],
        NoteHeadGroup::Do => [
            "noteShapeTriangleUpWhite",
            "noteShapeTriangleUpWhite",
            "noteShapeTriangleUpBlack",
            "noteShapeTriangleUpDoubleWhole",
            "noteShapeTriangleUpWhite",
            "noteShapeTriangleUpWhite",
            "noteShapeTriangleUpBlack",
            "noteShapeTriangleUpDoubleWhole",
        ],
        NoteHeadGroup::Re => [
            "noteShapeMoonWhite",
            "noteShapeMoonWhite",
            "noteShapeMoonBlack",
            "noteShapeMoonDoubleWhole",
            "noteShapeMoonWhite",
            "noteShapeMoonWhite",
            "noteShapeMoonBlack",
            "noteShapeMoonDoubleWhole",
        ],
        NoteHeadGroup::Ti => [
            "noteShapeTriangleRoundWhite",
            "noteShapeTriangleRoundWhite",
            "noteShapeTriangleRoundBlack",
            "noteShapeTriangleRoundDoubleWhole",
            "noteShapeTriangleRoundWhite",
            "noteShapeTriangleRoundWhite",
            "noteShapeTriangleRoundBlack",
            "noteShapeTriangleRoundDoubleWhole",
        ],
        NoteHeadGroup::HeavyCross => ["noteheadHeavyX"; 8],
        NoteHeadGroup::HeavyCrossHat => ["noteheadHeavyXHat"; 8],
        NoteHeadGroup::Other(_) => panic!("test Other groups separately"),
    }
}

const MODEL_GROUPS: [NoteHeadGroup; 26] = [
    NoteHeadGroup::Normal,
    NoteHeadGroup::Cross,
    NoteHeadGroup::Plus,
    NoteHeadGroup::XCircle,
    NoteHeadGroup::WithX,
    NoteHeadGroup::TriangleUp,
    NoteHeadGroup::TriangleDown,
    NoteHeadGroup::Slashed1,
    NoteHeadGroup::Slashed2,
    NoteHeadGroup::Diamond,
    NoteHeadGroup::DiamondOld,
    NoteHeadGroup::Circled,
    NoteHeadGroup::CircledLarge,
    NoteHeadGroup::LargeArrow,
    NoteHeadGroup::BrevisAlt,
    NoteHeadGroup::Slash,
    NoteHeadGroup::LargeDiamond,
    NoteHeadGroup::Sol,
    NoteHeadGroup::La,
    NoteHeadGroup::Fa,
    NoteHeadGroup::Mi,
    NoteHeadGroup::Do,
    NoteHeadGroup::Re,
    NoteHeadGroup::Ti,
    NoteHeadGroup::HeavyCross,
    NoteHeadGroup::HeavyCrossHat,
];

const OTHER_GROUPS: [&str; 48] = [
    "do-walker",
    "re-walker",
    "ti-walker",
    "do-funk",
    "re-funk",
    "ti-funk",
    "do-name",
    "di-name",
    "ra-name",
    "re-name",
    "ri-name",
    "me-name",
    "mi-name",
    "fa-name",
    "fi-name",
    "se-name",
    "sol-name",
    "le-name",
    "la-name",
    "li-name",
    "te-name",
    "ti-name",
    "si-name",
    "a-sharp-name",
    "a-name",
    "a-flat-name",
    "b-sharp-name",
    "b-name",
    "b-flat-name",
    "c-sharp-name",
    "c-name",
    "c-flat-name",
    "d-sharp-name",
    "d-name",
    "d-flat-name",
    "e-sharp-name",
    "e-name",
    "e-flat-name",
    "f-sharp-name",
    "f-name",
    "f-flat-name",
    "g-sharp-name",
    "g-name",
    "g-flat-name",
    "h-name",
    "h-sharp-name",
    "swiss-rudiments-flam",
    "swiss-rudiments-double",
];

#[test]
fn every_model_group_has_the_musescore_table_and_a_glyph() {
    for group in &MODEL_GROUPS {
        let expected = expected_row(group);
        for (column, (head, duration)) in COLUMNS.into_iter().enumerate() {
            for (direction, up) in [false, true].into_iter().enumerate() {
                let expected_name = expected[direction * 4 + column];
                let name = head_name(NoteHeadType::Auto, group, duration, up);
                assert_eq!(name, expected_name, "{group:?} column {column} up {up}");
                assert!(
                    glyph(name).is_some(),
                    "missing SMuFL glyph {name} for {group:?}"
                );
                let explicit = head_name(head, group, DurationType::Measure, up);
                assert_eq!(
                    explicit, expected_name,
                    "explicit head {head:?} for {group:?}"
                );
            }
        }
    }
}

#[test]
fn named_groups_and_fallbacks_have_the_musescore_table_and_a_glyph() {
    for name in OTHER_GROUPS {
        let group = NoteHeadGroup::Other(name.to_owned());
        for (_, duration) in COLUMNS {
            for up in [false, true] {
                let glyph_name = head_name(NoteHeadType::Auto, &group, duration, up);
                assert!(
                    !glyph_name.is_empty() && glyph(glyph_name).is_some(),
                    "{name}: {glyph_name} (up {up})"
                );
            }
        }
    }
    // An empty cell falls back to the normal head of the same column
    // (`dom/note.cpp:972-976`): the note-name and Swiss rows have no breve.
    let normal_breve = head_name(
        NoteHeadType::Breve,
        &NoteHeadGroup::Normal,
        DurationType::Breve,
        false,
    );
    for name in ["do-name", "swiss-rudiments-flam"] {
        let group = NoteHeadGroup::Other(name.to_owned());
        for up in [false, true] {
            assert_eq!(
                head_name(NoteHeadType::Breve, &group, DurationType::Breve, up),
                normal_breve
            );
            assert_eq!(
                head_name(NoteHeadType::Breve, &group, DurationType::Breve, up),
                "noteheadDoubleWhole"
            );
        }
    }
    let walker = NoteHeadGroup::Other("do-walker".to_owned());
    assert_eq!(
        head_name(NoteHeadType::Quarter, &walker, DurationType::Quarter, true),
        "noteShapeKeystoneBlack"
    );
    // Unknown and custom groups draw normal heads.
    for name in ["custom", "unknown-group"] {
        let group = NoteHeadGroup::Other(name.to_owned());
        assert_eq!(
            head_name(NoteHeadType::Quarter, &group, DurationType::Quarter, true),
            "noteheadBlack"
        );
    }
}

#[test]
fn fa_mirrors_the_shape_with_the_stem_direction() {
    for (head, duration) in COLUMNS {
        let up = head_name(head, &NoteHeadGroup::Fa, duration, true);
        let down = head_name(head, &NoteHeadGroup::Fa, duration, false);
        assert_eq!(up, down.replace("TriangleRight", "TriangleLeft"));
    }
    assert_eq!(
        head_name(
            NoteHeadType::Quarter,
            &NoteHeadGroup::Fa,
            DurationType::Quarter,
            true
        ),
        "noteShapeTriangleLeftBlack"
    );
    assert_eq!(
        head_name(
            NoteHeadType::Quarter,
            &NoteHeadGroup::Fa,
            DurationType::Quarter,
            false
        ),
        "noteShapeTriangleRightBlack"
    );
}

#[test]
fn brevis_alt_quarter_is_a_black_head() {
    for up in [false, true] {
        assert_eq!(
            head_name(
                NoteHeadType::Quarter,
                &NoteHeadGroup::BrevisAlt,
                DurationType::Quarter,
                up
            ),
            "noteheadBlack"
        );
        assert_eq!(
            head_name(
                NoteHeadType::Auto,
                &NoteHeadGroup::BrevisAlt,
                DurationType::Quarter,
                up
            ),
            "noteheadBlack"
        );
    }
}
