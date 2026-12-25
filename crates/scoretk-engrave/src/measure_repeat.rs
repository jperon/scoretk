// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/tlayout.cpp:3818-3903, 3890-3900` et
// `engraving/rendering/score/measurelayout.cpp:1473-1514` de MuseScore Studio,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! One-measure repeats (`Measure::measure_repeat`, count 1).
//!
//! The model keeps the copied source content (`read/measure_repeat.rs:80-153`:
//! chords/rests, annotations on chord/rest segments, and spanners entirely
//! inside the source measure). MuseScore instead draws a `MeasureRepeat`
//! (a `Rest` with `DurationType::V_MEASURE`) at the measure rest position:
//! `TLayout::layoutMeasureRepeat` (`tlayout.cpp:3818-3903`) fixes the glyph
//! (`repeat1Bar`) and its vertical origin, and
//! `MeasureLayout::layoutMeasureElements` (`measurelayout.cpp:1473-1514`)
//! centres a one-measure repeat in the free space of the measure, like a
//! full-measure rest.
//!
//! Count 2 and 4 repeats are deliberately not handled: they keep the previous
//! behaviour (the copied content is engraved, and `omitted_elements` reports
//! the unengraved `measure-repeat`).

use scoretk_core::model::{Annotation, Measure, Score, Spanner, Tick};
use scoretk_smufl::{glyph, units_to_fixed};

use crate::atoms::{Atom, AtomKind};
use crate::display::{DisplayList, ItemKind};
use crate::identity::NoteIdentity;
use crate::style::SP;

/// SMuFL name of the one-bar repeat sign (`tlayout.cpp:3849`).
pub(crate) const GLYPH: &str = "repeat1Bar";

/// Whether one engraved staff must be replaced by the one-bar repeat sign.
///
/// `MeasureRepeat::setNumMeasures` / `subtype()` select the glyph by
/// `numMeasures` (`tlayout.cpp:3846-3886`); only `count == 1` is handled here.
/// The mark names the staff that repeats (`MeasureRepeatMark::staff`).
pub(crate) fn is_one_bar_repeat(score: &Score, measure_index: usize, staff_index: usize) -> bool {
    score
        .measures
        .get(measure_index)
        .and_then(|measure| measure.measure_repeat)
        .is_some_and(|mark| mark.count == 1 && mark.staff.index() == staff_index)
}

/// The synthetic atom that represents a one-bar repeat in the measure.
///
/// It is a `Rest`-like measure event for vertical placement; `AtomKind::
/// MeasureRepeat` keeps it out of the rest collision pass because it is the
/// only event of its staff in the measure.
pub(crate) fn atom(
    measure: &Measure,
    ordinal: usize,
    staff_index: usize,
    segment: u16,
    x: i32,
    ticks: i32,
) -> Atom {
    let mut sign = Atom::at_segment(x, AtomKind::MeasureRepeat, segment);
    sign.measure = measure.number;
    sign.tick = 0;
    sign.ticks = ticks;
    sign.id = NoteIdentity::note(ordinal, staff_index as u32, 0, 0, 0);
    sign
}

/// Vertical origin of the `repeat1Bar` glyph, staff-local (top line = 0).
///
/// // Port of `TLayout::layoutMeasureRepeat` (`tlayout.cpp:3888-3898`):
/// `floor(staffType->middleLine() / 2.0) * lineDistance * spatium + offset`,
/// with `offset = (-bbox.top() - bbox.bottom()) / 2`. On a five-line staff
/// `StaffType::middleLine()` is `lines - 1 - stepOffset = 4`
/// (`stafftype.cpp:159-162`), `lineDistance` is 1 sp, so the origin is two
/// line distances below the top line plus the recentring offset. A glyph's
/// box in `scoretk-smufl` is `[left, bottom, right, top]` in y-up font units;
/// relative to the y-down glyph origin its top is `-top` and bottom is
/// `-bottom`, hence the offset is `(top + bottom) / 2`.
pub(crate) fn origin_y(staff_y: i32) -> i32 {
    let middle_line = 5 - 1;
    let line = middle_line / 2;
    let offset = glyph(GLYPH)
        .map(|glyph| (units_to_fixed(glyph.bbox[3]) + units_to_fixed(glyph.bbox[1])) / 2)
        .unwrap_or(0);
    staff_y + line * SP + offset
}

