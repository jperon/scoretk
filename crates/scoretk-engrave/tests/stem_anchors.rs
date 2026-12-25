// SPDX-License-Identifier: GPL-3.0-only
// Portage de `src/engraving/rendering/score/tlayout.cpp:5180-5196`,
// `dom/note.cpp:1163-1175`, `dom/engravingitem.cpp:298-301, 1830-1833`,
// `dom/hook.cpp:52-55`, `dom/stem.cpp:75-78` et
// `rendering/score/stemlayout.cpp:345-397` de MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
//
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

//! Stem anchor and hook geometry of ordinary noteheads
//! (`TLayout::layoutStem`, `rendering/score/tlayout.cpp:5180-5196`;
//! `Note::stemUpSE` / `stemDownNW`, `dom/note.cpp:1163-1175`;
//! `EngravingItem::symSmuflAnchor`, `dom/engravingitem.cpp:1830-1833`;
//! `Hook::smuflAnchor`, `dom/hook.cpp:52-55`; `Stem::flagPosition`,
//! `dom/stem.cpp:75-78`; `StemLayout::maxReduction`,
//! `rendering/score/stemlayout.cpp:345-397` of MuseScore Studio 4.7.4).
//!
//! Values are computed by hand from the Leland SMuFL anchors (1 sp = 250
//! font units, SP = 1024 units): `noteheadBlack` `stemUpSE` = (325, 40) and
//! `stemDownNW` = (0, -42); `noteheadXBlack` `stemUpSE` = (325, 106) and
//! `stemDownNW` = (0, -106); `flag8thUp` `stemUpNW` = (0, -2) and
//! `flag8thDown` `stemDownSW` = (0, 1). The page y is down-positive, so a
//! SMuFL y is negated. `TLayout::layoutStem` adds the hook anchor to the far
//! stem end only without a beam, while `Stem::flagPosition` keeps the flag at
//! the unadjusted `±length`.

use scoretk_core::model::{
    tpc, Chord, ChordRest, ChordRestKind, Duration, Fraction, Measure, Note, NoteHeadGroup, Part,
    Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind};

/// Leland `noteheadBlack` `stemUpSE` / `stemDownNW` and their fixed-point
/// page-y offsets (`-value * SP / 250`, rounded).
const UP_ANCHOR: i32 = -164; // 40 * 1024 / 250 = 163.84
const DOWN_ANCHOR: i32 = 172; // 42 * 1024 / 250 = 172.032
/// Leland `noteheadXBlack` anchor (`106` font units).
const CROSS_ANCHOR: i32 = 434; // 106 * 1024 / 250 = 434.176
/// Leland `flag8thUp` `stemUpNW` (`-2`, negated to page +y) and
/// `flag8thDown` `stemDownSW` (`1`, negated to page -y).
const UP_HOOK: i32 = 8; // 2 * 1024 / 250 = 8.192
const DOWN_HOOK: i32 = -4; // -1 * 1024 / 250 = -4.096

/// One note in a one-measure treble score with an explicit stem direction.
fn page(
    duration: Duration,
    pitch: u8,
    tpc_value: i8,
    group: NoteHeadGroup,
    stem: StemDirection,
) -> DisplayList {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut note = Note::new(pitch, tpc_value);
    note.head_group = group;
    let note_id = score.add_note(note);
    let mut chord = Chord::default();
    chord.notes.push(note_id);
    chord.engraving.stem = stem;
    let mut rest = ChordRest::chord(duration);
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    Engraver::from_score(&score).expect("engrave").page(0)
}

fn note_y(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| match item.geometry {
            Geometry::Path { y, .. } => Some(y),
            _ => None,
        })
        .expect("a notehead")
}

fn note_glyph(list: &DisplayList) -> &'static str {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| list.glyph_name(item))
        .expect("a notehead glyph")
}

fn stem_rect(list: &DisplayList) -> (i32, i32) {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Stem)
        .and_then(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some((y, h)),
            _ => None,
        })
        .expect("a stem")
}

fn flag_y(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Flag)
        .and_then(|item| match item.geometry {
            Geometry::Glyph { y, .. } => Some(y),
            _ => None,
        })
        .expect("a flag")
}

#[test]
fn quarter_stem_uses_the_notehead_smufl_anchor() {
    // G4 is line 6: up stem length 14 qs = 3.5 sp (no shortening). The drawn
    // stem runs from the SMuFL anchor to the far end:
    // 3.5 - 40/250 = 3.34 sp = 3420 fixed units after rounding.
    let up = page(
        Duration::quarter(),
        67,
        tpc::G,
        NoteHeadGroup::Normal,
        StemDirection::Up,
    );
    assert_eq!(stem_rect(&up).1, 14 * 256 + UP_ANCHOR);
    assert_eq!(stem_rect(&up).1, 3420);
    // D5 is line 2: down stem length 3.5 sp; 3.5 - 42/250 = 3.332 sp.
    let down = page(
        Duration::quarter(),
        74,
        tpc::D,
        NoteHeadGroup::Normal,
        StemDirection::Down,
    );
    assert_eq!(stem_rect(&down).1, 14 * 256 - DOWN_ANCHOR);
    assert_eq!(stem_rect(&down).1, 3412);
}

