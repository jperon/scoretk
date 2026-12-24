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

//! Rehearsal marks: the style's square frame is ink, and the framed shape is
//! what autoplace must clear of the measure number and the tempo of the same
//! segment.
//!
//! Sources: `styledef.cpp:1369-1379` (frame type, padding 0.5 sp, width
//! 0.16 sp, min distance 0.5 sp), `textbase.cpp:1837-1869` (frame = ink bbox
//! grown by padding + half the pen width, layout bbox grown by half the pen
//! width), `tdraw.cpp:1702-1725` (pen of width `frameWidth`, no brush) and
//! `autoplace.cpp:75-119` (minDistance above the north skyline of the whole
//! shape).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Dynamic, Fraction,
    Measure, Note, Part, RehearsalFrame, RehearsalMark, Score, Segment, SegmentItem, SegmentType,
    Staff, StyleSettings, Tempo, TimeSig, Track, UserOffset,
};
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

type Box = (i32, i32, i32, i32);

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

fn bounds(list: &DisplayList, kind: ItemKind) -> Vec<Box> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(list))
        .collect()
}

fn overlaps(a: Box, b: Box) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn one_measure_score(mark: RehearsalMark, tempo: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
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
    segment.add_annotation(track, Annotation::RehearsalMark(mark));
    if tempo {
        segment.add_annotation(
            track,
            Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 100")),
        );
    }
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn square_frame_uses_the_style_padding_and_width() {
    let mut score = one_measure_score(RehearsalMark::new("Refrain 1"), false);
    score
        .engraving
        .style
        .set_value("rehearsalMarkFramePadding", "0.5");
    score
        .engraving
        .style
        .set_value("rehearsalMarkFrameWidth", "0.16");
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);

    let strokes: Vec<&DisplayItem> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::RehearsalMark)
        .filter(|item| matches!(item.geometry, Geometry::Rect { .. }))
        .collect();
    assert_eq!(strokes.len(), 4, "a square frame is four strokes");
    let ink = bbox_of(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::RehearsalMark)
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    let frame = bbox_of(strokes.iter().filter_map(|item| item.bbox(&page)));
    // The mark text follows the lyric em (2064 at the default 1.75 mm
    // spatium) instead of the 14 pt style (2889), and the frame keeps its
    // proportion to the text: the style's 0.5 sp padding and 0.16 sp pen are
    // scaled by 2064/2889.
    let padding = ((SP / 2) as f64 * 2064.0 / 2889.0).round() as i32;
    let width = (((16 * SP) / 100) as f64 * 2064.0 / 2889.0).round() as i32;
    assert_eq!(frame.0, ink.0 - padding - width);
    assert_eq!(frame.1, ink.1 - padding - width);
    assert_eq!(frame.2, ink.2 + padding + width);
    assert_eq!(frame.3, ink.3 + padding + width);
    // `tdraw.cpp:1711`: the frame is a pen stroke, not a filled rectangle.
    assert!(strokes.iter().all(|item| match item.geometry {
        Geometry::Rect { w, h, .. } => w == width || h == width,
        _ => false,
    }));
}

#[test]
fn framed_mark_clears_the_measure_number_of_the_next_system() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::ZERO, Fraction::new(4, 4));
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
        if index == 1 {
            segment.add_annotation(
                track,
                Annotation::RehearsalMark(RehearsalMark::new("Couplet 1")),
            );
        }
        measure.add_segment(segment);
        if index == 0 {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let numbers = bounds(&page, ItemKind::Text);
    assert!(
        !numbers.is_empty(),
        "the second system carries a measure number"
    );
    for number in numbers {
        assert!(
            !overlaps(mark, number),
            "the framed rehearsal mark must clear the measure number: {mark:?} vs {number:?}"
        );
    }
}

#[test]
fn tempo_of_the_same_segment_sits_right_of_the_mark() {
    let score = one_measure_score(RehearsalMark::new("Intro"), true);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let tempo = bbox_of(bounds(&page, ItemKind::Tempo).into_iter());
    assert!(
        tempo.0 >= mark.2,
        "tempo must start to the right of the mark: {mark:?} vs {tempo:?}"
    );
    assert!(
        mark.1 < tempo.3 && tempo.1 < mark.3,
        "tempo and mark must share one line: {mark:?} vs {tempo:?}"
    );
}

