// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS
// FOR A PARTICULAR PURPOSE. See the GNU General Public License for more
// details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! A `.mscx` `<offset x y/>` on a direction replaces the style position and
//! is measured by autoplace.
//!
//! MuseScore 4.7.4: `TextBase::getPropertyStyle` maps `Pid::OFFSET` to
//! `dynamicsPos*`, `expressionPos*`, `staffTextPos*`, `systemTextPos*`,
//! `tempoPos*` or `rehearsalMarkPos*` (`dom/textbase.cpp:2970-2982`), and the
//! reader marks an explicit property UNSTYLED (`rw/read400/tread.cpp:329-334`).
//! `TextLayout::layoutBaseTextBase` starts at the staff top, or at the staff
//! bottom for a below item (`rendering/score/textlayout.cpp:34-46`), and
//! `Autoplace::autoplaceSegmentElement` measures the shape including that
//! offset (`rendering/score/autoplace.cpp:76-120`).
//!
//! Reference values in the comments are the MuseScore 4.7.4 render of the
//! witness `off.mscx` (ink in staff spaces from the staff top line, read from
//! the SVG): a below offset counts from the bottom line, hence 10 sp for
//! `<offset y="6"/>`.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Harmony, Measure, Note, Part, Placement, RehearsalMark, Score, Segment, SegmentItem,
    SegmentType, Staff, StaffText, SystemText, Tempo, TimeSig, Track, UserOffset,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec, SP};

fn score_with(annotation: Annotation, offset: Option<UserOffset>, pitch: u8, tpc: i8) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(pitch, tpc));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    segment.add_annotation(track, annotation);
    if offset.is_some() {
        segment.annotations.last_mut().expect("annotation").offset = offset;
    }
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn page(score: &Score) -> scoretk_engrave::DisplayList {
    Engraver::new(score, PageSpec::default())
        .expect("engrave")
        .page(0)
}

fn staff_top(list: &scoretk_engrave::DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| item.bbox(list))
        .map(|box_| (box_.1 + box_.3) / 2)
        .min()
        .expect("staff lines")
}

fn bbox(list: &scoretk_engrave::DisplayList, kind: ItemKind) -> (i32, i32, i32, i32) {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(list))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("item of kind")
}

fn dynamic_origin(score: &Score) -> (i32, i32) {
    let list = page(score);
    let item = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Dynamic)
        .expect("dynamic");
    item.origin()
}

/// Baseline of the first text item of `kind`, relative to the staff top.
fn text_baseline(list: &scoretk_engrave::DisplayList, kind: ItemKind) -> i32 {
    let baseline = list
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .map(|item| item.origin().1)
        .next()
        .expect("text item");
    baseline - staff_top(list)
}

#[test]
fn dynamic_offset_replaces_the_style_position_and_precedes_autoplace() {
    // MuseScore witness: p above <offset x="0" y="-4"/> has ink
    // y -5.111..-3.311 sp (baseline -4 sp); an above dynamic without offset
    // sits at -2.282..-0.482 sp after autoplace.
    let mut above = Dynamic::new("p");
    above.placement = Placement::Above;
    let base = dynamic_origin(&score_with(
        Annotation::Dynamic(above.clone()),
        Some(UserOffset { x: 0.0, y: -4.0 }),
        67,
        15,
    ));
    let list = page(&score_with(
        Annotation::Dynamic(above),
        Some(UserOffset { x: 0.0, y: -4.0 }),
        67,
        15,
    ));
    assert_eq!(
        base.1 - staff_top(&list),
        -4 * SP,
        "the explicit y -4 replaces dynamicsPosAbove -1 sp"
    );

    // x is a translation from the style's zero: -2 sp moves the glyph left.
    let moved = dynamic_origin(&score_with(
        Annotation::Dynamic(Dynamic {
            placement: Placement::Above,
            ..Dynamic::new("p")
        }),
        Some(UserOffset { x: -2.0, y: -4.0 }),
        67,
        15,
    ));
    assert_eq!(moved.0 - base.0, -2 * SP);

    // Below: <offset y="6"/> is from the staff bottom line (4 sp), so the
    // baseline is 10 sp; MuseScore f ink is 8.263..10.835 sp.
    let below = dynamic_origin(&score_with(
        Annotation::Dynamic(Dynamic::new("f")),
        Some(UserOffset { x: 0.0, y: 6.0 }),
        67,
        15,
    ));
    let below_list = page(&score_with(
        Annotation::Dynamic(Dynamic::new("f")),
        Some(UserOffset { x: 0.0, y: 6.0 }),
        67,
        15,
    ));
    assert_eq!(
        below.1 - staff_top(&below_list),
        10 * SP,
        "staff height 4 sp + explicit y 6 sp replaces dynamicsPosBelow 2 sp"
    );
}