/// Draws the one-bar repeat sign centred in the measure's free space.
///
/// // Port of `MeasureLayout::layoutMeasureElements` (`measurelayout.cpp:1473-
/// 1479, 1501-1514`): a one-measure repeat is centred horizontally like a
/// full-measure rest (`crate::rests::full_rest_x`), from the right edge of
/// the header to the measure end.
pub(crate) fn place_sign(out: &mut DisplayList, header_end: i32, measure_end: i32, staff_y: i32) {
    let x = crate::rests::full_rest_x(header_end, measure_end, GLYPH);
    out.glyph(ItemKind::Rest, GLYPH, x, origin_y(staff_y));
}

/// Whether an annotation copied into a repeated measure must not be drawn.
///
/// The reader copies source annotations onto same-offset chord/rest segments
/// (`read/measure_repeat.rs:104-136`). A copy is an annotation equal
/// (`PartialEq`) to an annotation of the same staff at the same offset in the
/// previous measure. An annotation of the repeated measure itself (a new
/// rehearsal mark or tempo) differs and is kept.
pub(crate) fn annotation_is_copied(
    score: &Score,
    measure_index: usize,
    staff_index: usize,
    tick: Tick,
    annotation: &Annotation,
) -> bool {
    if !is_one_bar_repeat(score, measure_index, staff_index) {
        return false;
    }
    let Some(measure) = score.measures.get(measure_index) else {
        return false;
    };
    let Some(previous) = measure_index
        .checked_sub(1)
        .and_then(|index| score.measures.get(index))
    else {
        return false;
    };
    let offset = tick - measure.start_tick;
    previous
        .segments
        .iter()
        .filter(|segment| segment.tick - previous.start_tick == offset)
        .flat_map(|segment| &segment.annotations)
        .any(|entry| entry.track.staff().index() == staff_index && entry.annotation == *annotation)
}

