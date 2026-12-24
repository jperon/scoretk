// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/segment.cpp:2905-2922`,
// `engraving/dom/measure.cpp:2360-2415` et
// `engraving/rendering/score/horizontalspacing.cpp:748-781` de MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Chord/rest segments whose elements do not all draw, and how they space.
//!
//! `Segment::createShape` (`dom/segment.cpp:2571-2670`) marks a `ChordRest`
//! segment visible as soon as its element list holds an element on a shown
//! staff, even an invisible rest or a gap rest, and
//! `Segment::allElementsInvisible` (`dom/segment.cpp:1360-1382`) always says
//! false for `BarLine`/`ChordRest` segments. `Measure::computeTicks`
//! (`dom/measure.cpp:3423-3429`) therefore keeps these segments as duration
//! boundaries, and `HorizontalSpacing::ignoreSegmentForSpacing`
//! (`horizontalspacing.cpp:328-331`) never ignores them: they keep their own
//! duration spring. What changes is only the shortest duration they contribute
//! to `computeSegmentDurationStretch`: `Segment::shortestChordRest`
//! (`dom/segment.cpp:2905-2922`) skips gap rests, and skips an invisible
//! chord/rest whenever `Measure::hasVoices(..., considerInvisible = true)`
//! (`dom/measure.cpp:2360-2415`) finds any voice other than the first in that
//! measure on the same staff.
//!
//! A `Chord` itself cannot be invisible (`Chord::getProperty(Pid::VISIBLE)`
//! returns true, `dom/chord.cpp:1670`): only its notes/stem can, so a chord
//! whose notes are all invisible still counts in `shortestChordRest`.

use scoretk_core::model::{
    ChordRestKind, Measure, Score, Segment, SegmentItem, SegmentType, Track,
};

/// `Segment::shortestChordRest()` (`dom/segment.cpp:2905-2922`): the shortest
/// sounding chord/rest of a segment on a shown staff, or the measure's
/// duration when no element counts.
///
/// `ignore_track` drops model-only copied content (one-measure repeats,
/// `read/measure_repeat.rs:80-102`) that MuseScore does not have in its
/// element lists.
pub(crate) fn shortest_chord_rest(
    score: &Score,
    measure: &Measure,
    segment: &Segment,
    measure_ticks: i32,
    ignore_track: impl Fn(Track) -> bool,
) -> i32 {
    shortest_chord_rest_with_counted(score, measure, segment, measure_ticks, ignore_track).0
}

/// Same as [`shortest_chord_rest`], also telling whether at least one
/// chord/rest element was counted (false for annotation-only, gap-only and
/// invisible-only segments).
pub(crate) fn shortest_chord_rest_with_counted(
    score: &Score,
    measure: &Measure,
    segment: &Segment,
    measure_ticks: i32,
    ignore_track: impl Fn(Track) -> bool,
) -> (i32, bool) {
    let mut shortest = measure_ticks;
    let mut counted = false;
    for (track, item) in segment.iter_elements() {
        if score
            .staves
            .get(track.staff().index())
            .is_some_and(|staff| !staff.visible)
            || ignore_track(track)
        {
            continue;
        }
        let SegmentItem::ChordRest(cr) = item else {
            continue;
        };
        // `(elem->isRest() && toRest(elem)->isGap())` comes first in the C++
        // condition: a gap rest is skipped unconditionally.
        let visible = match &cr.kind {
            ChordRestKind::Rest(rest) => {
                if rest.gap {
                    continue;
                }
                rest.visible
            }
            // `Chord` cannot be set invisible (`dom/chord.cpp:1670`); its
            // notes being invisible does not hide the chord element itself.
            ChordRestKind::Chord(_) => true,
        };
        if !visible && measure_has_considered_voices(measure, track.staff().index(), &ignore_track)
        {
            continue;
        }
        counted = true;
        let ticks = crate::voices::model_ticks(score, cr, measure_ticks).max(1);
        shortest = shortest.min(ticks);
    }
    (shortest, counted)
}

/// `Measure::hasVoices(staffIdx, tick(), ticks(), considerInvisible = true)`
/// (`dom/measure.cpp:2360-2415`): any `ChordRest` in voices 2 to 4 of the
/// staff in the measure, including invisible and gap rests.
pub(crate) fn measure_has_considered_voices(
    measure: &Measure,
    staff_index: usize,
    ignore_track: &impl Fn(Track) -> bool,
) -> bool {
    measure
        .segments
        .iter()
        .filter(|segment| segment.kind == SegmentType::ChordRest)
        .any(|segment| {
            segment.iter_elements().any(|(track, item)| {
                track.staff().index() == staff_index
                    && track.voice() != 0
                    && !ignore_track(track)
                    && matches!(item, SegmentItem::ChordRest(_))
            })
        })
}