#[test]
fn dynamic_offset_is_part_of_the_autoplace_shape() {
    // Witness: pp above with <offset y="1.5"/> over an F5 on the top line.
    // The offset would push its baseline to +1.5 sp into the note; MuseScore
    // autoplaces it to ink -2.797..-0.996 sp, clearing the notehead by 0.5 sp.
    let mut pp = Dynamic::new("pp");
    pp.placement = Placement::Above;
    let list = page(&score_with(
        Annotation::Dynamic(pp),
        Some(UserOffset { x: 0.0, y: 1.5 }),
        77,
        13,
    ));
    let dyn_box = bbox(&list, ItemKind::Dynamic);
    let note_top = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list))
        .map(|box_| box_.1)
        .min()
        .expect("notehead");
    assert!(
        dyn_box.3 <= note_top - SP / 2,
        "offset included in the shape must be pushed clear of the note: \
         dynamic={dyn_box:?} note top={note_top}"
    );
    let top_relative = dyn_box.1 - staff_top(&list);
    assert!(
        (-3 * SP..=-SP).contains(&top_relative),
        "MuseScore places this pp at ink top -2.797 sp, got {top_relative}"
    );
}

#[test]
fn staff_text_offset_replaces_staff_text_pos() {
    // Witness StaffText above <offset x="1.5" y="-3.5"/>: MuseScore ink
    // y -5.026..-3.397 sp (baseline -3.5 sp), replacing staffTextPosAbove -1.
    let make = |x: f64| {
        score_with(
            Annotation::StaffText(StaffText::new("Staff")),
            Some(UserOffset { x, y: -3.5 }),
            67,
            15,
        )
    };
    let list = page(&make(1.5));
    assert_eq!(text_baseline(&list, ItemKind::StaffText), -7 * SP / 2);
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::StaffText).0 - bbox(&shifted, ItemKind::StaffText).0,
        SP * 3 / 2,
        "x is applied as +1.5 sp"
    );
}

#[test]
fn expression_offset_replaces_expression_pos() {
    // Witness Expression above <offset x="1" y="-4.5"/>: MuseScore ink
    // y -6.054..-4.426 sp (baseline -4.5 sp), replacing expressionPosAbove
    // -1.5 sp.
    let make = |x: f64| {
        score_with(
            Annotation::Expression(StaffText::new("dolce")),
            Some(UserOffset { x, y: -4.5 }),
            67,
            15,
        )
    };
    let list = page(&make(1.0));
    assert_eq!(text_baseline(&list, ItemKind::StaffText), -9 * SP / 2);
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::StaffText).0 - bbox(&shifted, ItemKind::StaffText).0,
        SP,
        "x is applied as +1 sp"
    );
}

#[test]
fn system_text_offset_replaces_system_text_pos() {
    // Witness SystemText above <offset x="1" y="-5"/>: MuseScore ink
    // y -6.483..-4.940 sp (baseline -5 sp), replacing systemTextPosAbove -2.
    let make = |x: f64| {
        score_with(
            Annotation::SystemText(SystemText::new("Slow")),
            Some(UserOffset { x, y: -5.0 }),
            67,
            15,
        )
    };
    let list = page(&make(1.0));
    assert_eq!(text_baseline(&list, ItemKind::StaffText), -5 * SP);
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::StaffText).0 - bbox(&shifted, ItemKind::StaffText).0,
        SP,
        "x is applied as +1 sp"
    );
}