#[test]
fn rehearsal_mark_keeps_visible_gap_from_same_segment_tempo() {
    let score = one_measure_score(RehearsalMark::new("Intro"), true);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let tempo = bbox_of(bounds(&page, ItemKind::Tempo).into_iter());
    let gap = tempo.0 - mark.2;
    assert!(
        gap >= SP / 4,
        "mark frame must keep a visible gap from the tempo: mark={mark:?} tempo={tempo:?} gap={gap}"
    );
}

#[test]
fn tempo_before_the_mark_of_the_same_segment_sits_right_of_it() {
    // The `.mscx` may list the tempo before the rehearsal mark in the same
    // segment. MuseScore finds the mark by segment, not by file order
    // (`TLayout::layoutTempoText`, tlayout.cpp:5580-5598, searches with
    // `s->findAnnotation(REHEARSAL_MARK, track)` and
    // `TEMPO_ALIGN_RIGHT_OF_REHEARSAL_MARK`), so the tempo must still land
    // to the right of the mark's box.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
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
    // Tempo first, mark second: the opposite of `one_measure_score`.
    segment.add_annotation(
        track,
        Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 100")),
    );
    segment.add_annotation(
        track,
        Annotation::RehearsalMark(RehearsalMark::new("Intro")),
    );
    measure.add_segment(segment);
    score.add_measure(measure);

    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let tempo = bbox_of(bounds(&page, ItemKind::Tempo).into_iter());
    assert!(
        tempo.0 >= mark.2,
        "tempo must start to the right of the mark: {mark:?} vs {tempo:?}"
    );
    assert!(
        mark.1 < tempo.3 && tempo.1 < mark.3,
        "tempo and mark must share one line: {mark:?} vs {tempo:?}"
    );
}

/// Two measures like the Adeste witness: a one-beat anacrusis carrying the
/// tempo, then the first full measure carrying the framed "Intro" mark.
fn pickup_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut pickup = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    pickup.add_segment(clef);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    segment.add_annotation(
        track,
        Annotation::Tempo(Tempo::new("<sym>metNoteQuarterUp</sym> = 110")),
    );
    pickup.add_segment(segment);
    score.add_measure(pickup);
    let mut measure = Measure::new(1, Fraction::new(1, 4), Fraction::new(4, 4));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
    );
    segment.add_annotation(
        track,
        Annotation::RehearsalMark(RehearsalMark::new("Intro")),
    );
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn tempo_of_the_pickup_stacks_below_the_mark_of_the_next_measure() {
    // The tempo of the anacrusis and the mark of the first full measure are
    // two segments: `TLayout::layoutTempoText` only moves a tempo beside a
    // mark of its own segment, so the mark is autoplaced after the tempo
    // (`systemlayout.cpp:1361-1363`) and sits above it, as in the Adeste PDF.
    let score = pickup_score();
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let tempo = bbox_of(bounds(&page, ItemKind::Tempo).into_iter());
    assert!(
        tempo.0 < mark.2 && mark.0 < tempo.2,
        "tempo and mark share the measure's x range: {mark:?} vs {tempo:?}"
    );
    assert!(
        mark.3 <= tempo.1,
        "the mark must stack above the tempo, not sit beside it: {mark:?} vs {tempo:?}"
    );
}

#[test]
fn no_frame_when_the_mark_declines_it() {
    let mut mark = RehearsalMark::new("A");
    mark.frame = RehearsalFrame::NoFrame;
    let score = one_measure_score(mark, false);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    assert!(
        !page
            .items
            .iter()
            .any(|item| item.kind == ItemKind::RehearsalMark
                && matches!(item.geometry, Geometry::Rect { .. })),
        "a mark with no frame must draw text only"
    );
}

#[test]
fn a_wide_mark_stays_inside_a_narrow_page() {
    // "Strophe 2" is about 16 sp wide. On a 300 px page (7 px per staff space,
    // about 38 sp printable) a mark centred on the last beat of the measure
    // would pass the right edge. MuseScore clips at the page edge; the narrow
    // screen keeps the whole mark readable inside the printable area.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    for beat in 0..4 {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(Duration::quarter());
        chord_rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(beat, 4), 1);
        segment.set_element(track, SegmentItem::ChordRest(chord_rest));
        if beat == 3 {
            segment.add_annotation(
                track,
                Annotation::RehearsalMark(RehearsalMark::new("Strophe 2")),
            );
        }
        measure.add_segment(segment);
    }
    score.add_measure(measure);

    let spec = PageSpec::for_px(300, 400, 1.0);
    let engraver = Engraver::new(&score, spec.clone()).expect("engrave");
    let page = engraver.page(0);
    let mark = bbox_of(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::RehearsalMark)
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    let printable_right = spec.margin_left + spec.printable_width;
    assert!(
        mark.2 <= printable_right,
        "the mark must end inside the printable area: mark={mark:?} right={printable_right}"
    );
}

