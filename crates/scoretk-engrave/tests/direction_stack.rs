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

//! Stacking order of segment annotations above the staff: MuseScore lays out
//! and autoplaces dynamics first, then tempo, then rehearsal marks, and each
//! shape joins the staff skyline the next one is placed against.
//!
//! Sources: `SystemLayout::layoutSystemElements` calls
//! `layoutDynamicExpressionAndHairpins` (`systemlayout.cpp:1276`), which
//! autoplaces every dynamic (`:985-1000`), before tempo (`:1345-1350`) and
//! rehearsal marks (`:1361-1363`); `Autoplace::autoplaceSegmentElement`
//! (`autoplace.cpp:39-115`) reads and then extends the staff skyline.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Measure, Note, Part, RehearsalMark, Score, Segment, SegmentItem, SegmentType, Staff, Tempo,
    Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

type Box = (i32, i32, i32, i32);

#[derive(Clone, Copy)]
enum Direction {
    RehearsalMark,
    Tempo,
    Dynamic,
}

fn bbox_of(items: impl Iterator<Item = Box>) -> Box {
    let mut result = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (x0, y0, x1, y1) in items {
        result.0 = result.0.min(x0);
        result.1 = result.1.min(y0);
        result.2 = result.2.max(x1);
        result.3 = result.3.max(y1);
    }
    result
}

fn bounds(list: &DisplayList, kind: ItemKind) -> Box {
    bbox_of(
        list.items
            .iter()
            .filter(|item| item.kind == kind)
            .filter_map(|item| item.bbox(list)),
    )
}

fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

/// One vocal measure whose annotations are added in the given source order.
/// A vocal staff forces an `mp` dynamic above the staff (`dom/dynamic.cpp`
/// placement(), `dynamicsHairpinsAboveForVocalStaves`).
fn one_measure_score(directions: &[Direction]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Soprano", "S."));
    score.add_staff_with(part, Staff::new(part));
    score.parts[0].instrument.id = "voice.soprano".into();
    score.engraving.style.dynamics_above_vocal_staves = true;
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut chord_rest = ChordRest::chord(Duration::whole());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    for direction in directions {
        segment.add_annotation(
            track,
            match direction {
                Direction::RehearsalMark => {
                    Annotation::RehearsalMark(RehearsalMark::new("Refrain 1"))
                }
                Direction::Tempo => {
                    Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 100"))
                }
                Direction::Dynamic => Annotation::Dynamic(Dynamic::new("mp")),
            },
        );
    }
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn a_vocal_dynamic_stays_between_the_staff_and_a_framed_rehearsal_mark() {
    // Source order puts the mark first, as in the witness measure 9.
    let score = one_measure_score(&[Direction::RehearsalMark, Direction::Dynamic]);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let dynamic = bounds(&page, ItemKind::Dynamic);
    let mark = bounds(&page, ItemKind::RehearsalMark);
    let top = staff_top(&page);
    assert!(
        dynamic.3 <= top,
        "the dynamic must sit above the staff: dynamic {dynamic:?}, staff top {top}"
    );
    assert!(
        mark.3 <= dynamic.1,
        "the framed mark must be stacked above the dynamic, not below it: \
         dynamic {dynamic:?}, mark {mark:?}"
    );
}

#[test]
fn a_vocal_dynamic_stays_between_the_staff_and_a_tempo() {
    // Source order puts the tempo first: autoplace order must still place the
    // dynamic against the staff and the tempo above it.
    let score = one_measure_score(&[Direction::Tempo, Direction::Dynamic]);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let dynamic = bounds(&page, ItemKind::Dynamic);
    let tempo = bounds(&page, ItemKind::Tempo);
    let top = staff_top(&page);
    assert!(
        dynamic.3 <= top,
        "the dynamic must sit above the staff: dynamic {dynamic:?}, staff top {top}"
    );
    assert!(
        tempo.3 <= dynamic.1,
        "the tempo must be stacked above the dynamic: dynamic {dynamic:?}, tempo {tempo:?}"
    );
}

#[test]
fn a_tempo_stacks_above_a_dynamic_of_a_later_measure() {
    // Dynamics of the whole system are laid out before tempo
    // (`SystemLayout::layoutSystemElements`, `systemlayout.cpp:1276,
    // 1345-1350`), even when the tempo belongs to an earlier measure. Placing
    // the tempo in measure order pushed a later dynamic above it (Minuit
    // chrétien: `p` over "Andante").
    let mut score = one_measure_score(&[Direction::Tempo]);
    let track = Track::from_raw(0);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut chord_rest = ChordRest::chord(Duration::whole());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    segment.add_annotation(track, Annotation::Dynamic(Dynamic::new("p")));
    let mut measure = Measure::new(1, Fraction::new(4, 4), Fraction::new(4, 4));
    measure.add_segment(segment);
    score.add_measure(measure);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let dynamic = bounds(&page, ItemKind::Dynamic);
    // The metronome symbol may sit far left of the dynamic; every Tempo item
    // that does overlap it horizontally must clear it.
    for tempo in page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Tempo)
        .filter_map(|item| item.bbox(&page))
    {
        if tempo.0 < dynamic.2 && dynamic.0 < tempo.2 {
            assert!(
                tempo.3 <= dynamic.1,
                "the tempo must stack above the later dynamic: dynamic {dynamic:?}, tempo {tempo:?}"
            );
        }
    }
}
