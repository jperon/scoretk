// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/note.cpp:89-318` (`noteHeads`), `:916-979`
// (`Note::noteHead`) and `:3031-3037` (`Note::setHeadType`) of MuseScore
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

//! The SMuFL notehead table of `dom/note.cpp` (`noteHeads[2][group][type]`).
//!
//! The row is the `NoteHeadGroup` and the column is the `NoteHeadType` in the
//! order of MuseScore's table: whole, half, black, breve. The outer index is
//! the stem direction: `false` is a down stem, `true` an up stem. The groups
//! absent from the pivot model's enum (Walker, Funk, note names, Swiss
//! rudiments) arrive as [`NoteHeadGroup::Other`] with the XML name of
//! `TConv` (`engraving/types/typesconv.cpp`, `NOTEHEAD_GROUPS`).
//!
//! When the selected cell is empty (`SymId::noSym`), `Note::noteHead` falls
//! back to the normal head of the same type (`dom/note.cpp:972-976`); the
//! caller sees that fallback here.

use scoretk_core::model::{DurationType, NoteHeadGroup, NoteHeadType};

/// `noteHeads[2][int(NoteHeadGroup::HEAD_GROUPS) - 1][int(NoteHeadType::HEAD_TYPES)]`
/// (`engraving/dom/note.cpp:89-318`). `""` is `SymId::noSym`.
#[rustfmt::skip]
const NOTE_HEADS: [[[&str; 4]; 74]; 2] = [
    // down stem
    [
        ["noteheadWhole", "noteheadHalf", "noteheadBlack", "noteheadDoubleWhole"], // 0
        ["noteheadXWhole", "noteheadXHalf", "noteheadXBlack", "noteheadXDoubleWhole"], // 1
        ["noteheadPlusWhole", "noteheadPlusHalf", "noteheadPlusBlack", "noteheadPlusDoubleWhole"], // 2
        ["noteheadCircleXWhole", "noteheadCircleXHalf", "noteheadCircleX", "noteheadCircleXDoubleWhole"], // 3
        ["noteheadWholeWithX", "noteheadHalfWithX", "noteheadVoidWithX", "noteheadDoubleWholeWithX"], // 4
        ["noteheadTriangleUpWhole", "noteheadTriangleUpHalf", "noteheadTriangleUpBlack", "noteheadTriangleUpDoubleWhole"], // 5
        ["noteheadTriangleDownWhole", "noteheadTriangleDownHalf", "noteheadTriangleDownBlack", "noteheadTriangleDownDoubleWhole"], // 6
        ["noteheadSlashedWhole1", "noteheadSlashedHalf1", "noteheadSlashedBlack1", "noteheadSlashedDoubleWhole1"], // 7
        ["noteheadSlashedWhole2", "noteheadSlashedHalf2", "noteheadSlashedBlack2", "noteheadSlashedDoubleWhole2"], // 8
        ["noteheadDiamondWhole", "noteheadDiamondHalf", "noteheadDiamondBlack", "noteheadDiamondDoubleWhole"], // 9
        ["noteheadDiamondWholeOld", "noteheadDiamondHalfOld", "noteheadDiamondBlackOld", "noteheadDiamondDoubleWholeOld"], // 10
        ["noteheadCircledWhole", "noteheadCircledHalf", "noteheadCircledBlack", "noteheadCircledDoubleWhole"], // 11
        ["noteheadCircledWholeLarge", "noteheadCircledHalfLarge", "noteheadCircledBlackLarge", "noteheadCircledDoubleWholeLarge"], // 12
        ["noteheadLargeArrowUpWhole", "noteheadLargeArrowUpHalf", "noteheadLargeArrowUpBlack", "noteheadLargeArrowUpDoubleWhole"], // 13
        ["noteheadWhole", "noteheadHalf", "noteheadBlack", "noteheadDoubleWholeSquare"], // 14
        ["noteheadSlashWhiteWhole", "noteheadSlashWhiteHalf", "noteheadSlashHorizontalEnds", "noteheadSlashWhiteWhole"], // 15
        ["noteheadSlashDiamondWhite", "noteheadSlashDiamondWhite", "noteheadSlashHorizontalEnds", "noteheadSlashWhiteWhole"], // 16
        ["noteShapeRoundWhite", "noteShapeRoundWhite", "noteShapeRoundBlack", "noteShapeRoundDoubleWhole"], // 17
        ["noteShapeSquareWhite", "noteShapeSquareWhite", "noteShapeSquareBlack", "noteShapeSquareDoubleWhole"], // 18
        ["noteShapeTriangleRightWhite", "noteShapeTriangleRightWhite", "noteShapeTriangleRightBlack", "noteShapeTriangleRightDoubleWhole"], // 19
        ["noteShapeDiamondWhite", "noteShapeDiamondWhite", "noteShapeDiamondBlack", "noteShapeDiamondDoubleWhole"], // 20
        ["noteShapeTriangleUpWhite", "noteShapeTriangleUpWhite", "noteShapeTriangleUpBlack", "noteShapeTriangleUpDoubleWhole"], // 21
        ["noteShapeMoonWhite", "noteShapeMoonWhite", "noteShapeMoonBlack", "noteShapeMoonDoubleWhole"], // 22
        ["noteShapeTriangleRoundWhite", "noteShapeTriangleRoundWhite", "noteShapeTriangleRoundBlack", "noteShapeTriangleRoundDoubleWhole"], // 23
        ["noteheadHeavyX", "noteheadHeavyX", "noteheadHeavyX", "noteheadHeavyX"], // 24
        ["noteheadHeavyXHat", "noteheadHeavyXHat", "noteheadHeavyXHat", "noteheadHeavyXHat"], // 25
        ["noteShapeKeystoneWhite", "noteShapeKeystoneWhite", "noteShapeKeystoneBlack", "noteShapeKeystoneDoubleWhole"], // 26
        ["noteShapeQuarterMoonWhite", "noteShapeQuarterMoonWhite", "noteShapeQuarterMoonBlack", "noteShapeQuarterMoonDoubleWhole"], // 27
        ["noteShapeIsoscelesTriangleWhite", "noteShapeIsoscelesTriangleWhite", "noteShapeIsoscelesTriangleBlack", "noteShapeIsoscelesTriangleDoubleWhole"], // 28
        ["noteShapeMoonLeftWhite", "noteShapeMoonLeftWhite", "noteShapeMoonLeftBlack", "noteShapeMoonLeftDoubleWhole"], // 29
        ["noteShapeArrowheadLeftWhite", "noteShapeArrowheadLeftWhite", "noteShapeArrowheadLeftBlack", "noteShapeArrowheadLeftDoubleWhole"], // 30
        ["noteShapeTriangleRoundLeftWhite", "noteShapeTriangleRoundLeftWhite", "noteShapeTriangleRoundLeftBlack", "noteShapeTriangleRoundLeftDoubleWhole"], // 31
        ["noteDoWhole", "noteDoHalf", "noteDoBlack", ""], // 32
        ["noteDiWhole", "noteDiHalf", "noteDiBlack", ""], // 33
        ["noteRaWhole", "noteRaHalf", "noteRaBlack", ""], // 34
        ["noteReWhole", "noteReHalf", "noteReBlack", ""], // 35
        ["noteRiWhole", "noteRiHalf", "noteRiBlack", ""], // 36
        ["noteMeWhole", "noteMeHalf", "noteMeBlack", ""], // 37
        ["noteMiWhole", "noteMiHalf", "noteMiBlack", ""], // 38
        ["noteFaWhole", "noteFaHalf", "noteFaBlack", ""], // 39
        ["noteFiWhole", "noteFiHalf", "noteFiBlack", ""], // 40
        ["noteSeWhole", "noteSeHalf", "noteSeBlack", ""], // 41
        ["noteSoWhole", "noteSoHalf", "noteSoBlack", ""], // 42
        ["noteLeWhole", "noteLeHalf", "noteLeBlack", ""], // 43
        ["noteLaWhole", "noteLaHalf", "noteLaBlack", ""], // 44
        ["noteLiWhole", "noteLiHalf", "noteLiBlack", ""], // 45
        ["noteTeWhole", "noteTeHalf", "noteTeBlack", ""], // 46
        ["noteTiWhole", "noteTiHalf", "noteTiBlack", ""], // 47
        ["noteSiWhole", "noteSiHalf", "noteSiBlack", ""], // 48
        ["noteASharpWhole", "noteASharpHalf", "noteASharpBlack", ""], // 49
        ["noteAWhole", "noteAHalf", "noteABlack", ""], // 50
        ["noteAFlatWhole", "noteAFlatHalf", "noteAFlatBlack", ""], // 51
        ["noteBSharpWhole", "noteBSharpHalf", "noteBSharpBlack", ""], // 52
        ["noteBWhole", "noteBHalf", "noteBBlack", ""], // 53
        ["noteBFlatWhole", "noteBFlatHalf", "noteBFlatBlack", ""], // 54
        ["noteCSharpWhole", "noteCSharpHalf", "noteCSharpBlack", ""], // 55
        ["noteCWhole", "noteCHalf", "noteCBlack", ""], // 56
        ["noteCFlatWhole", "noteCFlatHalf", "noteCFlatBlack", ""], // 57
        ["noteDSharpWhole", "noteDSharpHalf", "noteDSharpBlack", ""], // 58
        ["noteDWhole", "noteDHalf", "noteDBlack", ""], // 59
        ["noteDFlatWhole", "noteDFlatHalf", "noteDFlatBlack", ""], // 60
        ["noteESharpWhole", "noteESharpHalf", "noteESharpBlack", ""], // 61
        ["noteEWhole", "noteEHalf", "noteEBlack", ""], // 62
        ["noteEFlatWhole", "noteEFlatHalf", "noteEFlatBlack", ""], // 63
        ["noteFSharpWhole", "noteFSharpHalf", "noteFSharpBlack", ""], // 64
        ["noteFWhole", "noteFHalf", "noteFBlack", ""], // 65
        ["noteFFlatWhole", "noteFFlatHalf", "noteFFlatBlack", ""], // 66
        ["noteGSharpWhole", "noteGSharpHalf", "noteGSharpBlack", ""], // 67
        ["noteGWhole", "noteGHalf", "noteGBlack", ""], // 68
        ["noteGFlatWhole", "noteGFlatHalf", "noteGFlatBlack", ""], // 69
        ["noteHWhole", "noteHHalf", "noteHBlack", ""], // 70
        ["noteHSharpWhole", "noteHSharpHalf", "noteHSharpBlack", ""], // 71
        ["", "swissRudimentsNoteheadHalfFlam", "swissRudimentsNoteheadBlackFlam", ""], // 72
        ["", "swissRudimentsNoteheadHalfDouble", "swissRudimentsNoteheadBlackDouble", ""], // 73
    ],
    // up stem
    [
        ["noteheadWhole", "noteheadHalf", "noteheadBlack", "noteheadDoubleWhole"], // 0
        ["noteheadXWhole", "noteheadXHalf", "noteheadXBlack", "noteheadXDoubleWhole"], // 1
        ["noteheadPlusWhole", "noteheadPlusHalf", "noteheadPlusBlack", "noteheadPlusDoubleWhole"], // 2
        ["noteheadCircleXWhole", "noteheadCircleXHalf", "noteheadCircleX", "noteheadCircleXDoubleWhole"], // 3
        ["noteheadWholeWithX", "noteheadHalfWithX", "noteheadVoidWithX", "noteheadDoubleWholeWithX"], // 4
        ["noteheadTriangleUpWhole", "noteheadTriangleUpHalf", "noteheadTriangleUpBlack", "noteheadTriangleUpDoubleWhole"], // 5
        ["noteheadTriangleDownWhole", "noteheadTriangleDownHalf", "noteheadTriangleDownBlack", "noteheadTriangleDownDoubleWhole"], // 6
        ["noteheadSlashedWhole1", "noteheadSlashedHalf1", "noteheadSlashedBlack1", "noteheadSlashedDoubleWhole1"], // 7
        ["noteheadSlashedWhole2", "noteheadSlashedHalf2", "noteheadSlashedBlack2", "noteheadSlashedDoubleWhole2"], // 8
        ["noteheadDiamondWhole", "noteheadDiamondHalf", "noteheadDiamondBlack", "noteheadDiamondDoubleWhole"], // 9
        ["noteheadDiamondWholeOld", "noteheadDiamondHalfOld", "noteheadDiamondBlackOld", "noteheadDiamondDoubleWholeOld"], // 10
        ["noteheadCircledWhole", "noteheadCircledHalf", "noteheadCircledBlack", "noteheadCircledDoubleWhole"], // 11
        ["noteheadCircledWholeLarge", "noteheadCircledHalfLarge", "noteheadCircledBlackLarge", "noteheadCircledDoubleWholeLarge"], // 12
        ["noteheadLargeArrowDownWhole", "noteheadLargeArrowDownHalf", "noteheadLargeArrowDownBlack", "noteheadLargeArrowDownDoubleWhole"], // 13
        ["noteheadWhole", "noteheadHalf", "noteheadBlack", "noteheadDoubleWholeSquare"], // 14
        ["noteheadSlashWhiteWhole", "noteheadSlashWhiteHalf", "noteheadSlashHorizontalEnds", "noteheadSlashWhiteDoubleWhole"], // 15
        ["noteheadSlashDiamondWhite", "noteheadSlashDiamondWhite", "noteheadSlashHorizontalEnds", "noteheadSlashWhiteDoubleWhole"], // 16
        ["noteShapeRoundWhite", "noteShapeRoundWhite", "noteShapeRoundBlack", "noteShapeRoundDoubleWhole"], // 17
        ["noteShapeSquareWhite", "noteShapeSquareWhite", "noteShapeSquareBlack", "noteShapeSquareDoubleWhole"], // 18
        ["noteShapeTriangleLeftWhite", "noteShapeTriangleLeftWhite", "noteShapeTriangleLeftBlack", "noteShapeTriangleLeftDoubleWhole"], // 19
        ["noteShapeDiamondWhite", "noteShapeDiamondWhite", "noteShapeDiamondBlack", "noteShapeDiamondDoubleWhole"], // 20
        ["noteShapeTriangleUpWhite", "noteShapeTriangleUpWhite", "noteShapeTriangleUpBlack", "noteShapeTriangleUpDoubleWhole"], // 21
        ["noteShapeMoonWhite", "noteShapeMoonWhite", "noteShapeMoonBlack", "noteShapeMoonDoubleWhole"], // 22
        ["noteShapeTriangleRoundWhite", "noteShapeTriangleRoundWhite", "noteShapeTriangleRoundBlack", "noteShapeTriangleRoundDoubleWhole"], // 23
        ["noteheadHeavyX", "noteheadHeavyX", "noteheadHeavyX", "noteheadHeavyX"], // 24
        ["noteheadHeavyXHat", "noteheadHeavyXHat", "noteheadHeavyXHat", "noteheadHeavyXHat"], // 25
        ["noteShapeKeystoneWhite", "noteShapeKeystoneWhite", "noteShapeKeystoneBlack", "noteShapeKeystoneDoubleWhole"], // 26
        ["noteShapeQuarterMoonWhite", "noteShapeQuarterMoonWhite", "noteShapeQuarterMoonBlack", "noteShapeQuarterMoonDoubleWhole"], // 27
        ["noteShapeIsoscelesTriangleWhite", "noteShapeIsoscelesTriangleWhite", "noteShapeIsoscelesTriangleBlack", "noteShapeIsoscelesTriangleDoubleWhole"], // 28
        ["noteShapeMoonLeftWhite", "noteShapeMoonLeftWhite", "noteShapeMoonLeftBlack", "noteShapeMoonLeftDoubleWhole"], // 29
        ["noteShapeArrowheadLeftWhite", "noteShapeArrowheadLeftWhite", "noteShapeArrowheadLeftBlack", "noteShapeArrowheadLeftDoubleWhole"], // 30
        ["noteShapeTriangleRoundLeftWhite", "noteShapeTriangleRoundLeftWhite", "noteShapeTriangleRoundLeftBlack", "noteShapeTriangleRoundLeftDoubleWhole"], // 31
        ["noteDoWhole", "noteDoHalf", "noteDoBlack", ""], // 32
        ["noteDiWhole", "noteDiHalf", "noteDiBlack", ""], // 33
        ["noteRaWhole", "noteRaHalf", "noteRaBlack", ""], // 34
        ["noteReWhole", "noteReHalf", "noteReBlack", ""], // 35
        ["noteRiWhole", "noteRiHalf", "noteRiBlack", ""], // 36
        ["noteMeWhole", "noteMeHalf", "noteMeBlack", ""], // 37
        ["noteMiWhole", "noteMiHalf", "noteMiBlack", ""], // 38
        ["noteFaWhole", "noteFaHalf", "noteFaBlack", ""], // 39
        ["noteFiWhole", "noteFiHalf", "noteFiBlack", ""], // 40
        ["noteSeWhole", "noteSeHalf", "noteSeBlack", ""], // 41
        ["noteSoWhole", "noteSoHalf", "noteSoBlack", ""], // 42
        ["noteLeWhole", "noteLeHalf", "noteLeBlack", ""], // 43
        ["noteLaWhole", "noteLaHalf", "noteLaBlack", ""], // 44
        ["noteLiWhole", "noteLiHalf", "noteLiBlack", ""], // 45
        ["noteTeWhole", "noteTeHalf", "noteTeBlack", ""], // 46
        ["noteTiWhole", "noteTiHalf", "noteTiBlack", ""], // 47
        ["noteSiWhole", "noteSiHalf", "noteSiBlack", ""], // 48
        ["noteASharpWhole", "noteASharpHalf", "noteASharpBlack", ""], // 49
        ["noteAWhole", "noteAHalf", "noteABlack", ""], // 50
        ["noteAFlatWhole", "noteAFlatHalf", "noteAFlatBlack", ""], // 51
        ["noteBSharpWhole", "noteBSharpHalf", "noteBSharpBlack", ""], // 52
        ["noteBWhole", "noteBHalf", "noteBBlack", ""], // 53
        ["noteBFlatWhole", "noteBFlatHalf", "noteBFlatBlack", ""], // 54
        ["noteCSharpWhole", "noteCSharpHalf", "noteCSharpBlack", ""], // 55
        ["noteCWhole", "noteCHalf", "noteCBlack", ""], // 56
        ["noteCFlatWhole", "noteCFlatHalf", "noteCFlatBlack", ""], // 57
        ["noteDSharpWhole", "noteDSharpHalf", "noteDSharpBlack", ""], // 58
        ["noteDWhole", "noteDHalf", "noteDBlack", ""], // 59
        ["noteDFlatWhole", "noteDFlatHalf", "noteDFlatBlack", ""], // 60
        ["noteESharpWhole", "noteESharpHalf", "noteESharpBlack", ""], // 61
        ["noteEWhole", "noteEHalf", "noteEBlack", ""], // 62
        ["noteEFlatWhole", "noteEFlatHalf", "noteEFlatBlack", ""], // 63
        ["noteFSharpWhole", "noteFSharpHalf", "noteFSharpBlack", ""], // 64
        ["noteFWhole", "noteFHalf", "noteFBlack", ""], // 65
        ["noteFFlatWhole", "noteFFlatHalf", "noteFFlatBlack", ""], // 66
        ["noteGSharpWhole", "noteGSharpHalf", "noteGSharpBlack", ""], // 67
        ["noteGWhole", "noteGHalf", "noteGBlack", ""], // 68
        ["noteGFlatWhole", "noteGFlatHalf", "noteGFlatBlack", ""], // 69
        ["noteHWhole", "noteHHalf", "noteHBlack", ""], // 70
        ["noteHSharpWhole", "noteHSharpHalf", "noteHSharpBlack", ""], // 71
        ["", "swissRudimentsNoteheadHalfFlam", "swissRudimentsNoteheadBlackFlam", ""], // 72
        ["", "swissRudimentsNoteheadHalfDouble", "swissRudimentsNoteheadBlackDouble", ""], // 73
    ],
];