/// Whether a spanner copied into a repeated measure must not be drawn.
///
/// The reader copies every spanner of the repeated staff lying entirely in
/// the source measure, shifted by the measure length
/// (`read/measure_repeat.rs:138-153`). A copy is a spanner entirely inside the
/// repeated measure whose twin, shifted back by the measure length, exists
/// in the previous measure.
pub(crate) fn spanner_is_copied(score: &Score, spanner: &Spanner) -> bool {
    let Some((measure_index, measure)) = score.measures.iter().enumerate().find(|(_, measure)| {
        spanner.start.tick >= measure.start_tick && spanner.start.tick < measure.end_tick()
    }) else {
        return false;
    };
    let staff_index = spanner.start.track.staff().index();
    if !is_one_bar_repeat(score, measure_index, staff_index) {
        return false;
    }
    if spanner.end.tick < measure.start_tick || spanner.end.tick > measure.end_tick() {
        return false;
    }
    let Some(previous) = measure_index
        .checked_sub(1)
        .and_then(|index| score.measures.get(index))
    else {
        return false;
    };
    let length = measure.end_tick() - measure.start_tick;
    let twin_start = spanner.start.tick - length;
    let twin_end = spanner.end.tick - length;
    if twin_start < previous.start_tick || twin_end > previous.end_tick() {
        return false;
    }
    let mut twin = spanner.clone();
    twin.start.tick = twin_start;
    twin.end.tick = twin_end;
    score.spanners.contains(&twin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    use scoretk_core::model::{
        Chord, ChordRest, ChordRestKind, Duration, Dynamic, Fraction, MeasureRepeatMark, Note,
        Part, RehearsalMark, Score, Segment, SegmentItem, SegmentType, Staff, StaffId, Track,
    };

    use crate::display::{Geometry, ItemKind};
    use crate::Engraver;

    fn note_score() -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        score
    }

    fn note(score: &mut Score, pitch: u8) -> SegmentItem {
        let id = score.add_note(Note::new(pitch, 14));
        let mut chord = Chord::default();
        chord.notes.push(id);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        SegmentItem::ChordRest(cr)
    }

    fn note_measure(score: &mut Score, index: usize, pitch: u8) -> &mut Measure {
        let tick = Fraction::new(index as i64, 4);
        let mut measure = Measure::new(index, tick, Fraction::new(1, 4));
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        let item = note(score, pitch);
        segment.set_element(Track::from_raw(0), item);
        measure.add_segment(segment);
        score.add_measure(measure);
        &mut score.measures[index]
    }

    fn staff_top(page: &DisplayList) -> i32 {
        page.items
            .iter()
            .filter(|item| item.kind == ItemKind::StaffLine)
            .filter_map(|item| match item.geometry {
                Geometry::Rect { y, .. } => Some(y),
                _ => None,
            })
            .min()
            .expect("staff lines")
            + crate::strokes::Strokes::default().staff_line_width / 2
    }

    fn sign_items(page: &DisplayList) -> Vec<&crate::DisplayItem> {
        page.items
            .iter()
            .filter(|item| page.glyph_name(item) == Some(GLYPH))
            .collect()
    }

    #[test]
    fn one_bar_repeat_draws_one_sign_and_no_notehead_in_its_measure() {
        let mut score = note_score();
        note_measure(&mut score, 0, 64);
        note_measure(&mut score, 1, 67);
        score.measures[1].measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });
        let page = Engraver::from_score(&score).expect("engraving").page(0);
        assert_eq!(sign_items(&page).len(), 1, "one repeat sign");
        let heads = page.count(ItemKind::Notehead);
        assert_eq!(heads, 1, "only the note of the source measure remains");
    }

    #[test]
    fn one_bar_repeat_is_centred_like_a_full_measure_rest() {
        let mut repeated = note_score();
        note_measure(&mut repeated, 0, 64);
        note_measure(&mut repeated, 1, 67);
        repeated.measures[1].measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });

        let mut rest_score = note_score();
        note_measure(&mut rest_score, 0, 64);
        let mut measure = Measure::new(1, Fraction::new(1, 4), Fraction::new(1, 4));
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        rest_score.add_measure(measure);

        let repeated = Engraver::from_score(&repeated).expect("engraving").page(0);
        let rest = Engraver::from_score(&rest_score)
            .expect("engraving")
            .page(0);
        let sign = sign_items(&repeated)[0];
        let (sx0, sy0, sx1, sy1) = sign.bbox(&repeated).expect("sign bbox");
        let rest_item = rest
            .items
            .iter()
            .find(|item| {
                item.kind == ItemKind::Rest
                    && rest
                        .glyph_name(item)
                        .is_some_and(|name| name.starts_with("rest"))
            })
            .expect("measure rest");
        let (rx0, _, rx1, _) = rest_item.bbox(&rest).expect("rest bbox");
        assert!(
            ((sx0 + sx1) / 2 - (rx0 + rx1) / 2).abs() <= 1,
            "sign centre {} vs rest centre {}",
            (sx0 + sx1) / 2,
            (rx0 + rx1) / 2
        );
        let centre_y = (sy0 + sy1) / 2;
        let middle = staff_top(&repeated) + 2 * SP;
        assert!(
            (centre_y - middle).abs() <= SP / 50,
            "sign centre y {centre_y} not on middle line {middle}"
        );
    }

    #[test]
    fn a_repeat_keeps_its_own_mark_and_drops_a_copied_dynamic() {
        let mut score = note_score();
        let m0 = note_measure(&mut score, 0, 64);
        m0.segments[0].add_annotation(Track::from_raw(0), Annotation::Dynamic(Dynamic::new("p")));
        let m1 = note_measure(&mut score, 1, 64);
        m1.segments[0].add_annotation(Track::from_raw(0), Annotation::Dynamic(Dynamic::new("p")));
        m1.segments[0].add_annotation(
            Track::from_raw(0),
            Annotation::RehearsalMark(RehearsalMark::new("A")),
        );
        m1.measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });
        let page = Engraver::from_score(&score).expect("engraving").page(0);
        assert_eq!(page.count(ItemKind::Dynamic), 1, "copied dynamic dropped");
        assert!(
            page.items
                .iter()
                .any(|item| item.kind == ItemKind::RehearsalMark),
            "own rehearsal mark kept"
        );
    }

    #[test]
    fn a_repeat_only_replaces_the_marked_staff() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        let second = score.add_staff(part);
        for index in 0..2 {
            let tick = Fraction::new(index as i64, 4);
            let mut measure = Measure::new(index, tick, Fraction::new(1, 4));
            let mut segment = Segment::new(SegmentType::ChordRest, tick, 2);
            let first_item = note(&mut score, 64 + index as u8);
            segment.set_element(Track::from_raw(0), first_item);
            let id = score.add_note(Note::new(60 + index as u8, 14));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let mut cr = ChordRest::chord(Duration::quarter());
            cr.kind = ChordRestKind::Chord(chord);
            segment.set_element(Track::new(second, 0), SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
            score.add_measure(measure);
        }
        score.measures[1].measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });
        let page = Engraver::from_score(&score).expect("engraving").page(0);
        // Measure 0 has two heads; measure 1 keeps only the second staff's.
        assert_eq!(page.count(ItemKind::Notehead), 3);
        assert_eq!(sign_items(&page).len(), 1);
    }

    #[test]
    fn a_measure_without_repeat_is_unchanged() {
        let mut score = note_score();
        note_measure(&mut score, 0, 64);
        note_measure(&mut score, 1, 67);
        let page = Engraver::from_score(&score).expect("engraving").page(0);
        assert!(sign_items(&page).is_empty(), "no repeat sign without mark");
        assert_eq!(page.count(ItemKind::Notehead), 2, "both notes remain");
    }

    #[test]
    fn omitted_elements_ignore_replaced_content_and_the_drawn_repeat_sign() {
        let mut score = note_score();
        note_measure(&mut score, 0, 64);
        note_measure(&mut score, 1, 67);
        let ids: Vec<_> = match score.measures[1].segments[0].element(Track::from_raw(0)) {
            Some(SegmentItem::ChordRest(chord_rest)) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => chord.notes.clone(),
                ChordRestKind::Rest(_) => Vec::new(),
            },
            _ => Vec::new(),
        };
        for id in ids {
            score.note_mut(id).head_group = scoretk_core::model::NoteHeadGroup::Do;
        }
        score.measures[1].measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });
        let report = crate::omitted_elements(&score, &crate::EngraveOptions::default());
        let items: Vec<&str> = report
            .losses
            .iter()
            .map(|loss| loss.item.as_ref())
            .collect();
        assert!(!items.contains(&"measure-repeat"), "{items:?}");
        assert!(!items.contains(&"note-head"), "{items:?}");
    }
    fn mixed_repeat_score(all_repeated: bool) -> Score {
        use scoretk_core::model::{
            Chord, ChordRest, ChordRestKind, Duration, Note, Part, Score, Segment, SegmentItem,
            SegmentType, Staff, StaffId, Track,
        };
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff_with(part, Staff::new(part));
        let second = if all_repeated {
            None
        } else {
            Some(score.add_staff(part))
        };
        let staves = if all_repeated { 1 } else { 2 };
        let note = |score: &mut Score| {
            let id = score.add_note(Note::new(64, 14));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let mut cr = ChordRest::chord(Duration::whole());
            cr.kind = ChordRestKind::Chord(chord);
            SegmentItem::ChordRest(cr)
        };
        for index in 0..2 {
            let start = Fraction::from_integer(index as i64);
            let len = if index == 0 {
                Fraction::ONE
            } else {
                Fraction::new(3, 2)
            };
            let mut measure = Measure::new(index, start, len);
            let mut whole = Segment::new(SegmentType::ChordRest, start, staves);
            if index == 1 {
                // Copied quarter content of the repeated staff at 1/4, 1/2 and
                // 3/4 of the measure (ghost segments in the model).
                for offset in [
                    Fraction::new(1, 4),
                    Fraction::new(1, 2),
                    Fraction::new(3, 4),
                ] {
                    let mut ghost = Segment::new(SegmentType::ChordRest, start + offset, staves);
                    ghost.set_element(
                        Track::from_raw(0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
                    );
                    measure.add_segment(ghost);
                }
                whole.set_element(Track::from_raw(0), note(&mut score));
                if let Some(second) = second {
                    whole.set_element(
                        Track::new(second, 0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
                    );
                }
                measure.add_segment(whole);
                let mut rest_half =
                    Segment::new(SegmentType::ChordRest, start + Fraction::ONE, staves);
                rest_half.set_element(
                    Track::from_raw(0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::half())),
                );
                if let Some(second) = second {
                    rest_half.set_element(
                        Track::new(second, 0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::half())),
                    );
                }
                measure.add_segment(rest_half);
            } else {
                whole.set_element(
                    Track::from_raw(0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
                );
                if let Some(second) = second {
                    whole.set_element(
                        Track::new(second, 0),
                        SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
                    );
                }
                measure.add_segment(whole);
            }
            score.add_measure(measure);
        }
        score.measures[1].measure_repeat = Some(MeasureRepeatMark {
            staff: StaffId::from_raw(0),
            count: 1,
        });
        score
    }

    #[test]
    fn repeat_beside_a_rhythmic_staff_does_not_reserve_the_whole_measure() {
        // The repeated staff has only the first segment's own duration; its
        // copied ghost segments at 1/4, 1/2 and 3/4 are ignored for every
        // staff, like the measure-repeat element of MuseScore
        // (`horizontalspacing.cpp:748-781`).
        let mixed = mixed_repeat_score(false);
        let atoms = crate::atoms::compute(&mixed);
        let repeated = atoms[0][1].width;
        let rhythmic = atoms[1][1].width;
        assert!(
            repeated < 10 * SP,
            "the repeated staff must not reserve the full 3/2 measure: {repeated}"
        );
        assert!(rhythmic > repeated, "{rhythmic} vs {repeated}");
        // The rhythmic staff's segments are 0 (whole), 3/8 (annotation-less
        // ghost removed) and 1 (half); its first gap is one whole-note stretch.
        let bases = &atoms[1][1].segment_bases;
        assert_eq!(bases.len(), 5);
        assert_eq!(bases[1], bases[2], "ghost segment takes no width");
        assert_eq!(bases[3], bases[4], "ghost segment takes no width");
    }

    #[test]
    fn a_measure_repeated_on_all_staves_keeps_its_whole_measure_width() {
        let single = mixed_repeat_score(true);
        let style = &single.engraving.style;
        let atoms = crate::atoms::compute(&single);
        let measure = &atoms[0][1];
        let ticks = single.measures[1].len.ticks(1920) as i32;
        let stretch = crate::spacing::duration_stretch(style.measure_spacing, ticks, 480);
        let bar_note_distance = (style.bar_note_distance_sp * f64::from(SP)) as i32;
        let width = bar_note_distance + crate::style::QUARTER_NOTE_SPACE * stretch / SP.max(1);
        assert_eq!(measure.width, width);
        assert_eq!(measure.events.len(), 1);
        assert_eq!(measure.segment_bases.len(), 1);
    }
}