#[test]
fn a_cross_head_uses_its_own_smufl_anchor() {
    // Cross head (`noteheadXBlack`) anchors are ±106 font units instead of
    // +40/-42: 3.5 - 106/250 = 3.076 sp = 3150 fixed units in both directions.
    let up = page(
        Duration::quarter(),
        67,
        tpc::G,
        NoteHeadGroup::Cross,
        StemDirection::Up,
    );
    assert_eq!(note_glyph(&up), "noteheadXBlack");
    assert_eq!(stem_rect(&up).1, 14 * 256 - CROSS_ANCHOR);
    assert_eq!(stem_rect(&up).1, 3150);
    let down = page(
        Duration::quarter(),
        74,
        tpc::D,
        NoteHeadGroup::Cross,
        StemDirection::Down,
    );
    assert_eq!(note_glyph(&down), "noteheadXBlack");
    assert_eq!(stem_rect(&down).1, 14 * 256 - CROSS_ANCHOR);
    assert_eq!(stem_rect(&down).1, 3150);
}

#[test]
fn hooked_eighth_middle_line_adds_the_hook_anchor() {
    // B4 is the middle line (line 4). A traditional hook is not beamed and
    // `maxReduction` caps it at one quarter space (`stemlayout.cpp:390-391`):
    // 13 qs = 3.25 sp = 3328 fixed. The up hook anchor is +2 font units in
    // page y (+8 fixed), the down hook anchor -1 (-4 fixed), shortening the
    // drawn stem to 3.25 - 0.16 - 0.008 = 3.082 sp and
    // 3.25 - 0.168 - 0.004 = 3.078 sp.
    let up = page(
        Duration::eighth(),
        71,
        tpc::B,
        NoteHeadGroup::Normal,
        StemDirection::Up,
    );
    let ny = note_y(&up);
    let (stem_top, height) = stem_rect(&up);
    assert_eq!(height, 3328 - 164 - UP_HOOK);
    assert_eq!(height, 3156);
    // `Stem::flagPosition` (`dom/stem.cpp:75-78`) keeps the flag origin at the
    // unadjusted length: `note_y - length`, while the stem tip moves by the
    // hook anchor.
    assert_eq!(flag_y(&up), ny - 3328);
    assert_eq!(stem_top, ny - 3328 + UP_HOOK);

    let down = page(
        Duration::eighth(),
        71,
        tpc::B,
        NoteHeadGroup::Normal,
        StemDirection::Down,
    );
    let ny = note_y(&down);
    let (stem_top, height) = stem_rect(&down);
    assert_eq!(height, 3328 - DOWN_ANCHOR + DOWN_HOOK);
    assert_eq!(height, 3152);
    assert_eq!(flag_y(&down), ny + 3328);
    assert_eq!(stem_top, ny + DOWN_ANCHOR);
    assert_eq!(stem_top + height, ny + 3328 + DOWN_HOOK);
}

#[test]
fn hooked_eighth_outside_the_staff_adds_the_hook_anchor() {
    // A3 (line 12, two ledger lines below) with an up stem reaches the middle
    // line: length 16 qs = 4 sp = 4096 fixed, hook anchor +8:
    // 4 - 0.16 - 0.008 = 3.832 sp = 3924 fixed.
    let up = page(
        Duration::eighth(),
        57,
        tpc::A,
        NoteHeadGroup::Normal,
        StemDirection::Up,
    );
    let ny = note_y(&up);
    assert_eq!(stem_rect(&up).1, 4096 - 164 - UP_HOOK);
    assert_eq!(stem_rect(&up).1, 3924);
    assert_eq!(flag_y(&up), ny - 4096);
    // A5 (line -2, on the first ledger line above) with a down stem keeps
    // 3.5 sp = 3584 fixed; hook anchor -4:
    // 3.5 - 0.168 - 0.004 = 3.328 sp = 3408 fixed.
    let down = page(
        Duration::eighth(),
        81,
        tpc::A,
        NoteHeadGroup::Normal,
        StemDirection::Down,
    );
    let ny = note_y(&down);
    assert_eq!(stem_rect(&down).1, 3584 - DOWN_ANCHOR + DOWN_HOOK);
    assert_eq!(stem_rect(&down).1, 3408);
    assert_eq!(flag_y(&down), ny + 3584);
}