/// `HorizontalSpacing::computeSegmentDurationStretch`
/// (`horizontalspacing.cpp:748-781`), without the small-note cue factor.
///
/// `prev` is `(prevSeg->ticks(), prevSeg->shortestChordRest())` of the previous
/// chord/rest segment in the measure. A segment whose elements are all skipped
/// by [`shortest_chord_rest`] has the measure's duration as `shortest`, so it
/// takes the polyrhythm branch and borrows the previous segment's shortest
/// duration (`prevShortestCR < shortestCR`) scaled to its own ticks.
pub(crate) fn segment_duration_stretch(
    slope: f64,
    seg_ticks: i32,
    shortest: i32,
    prev: Option<(i32, i32)>,
) -> i32 {
    if shortest == seg_ticks {
        return crate::spacing::duration_stretch(slope, seg_ticks, 480);
    }
    if let Some((prev_ticks, prev_shortest)) = prev {
        let prev_has_adjacent = prev_shortest == prev_ticks;
        if !prev_has_adjacent && prev_shortest < shortest {
            let stretch = crate::spacing::duration_stretch(slope, prev_shortest, 480);
            return stretch * seg_ticks / prev_shortest;
        }
    }
    crate::spacing::duration_stretch(slope, shortest, 480) * seg_ticks / shortest
}

#[cfg(test)]
mod tests {
    use super::*;

    use scoretk_core::model::{
        Chord, ChordRest, Duration, Fraction, Measure, Note, Part, Score, Segment, SegmentItem,
        SegmentType, Staff, Track,
    };

    const WHOLE: i32 = 1920;
    const HALF: i32 = 960;
    const QUARTER: i32 = 480;

    fn score_with_staff() -> (Score, scoretk_core::model::StaffId) {
        let mut score = Score::new();
        let part = score.add_part(Part::new("P", "P."));
        let staff = score.add_staff_with(part, Staff::new(part));
        (score, staff)
    }

    fn measure() -> Measure {
        Measure::new(0, Fraction::ZERO, Fraction::new(1, 1))
    }

    fn chord_item(score: &mut Score, notes_visible: bool) -> SegmentItem {
        let id = score.add_note(Note::new(60, 14));
        score.note_mut(id).visible = notes_visible;
        let mut chord = Chord::default();
        chord.notes.push(id);
        let mut cr = ChordRest::chord(Duration::half());
        cr.kind = ChordRestKind::Chord(chord);
        SegmentItem::ChordRest(cr)
    }

    fn rest_item(duration: Duration, visible: bool, gap: bool) -> SegmentItem {
        let mut cr = ChordRest::rest(duration);
        if let ChordRestKind::Rest(rest) = &mut cr.kind {
            rest.visible = visible;
            rest.gap = gap;
        }
        SegmentItem::ChordRest(cr)
    }

    fn segment(tick: Fraction, items: &[(Track, SegmentItem)]) -> Segment {
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        for (track, item) in items {
            segment.set_element(*track, item.clone());
        }
        segment
    }