/// Row of `NoteHeadGroup` in `NOTE_HEADS` (`dom/note.cpp:89-318`).
fn head_row(group: &NoteHeadGroup) -> usize {
    match group {
        NoteHeadGroup::Normal => 0,
        NoteHeadGroup::Cross => 1,
        NoteHeadGroup::Plus => 2,
        NoteHeadGroup::XCircle => 3,
        NoteHeadGroup::WithX => 4,
        NoteHeadGroup::TriangleUp => 5,
        NoteHeadGroup::TriangleDown => 6,
        NoteHeadGroup::Slashed1 => 7,
        NoteHeadGroup::Slashed2 => 8,
        NoteHeadGroup::Diamond => 9,
        NoteHeadGroup::DiamondOld => 10,
        NoteHeadGroup::Circled => 11,
        NoteHeadGroup::CircledLarge => 12,
        NoteHeadGroup::LargeArrow => 13,
        NoteHeadGroup::BrevisAlt => 14,
        NoteHeadGroup::Slash => 15,
        NoteHeadGroup::LargeDiamond => 16,
        NoteHeadGroup::Sol => 17,
        NoteHeadGroup::La => 18,
        NoteHeadGroup::Fa => 19,
        NoteHeadGroup::Mi => 20,
        NoteHeadGroup::Do => 21,
        NoteHeadGroup::Re => 22,
        NoteHeadGroup::Ti => 23,
        NoteHeadGroup::HeavyCross => 24,
        NoteHeadGroup::HeavyCrossHat => 25,
        // `TConv::fromXml` names read into `Other` for the groups the model
        // does not enumerate (`types/typesconv.cpp:1145-1244`).
        NoteHeadGroup::Other(name) => match name.as_str() {
            "do-walker" => 26,
            "re-walker" => 27,
            "ti-walker" => 28,
            "do-funk" => 29,
            "re-funk" => 30,
            "ti-funk" => 31,
            "do-name" => 32,
            "di-name" => 33,
            "ra-name" => 34,
            "re-name" => 35,
            "ri-name" => 36,
            "me-name" => 37,
            "mi-name" => 38,
            "fa-name" => 39,
            "fi-name" => 40,
            "se-name" => 41,
            "sol-name" => 42,
            "le-name" => 43,
            "la-name" => 44,
            "li-name" => 45,
            "te-name" => 46,
            "ti-name" => 47,
            "si-name" => 48,
            "a-sharp-name" => 49,
            "a-name" => 50,
            "a-flat-name" => 51,
            "b-sharp-name" => 52,
            "b-name" => 53,
            "b-flat-name" => 54,
            "c-sharp-name" => 55,
            "c-name" => 56,
            "c-flat-name" => 57,
            "d-sharp-name" => 58,
            "d-name" => 59,
            "d-flat-name" => 60,
            "e-sharp-name" => 61,
            "e-name" => 62,
            "e-flat-name" => 63,
            "f-sharp-name" => 64,
            "f-name" => 65,
            "f-flat-name" => 66,
            "g-sharp-name" => 67,
            "g-name" => 68,
            "g-flat-name" => 69,
            "h-name" => 70,
            "h-sharp-name" => 71,
            "swiss-rudiments-flam" => 72,
            "swiss-rudiments-double" => 73,
            // `HEAD_CUSTOM` (drumsets, custom heads) and an unknown XML name
            // fall back to the normal group (`dom/note.cpp:937-951`, TConv
            // default `HEAD_NORMAL`).
            _ => 0,
        },
    }
}