#[test]
fn a_wide_mark_at_a_system_start_stays_right_of_the_left_margin() {
    // "Strophe 1 - Tutti" is about 26 sp wide in the 14 pt bold style, with
    // the square frame of the default style. On a 300 px page (7 px per
    // staff space) a mark centred on the first segment of a system, carrying
    // the -3.7 sp user offset of the Veni witness, started left of the
    // printable area: the centring only knew the advance width and ran
    // before the frame and the user offset were applied. Neither the glyph
    // ink nor the frame may cross the left margin.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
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
    segment.add_annotation(
        track,
        Annotation::RehearsalMark(RehearsalMark::new("Strophe 1 - Tutti")),
    );
    segment.annotations.last_mut().expect("mark").offset = Some(UserOffset { x: -3.7, y: 0.0 });
    measure.add_segment(segment);
    score.add_measure(measure);

    let spec = PageSpec::for_px(300, 400, 1.0);
    let page = Engraver::new(&score, spec.clone())
        .expect("engrave")
        .page(0);
    let left = spec.margin_left;
    let marks: Vec<&DisplayItem> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::RehearsalMark)
        .collect();
    let ink = bbox_of(
        marks
            .iter()
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    let frame = bbox_of(
        marks
            .iter()
            .filter(|item| matches!(item.geometry, Geometry::Rect { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    assert!(
        ink.0 >= left,
        "the mark's ink must start right of the left margin: ink={ink:?} left={left}"
    );
    assert!(
        frame.0 >= left,
        "the mark's frame must start right of the left margin: frame={frame:?} left={left}"
    );
}

#[test]
fn rehearsal_mark_clears_mmrest_number() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    for measure_index in 0..4 {
        let mut measure = Measure::new(
            measure_index,
            Fraction::new(measure_index as i64, 1),
            Fraction::new(4, 4),
        );
        if measure_index == 0 {
            measure.multi_measure_rest = Some(4);
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            segment.set_element(
                track,
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            segment.add_annotation(
                track,
                Annotation::RehearsalMark(RehearsalMark::new("Strophe 3")),
            );
            measure.add_segment(segment);
        } else {
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
            segment.set_element(
                track,
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            measure.add_segment(segment);
        }
        score.add_measure(measure);
    }

    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let numbers: Vec<Box> = bounds(&page, ItemKind::TimeSig);
    assert!(!numbers.is_empty(), "the mmRest number must be drawn");
    for number in &numbers {
        let gap_x = if mark.2 <= number.0 {
            number.0 - mark.2
        } else if number.2 <= mark.0 {
            mark.0 - number.2
        } else {
            0
        };
        let gap_y = if mark.3 <= number.1 {
            number.1 - mark.3
        } else if number.3 <= mark.1 {
            mark.1 - number.3
        } else {
            0
        };
        let gap = gap_x.max(gap_y);
        assert!(
            !overlaps(mark, *number) && gap >= SP / 8,
            "rehearsal mark must keep clear of the mmRest number: mark={mark:?} number={number:?} gap={gap}"
        );
    }
}

#[test]
fn rehearsal_mark_on_last_visible_staff_clears_upper_system_dynamic() {
    // 3 staves, only the last has content (other staves hidden as empty).
    let mut score = Score::new();
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    score.add_staff_with(part, Staff::new(part));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(2 * 4); // 3rd staff, voice 0
    for i in 0..6 {
        let mut measure = Measure::new(i, Fraction::new(i as i64, 1), Fraction::new(4, 4));
        if i == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        if i == 3 {
            measure.multi_measure_rest = Some(3);
            seg.set_element(
                track,
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            seg.add_annotation(
                track,
                Annotation::RehearsalMark(RehearsalMark::new("Couplet 4")),
            );
        } else {
            let note = score.add_note(Note::new(43, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::whole());
            cr.kind = ChordRestKind::Chord(chord);
            seg.set_element(track, SegmentItem::ChordRest(cr));
            if i == 1 {
                seg.add_annotation(track, Annotation::Dynamic(Dynamic::new("mf")));
            }
        }
        measure.add_segment(seg);
        score.add_measure(measure);
    }

    let mut spec = PageSpec::from_score(&score);
    spec.printable_width = 50 * SP;
    let engraver = Engraver::new(&score, spec).expect("engrave");
    let page = engraver.page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let dynamics: Vec<Box> = bounds(&page, ItemKind::Dynamic);
    assert!(!dynamics.is_empty(), "dynamic must be drawn");
    for dyn_box in &dynamics {
        let gap = if mark.1 >= dyn_box.3 {
            mark.1 - dyn_box.3
        } else if dyn_box.1 >= mark.3 {
            dyn_box.1 - mark.3
        } else {
            0
        };
        assert!(
            !overlaps(mark, *dyn_box),
            "rehearsal mark must not overlap upper-system dynamic: mark={mark:?} dyn={dyn_box:?} gap={gap}"
        );
    }
}

#[test]
fn rehearsal_mark_above_lower_system_clears_ink_below_upper_system() {
    // Upper system: a low note with a dynamic below staff.
    // Lower system: an mmRest whose number sits above the staff and a
    // rehearsal mark on the same measure. The mark is pushed up by the number,
    // so the inter-system gap must grow to keep the mark clear of the upper
    // system's dynamic.
    let mut score = Score::new();
    let part = score.add_part(Part::new("P", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    for i in 0..6 {
        let mut measure = Measure::new(i, Fraction::new(i as i64, 1), Fraction::new(4, 4));
        if i == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        if i == 3 {
            measure.multi_measure_rest = Some(3);
            seg.set_element(
                track,
                SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
            );
            seg.add_annotation(
                track,
                Annotation::RehearsalMark(RehearsalMark::new("Couplet 4")),
            );
        } else {
            let note = score.add_note(Note::new(43, 14)); // low G below staff
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::whole());
            cr.kind = ChordRestKind::Chord(chord);
            seg.set_element(track, SegmentItem::ChordRest(cr));
            if i == 1 {
                seg.add_annotation(track, Annotation::Dynamic(Dynamic::new("mf")));
            }
        }
        measure.add_segment(seg);
        score.add_measure(measure);
    }

    let mut spec = PageSpec::from_score(&score);
    spec.printable_width = 50 * SP;
    let engraver = Engraver::new(&score, spec).expect("engrave");
    let page = engraver.page(0);
    let mark = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let dynamics: Vec<Box> = bounds(&page, ItemKind::Dynamic);
    assert!(!dynamics.is_empty(), "dynamic must be drawn");
    for dyn_box in &dynamics {
        let gap = if mark.1 >= dyn_box.3 {
            mark.1 - dyn_box.3
        } else if dyn_box.1 >= mark.3 {
            dyn_box.1 - mark.3
        } else {
            0
        };
        assert!(
            !overlaps(mark, *dyn_box),
            "rehearsal mark must not overlap upper-system dynamic: mark={mark:?} dyn={dyn_box:?} gap={gap}"
        );
    }
}

/// A two-measure score with a repeated chord/rest per measure and a mark on
/// the first segment of the requested measure.
fn mark_on_measure(measure_index: usize, mark: RehearsalMark, breaks: &[usize]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    for index in 0..=measure_index {
        let start = Fraction::from_integer(index as i64);
        let mut measure = Measure::new(index, start, Fraction::new(4, 4));
        if index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
            clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
            measure.add_segment(clef);
        }
        let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
        segment.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        if index == measure_index {
            segment.add_annotation(track, Annotation::RehearsalMark(mark.clone()));
        }
        measure.add_segment(segment);
        if breaks.contains(&index) {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    score
}

#[test]
fn rounded_frame_of_legacy_marks_uses_cubic_corners() {
    // `legacy-style-defaults-v{1,2,3}.mss:738` write raw `frameRound` 20,
    // converted by `CompatUtils::convertPre470FrameRadius` to 0.4031746 sp
    // (`style_legacy.rs`); v302 writes 0 (`legacy-style-defaults-v302.mss:841`).
    let legacy = StyleSettings::for_msc_version(301);
    assert!(
        (legacy.rehearsal_mark_frame_round_sp - StyleSettings::convert_pre470_frame_radius(20.0))
            .abs()
            < 1e-9
    );
    assert!((legacy.rehearsal_mark_frame_round_sp - 0.403_174_6).abs() < 1e-6);
    assert_eq!(
        StyleSettings::for_msc_version(302).rehearsal_mark_frame_round_sp,
        0.0
    );
    assert_eq!(
        StyleSettings::for_version(4).rehearsal_mark_frame_round_sp,
        0.0
    );

    let mut score = one_measure_score(RehearsalMark::new("Refrain 1"), false);
    score
        .engraving
        .style
        .set_value("rehearsalMarkFrameRound", "0.4");
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let frames: Vec<&DisplayItem> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::RehearsalMark)
        .filter(|item| matches!(item.geometry, Geometry::Curve(_) | Geometry::Rect { .. }))
        .collect();
    assert_eq!(
        frames
            .iter()
            .filter(|item| matches!(item.geometry, Geometry::Curve(_)))
            .count(),
        4,
        "four rounded corners are filled cubic corner strokes"
    );
    let ink = bbox_of(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::RehearsalMark)
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    let frame = bbox_of(frames.iter().filter_map(|item| item.bbox(&page)));
    let padding = ((SP / 2) as f64 * 2064.0 / 2889.0).round() as i32;
    let width = (((16 * SP) / 100) as f64 * 2064.0 / 2889.0).round() as i32;
    assert_eq!(frame.0, ink.0 - padding - width);
    assert_eq!(frame.1, ink.1 - padding - width);
    assert_eq!(frame.2, ink.2 + padding + width);
    assert_eq!(frame.3, ink.3 + padding + width);
}

#[test]
fn circle_frame_is_drawn_as_an_outlined_ring() {
    let mut mark = RehearsalMark::new("A");
    mark.frame = RehearsalFrame::Circle;
    let score = one_measure_score(mark, false);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let frame_items: Vec<&DisplayItem> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::RehearsalMark)
        .filter(|item| matches!(item.geometry, Geometry::Curve(_)))
        .collect();
    assert!(!frame_items.is_empty(), "circle frame is drawn");
    let frame = bbox_of(frame_items.iter().filter_map(|item| item.bbox(&page)));
    let ink = bbox_of(
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::RehearsalMark)
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .filter_map(|item| item.bbox(&page)),
    );
    assert!(frame.0 < ink.0 && frame.1 < ink.1 && frame.2 > ink.2 && frame.3 > ink.3);
    assert!(
        (frame.3 - frame.1 - (frame.2 - frame.0)).abs() <= 4,
        "circle frame is square"
    );
}

#[test]
fn mark_at_the_start_of_an_interior_measure_centres_on_the_bar_line() {
    // Measure 1 is not the first in its system: `TLayout::layoutRehearsalMark`
    // (`tlayout.cpp:4474-4479`) aligns it with the measure start (the bar
    // line), not with the first chord's x after `barNoteDistance`.
    let mark = RehearsalMark::new("1");
    let score = mark_on_measure(1, mark, &[]);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let frame = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let centre = (frame.0 + frame.2) / 2;
    let bars = bounds(&page, ItemKind::BarLine);
    let start = bars.iter().map(|b| b.2).min().expect("bar line");
    assert!(
        (centre - start).abs() <= SP / 4,
        "mark centre {centre} vs measure start {start}"
    );
}

#[test]
fn mark_at_a_system_start_aligns_after_the_header() {
    // Measure 1 opens the second system with a generated clef (and the time
    // signature written on it): the mark starts at the right edge of the last
    // header element (`tlayout.cpp:4482-4493`).
    let mut score = mark_on_measure(1, RehearsalMark::new("A"), &[0]);
    let track = Track::from_raw(0);
    let m = &mut score.measures[1];
    let mut time = Segment::new(SegmentType::TimeSig, m.start_tick, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    m.segments.insert(0, time);
    let page = Engraver::new(&score, PageSpec::from_score(&score))
        .expect("engrave")
        .page(0);
    let frame = bbox_of(bounds(&page, ItemKind::RehearsalMark).into_iter());
    let centre = (frame.0 + frame.2) / 2;
    // The courtesy time signature at the end of measure 0 is also an
    // `ItemKind::TimeSig`; the system header is the leftmost one.
    let header_right = bounds(&page, ItemKind::TimeSig)
        .into_iter()
        .map(|b| b.2)
        .min()
        .expect("time signature");
    let first_rest = bounds(&page, ItemKind::Rest)
        .into_iter()
        .filter(|b| b.0 > header_right)
        .map(|b| b.0)
        .min()
        .expect("first rest");
    assert!(
        (centre - header_right).abs() <= SP / 4,
        "mark centre {centre} vs header right {header_right}"
    );
    assert!(centre < first_rest, "mark sits before the first beat");
}