#[test]
fn rehearsal_mark_offset_replaces_rehearsal_mark_pos() {
    // Witness RehearsalMark above <offset x="1.5" y="-4"/>: MuseScore frame
    // y -6.740..-3.311 sp (baseline -4 sp), replacing rehearsalMarkPosAbove
    // -2 sp.
    let make = |x: f64| {
        score_with(
            Annotation::RehearsalMark(RehearsalMark::new("A")),
            Some(UserOffset { x, y: -4.0 }),
            67,
            15,
        )
    };
    let list = page(&make(1.5));
    assert_eq!(text_baseline(&list, ItemKind::RehearsalMark), -4 * SP);
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::RehearsalMark).0 - bbox(&shifted, ItemKind::RehearsalMark).0,
        SP * 3 / 2,
        "x is applied as +1.5 sp"
    );
}

#[test]
fn tempo_offset_replaces_tempo_pos() {
    // Witness Tempo above <offset x="-3.5" y="-3.2"/>: MuseScore ink
    // y -5.540..-2.968 sp (baseline -3.2 sp), replacing tempoPosAbove -2 sp.
    let make = |x: f64| {
        score_with(
            Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 72")),
            Some(UserOffset { x, y: -3.2 }),
            67,
            15,
        )
    };
    let list = page(&make(-3.5));
    assert_eq!(
        text_baseline(&list, ItemKind::Tempo),
        (-3.2 * f64::from(SP)).round() as i32
    );
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::Tempo).0 - bbox(&shifted, ItemKind::Tempo).0,
        -7 * SP / 2,
        "x is applied as -3.5 sp"
    );
}

#[test]
fn harmony_offset_replaces_the_style_position() {
    // Harmony is a TextBase as well: a file offset replaces the style position
    // (grid chord-names lines carry no offset and stay unchanged).
    let make = |x: f64| {
        score_with(
            Annotation::Harmony(Harmony::new("Cm7")),
            Some(UserOffset { x, y: -3.0 }),
            67,
            15,
        )
    };
    let list = page(&make(1.0));
    assert_eq!(text_baseline(&list, ItemKind::Harmony), -3 * SP);
    let shifted = page(&make(0.0));
    assert_eq!(
        bbox(&list, ItemKind::Harmony).0 - bbox(&shifted, ItemKind::Harmony).0,
        SP,
        "x is applied as +1 sp"
    );
}

#[test]
fn tempo_beside_an_offset_rehearsal_mark_reads_the_mark_position() {
    // Witness M3: mark B <offset x="-1" y="-3"/> and a tempo <offset y="-3"/>
    // on the same segment. MuseScore places tempo ink at x 68.134 sp, right
    // of the mark's frame right edge 67.620 sp (+0.5 sp gap), both on baseline
    // -3 sp: `layoutTempoText` reads the mark bbox translated by its pos with
    // the user offset included (`tlayout.cpp:5580-5598`).
    let mut score = score_with(
        Annotation::RehearsalMark(RehearsalMark::new("B")),
        Some(UserOffset { x: -1.0, y: -3.0 }),
        67,
        15,
    );
    let track = Track::from_raw(0);
    if let Some(segment) = score.measures[0]
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
    {
        segment.add_annotation(
            track,
            Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 100")),
        );
        segment.annotations.last_mut().expect("tempo").offset =
            Some(UserOffset { x: 0.0, y: -3.0 });
    }
    let list = page(&score);
    let mark = bbox(&list, ItemKind::RehearsalMark);
    let tempo = bbox(&list, ItemKind::Tempo);
    assert!(
        tempo.0 > mark.2,
        "tempo must sit right of the offset mark: mark={mark:?} tempo={tempo:?}"
    );
    assert_eq!(text_baseline(&list, ItemKind::Tempo), -3 * SP);
    assert_eq!(text_baseline(&list, ItemKind::RehearsalMark), -3 * SP);
}