/// SMuFL name of a notehead, as `Note::noteHead()` (`dom/note.cpp:916-979`).
///
/// `stem_up` selects the up-stem or down-stem half of the table. `head` is
/// the note's explicit head type; `Auto` takes the head type of `duration`
/// (`Chord::durationType().headType()`, `:923-931`). An empty table cell
/// (`SymId::noSym`) falls back to the normal head of the same type (`:972-976`).
pub fn head_name(
    head: NoteHeadType,
    group: &NoteHeadGroup,
    duration: DurationType,
    stem_up: bool,
) -> &'static str {
    // `NoteHeadType::HEAD_WHOLE` = 0, `HEAD_HALF` = 1, `HEAD_QUARTER` = 2,
    // `HEAD_BREVIS` = 3 (`types/types.h:445-452`) are the four table columns.
    let column = match head {
        NoteHeadType::Auto => match duration.head_type() {
            NoteHeadType::Breve => 3,
            NoteHeadType::Whole => 0,
            NoteHeadType::Half => 1,
            _ => 2,
        },
        NoteHeadType::Breve => 3,
        NoteHeadType::Whole => 0,
        NoteHeadType::Half => 1,
        // `HEAD_QUARTER` and the legacy non-4.7 head types that the pivot
        // model still carries draw a filled (quarter) head.
        _ => 2,
    };
    let direction = if stem_up { 1 } else { 0 };
    let row = head_row(group);
    let name = NOTE_HEADS[direction][row][column];
    if name.is_empty() {
        NOTE_HEADS[direction][0][column]
    } else {
        name
    }
}