    #[test]
    fn invisible_voice_two_rests_under_half_notes_are_skipped() {
        let (mut score, staff) = score_with_staff();
        let v0 = Track::new(staff, 0);
        let v1 = Track::new(staff, 1);
        let half = Duration::half();
        let quarter = Duration::quarter();
        let mut measure = measure();
        measure.add_segment(segment(
            Fraction::ZERO,
            &[
                (v0, rest_item(half, true, false)),
                (v1, rest_item(quarter, false, false)),
            ],
        ));
        measure.add_segment(segment(
            Fraction::new(1, 4),
            &[(v1, rest_item(quarter, false, false))],
        ));
        measure.add_segment(segment(
            Fraction::new(1, 2),
            &[
                (v0, chord_item(&mut score, true)),
                (v1, rest_item(quarter, false, false)),
            ],
        ));
        measure.add_segment(segment(
            Fraction::new(3, 4),
            &[(v1, rest_item(quarter, false, false))],
        ));
        let shortest = |index: usize| {
            shortest_chord_rest(&score, &measure, &measure.segments[index], WHOLE, |_| false)
        };
        assert_eq!(shortest(0), HALF, "the visible half rest wins");
        assert_eq!(
            shortest(1),
            WHOLE,
            "an invisible rest in voice 2 is skipped under voices"
        );
        assert_eq!(shortest(2), HALF, "the visible half chord wins");
        assert_eq!(shortest(3), WHOLE);
        assert_eq!(
            shortest_chord_rest_with_counted(&score, &measure, &measure.segments[1], WHOLE, |_| {
                false
            }),
            (WHOLE, false),
            "an invisible-only segment counts no element"
        );
        assert!(
            shortest_chord_rest_with_counted(&score, &measure, &measure.segments[0], WHOLE, |_| {
                false
            })
            .1
        );

        // `computeSegmentDurationStretch`: each quarter segment takes half of
        // the half-note stretch (slope 1.5), as MuseScore does.
        let stretch = |index: usize| {
            let seg_ticks = QUARTER;
            let prev_ticks = QUARTER;
            let prev_shortest = if index == 0 { 0 } else { shortest(index - 1) };
            let prev = (index != 0).then_some((prev_ticks, prev_shortest));
            segment_duration_stretch(1.5, seg_ticks, shortest(index), prev)
        };
        let expected = (1024.0_f64 * 1.5 * 0.5).round() as i32;
        for index in 0..4 {
            assert!(
                (stretch(index) - expected).abs() <= 2,
                "segment {index}: {} vs {expected}",
                stretch(index)
            );
        }
    }

    #[test]
    fn an_invisible_rest_alone_in_voice_one_is_counted() {
        let (score, staff) = score_with_staff();
        let v0 = Track::new(staff, 0);
        let mut measure = measure();
        measure.add_segment(segment(
            Fraction::ZERO,
            &[(v0, rest_item(Duration::quarter(), false, false))],
        ));
        assert_eq!(
            shortest_chord_rest(&score, &measure, &measure.segments[0], WHOLE, |_| false),
            QUARTER,
            "without a voice 2..4 element, hasVoices(considerInvisible) is false"
        );
        // Same rest with a voice 2 element anywhere in the measure: skipped.
        measure.add_segment(segment(
            Fraction::new(1, 2),
            &[(
                Track::new(staff, 1),
                rest_item(Duration::quarter(), false, false),
            )],
        ));
        assert_eq!(
            shortest_chord_rest(&score, &measure, &measure.segments[0], WHOLE, |_| false),
            WHOLE
        );
    }

    #[test]
    fn gap_rests_are_skipped_even_alone_in_voice_one() {
        let (score, staff) = score_with_staff();
        let v0 = Track::new(staff, 0);
        let mut measure = measure();
        measure.add_segment(segment(
            Fraction::ZERO,
            &[(v0, rest_item(Duration::quarter(), true, true))],
        ));
        assert_eq!(
            shortest_chord_rest(&score, &measure, &measure.segments[0], WHOLE, |_| false),
            WHOLE,
            "a visible gap rest is skipped unconditionally"
        );
    }

    #[test]
    fn a_chord_with_invisible_notes_still_counts() {
        let (mut score, staff) = score_with_staff();
        let v0 = Track::new(staff, 0);
        let mut measure = measure();
        measure.add_segment(segment(
            Fraction::ZERO,
            &[(v0, chord_item(&mut score, false))],
        ));
        // Trigger hasVoices: an invisible rest in voice 2.
        measure.add_segment(segment(
            Fraction::new(1, 2),
            &[(
                Track::new(staff, 1),
                rest_item(Duration::half(), false, false),
            )],
        ));
        assert_eq!(
            shortest_chord_rest(&score, &measure, &measure.segments[0], WHOLE, |_| false),
            HALF,
            "Chord::visible() stays true when its notes are invisible"
        );
    }

    #[test]
    fn segment_duration_stretch_matches_compute_segment_duration_stretch() {
        // `horizontalspacing.cpp:748-781`: polyrhythm uses the previous
        // shortest when it is shorter and not adjacent to its own ticks.
        let span = crate::spacing::duration_stretch(1.5, QUARTER, 480);
        let half_span = crate::spacing::duration_stretch(1.5, HALF, 480);
        assert_eq!(
            segment_duration_stretch(1.5, QUARTER, QUARTER, Some((QUARTER, HALF))),
            span
        );
        assert_eq!(
            segment_duration_stretch(1.5, QUARTER, WHOLE, Some((QUARTER, HALF))),
            half_span * QUARTER / HALF
        );
        assert_eq!(
            segment_duration_stretch(1.5, QUARTER, WHOLE, None),
            crate::spacing::duration_stretch(1.5, WHOLE, 480) * QUARTER / WHOLE
        );
    }
}
