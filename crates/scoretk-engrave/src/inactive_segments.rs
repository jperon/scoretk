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
    ChordRestKind, Fraction, Measure, Score, Segment, SegmentItem, SegmentType, Track,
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

/// Exact `actualTicks()` of a chord or rest of the model, as a fraction of a
/// whole note, like `ChordRest::actualTicks()` (`durationelement.cpp:84-117`):
/// tuplet ratios multiply without the rounding error of [`crate::voices::model_ticks`].
pub(crate) fn chord_rest_actual_ticks(
    score: &Score,
    cr: &scoretk_core::model::ChordRest,
    measure_len: Fraction,
) -> Fraction {
    if matches!(cr.kind, ChordRestKind::Rest(_))
        && cr.duration.kind == scoretk_core::model::DurationType::Measure
    {
        return if measure_len.is_positive() {
            measure_len
        } else {
            Fraction::new(1, 1920)
        };
    }
    let base = cr.ticks.unwrap_or_else(|| {
        Fraction::new(
            i64::from(crate::atoms::duration_ticks(
                crate::atoms::duration_code(cr.duration.kind),
                cr.duration.dots,
            )),
            1920,
        )
    });
    let mut ticks = base;
    let mut current = cr.tuplet;
    while let Some(id) = current {
        let tuplet = score.tuplet(id);
        let num = tuplet.ratio.numerator();
        if num > 0 {
            ticks *= Fraction::new(tuplet.ratio.denominator(), num);
        }
        current = tuplet.parent;
    }
    if ticks.is_positive() {
        ticks
    } else {
        Fraction::new(1, 1920)
    }
}

/// [`shortest_chord_rest_with_counted`] with exact fractions, as
/// `Segment::shortestChordRest()` (`dom/segment.cpp:2905-2922`) compares
/// `actualTicks()` fractions without truncating nested tuplets.
pub(crate) fn shortest_chord_rest_fraction(
    score: &Score,
    measure: &Measure,
    segment: &Segment,
    measure_len: Fraction,
    ignore_track: impl Fn(Track) -> bool,
) -> (Fraction, bool) {
    let mut shortest = measure_len;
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
        let visible = match &cr.kind {
            ChordRestKind::Rest(rest) => {
                if rest.gap {
                    continue;
                }
                rest.visible
            }
            ChordRestKind::Chord(_) => true,
        };
        if !visible && measure_has_considered_voices(measure, track.staff().index(), &ignore_track)
        {
            continue;
        }
        counted = true;
        let ticks = chord_rest_actual_ticks(score, cr, measure_len);
        if ticks < shortest {
            shortest = ticks;
        }
    }
    (shortest, counted)
}

/// Rounds a fraction of a whole note to `1/1920` ticks.
fn fraction_to_ticks(ticks: Fraction) -> i32 {
    let numerator = i128::from(ticks.numerator()) * 1920;
    let denominator = i128::from(ticks.denominator());
    let rounded = if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        (numerator - denominator / 2) / denominator
    };
    i32::try_from(rounded).unwrap_or(i32::MAX).max(1)
}

/// Multiplies `stretch` by the exact fraction `num / den`, rounding to the
/// nearest unit of 1/1024 sp.
fn scale_by_fraction(stretch: i32, num: Fraction, den: Fraction) -> i32 {
    let numerator =
        i128::from(stretch) * i128::from(num.numerator()) * i128::from(den.denominator());
    let denominator = i128::from(num.denominator()) * i128::from(den.numerator());
    if denominator <= 0 {
        return stretch;
    }
    let rounded = (numerator + denominator / 2) / denominator;
    i32::try_from(rounded).unwrap_or(i32::MAX)
}

/// `HorizontalSpacing::computeSegmentDurationStretch`
/// (`horizontalspacing.cpp:748-781`), without the small-note cue factor, with
/// exact fractions: its comparisons and ratios use `Fraction` so nested
/// tuplets whose `1/1920` ticks truncate differently keep
/// `shortestCR == segTicks` and `prevShortestCR == prevSeg->ticks()` exact,
/// as in C++. `prev` is `(prevSeg->ticks(), prevSeg->shortestChordRest())` of
/// the previous chord/rest segment in the measure.
pub(crate) fn segment_duration_stretch_fraction(
    slope: f64,
    seg_ticks: Fraction,
    shortest: Fraction,
    prev: Option<(Fraction, Fraction)>,
) -> i32 {
    if shortest == seg_ticks {
        return crate::spacing::duration_stretch(slope, fraction_to_ticks(seg_ticks), 480);
    }
    if let Some((prev_ticks, prev_shortest)) = prev {
        let prev_has_adjacent = prev_shortest == prev_ticks;
        if !prev_has_adjacent && prev_shortest < shortest {
            let stretch =
                crate::spacing::duration_stretch(slope, fraction_to_ticks(prev_shortest), 480);
            return scale_by_fraction(stretch, seg_ticks, prev_shortest);
        }
    }
    let stretch = crate::spacing::duration_stretch(slope, fraction_to_ticks(shortest), 480);
    scale_by_fraction(stretch, seg_ticks, shortest)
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
        let f = |ticks: i32| Fraction::new(i64::from(ticks), 1920);
        let stretch = |index: usize| {
            let seg_ticks = f(QUARTER);
            let prev_ticks = f(QUARTER);
            let prev_shortest = f(if index == 0 { 0 } else { shortest(index - 1) });
            let prev = (index != 0).then_some((prev_ticks, prev_shortest));
            segment_duration_stretch_fraction(1.5, seg_ticks, f(shortest(index)), prev)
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
        let f = |ticks: i32| Fraction::new(i64::from(ticks), 1920);
        let span = crate::spacing::duration_stretch(1.5, QUARTER, 480);
        let half_span = crate::spacing::duration_stretch(1.5, HALF, 480);
        assert_eq!(
            segment_duration_stretch_fraction(
                1.5,
                f(QUARTER),
                f(QUARTER),
                Some((f(QUARTER), f(HALF)))
            ),
            span
        );
        assert_eq!(
            segment_duration_stretch_fraction(
                1.5,
                f(QUARTER),
                f(WHOLE),
                Some((f(QUARTER), f(HALF)))
            ),
            half_span * QUARTER / HALF
        );
        assert_eq!(
            segment_duration_stretch_fraction(1.5, f(QUARTER), f(WHOLE), None),
            crate::spacing::duration_stretch(1.5, WHOLE, 480) * QUARTER / WHOLE
        );
    }

    #[test]
    fn exact_fractions_keep_nested_tuplet_segments_adjacent() {
        // A 3:2 triplet of eighths sounds 1/27 of a whole (71.111/1920 ticks);
        // in 1/1920 ticks compared to the segment ticks, truncation made it
        // 70 vs 71 and wrongly took the polyrhythm branch.
        let one_twenty_seventh = Fraction::new(1, 27);
        let quarter = Fraction::new(1, 4);
        let seg_ticks = Fraction::new(1, 27);
        let got = segment_duration_stretch_fraction(
            1.5,
            seg_ticks,
            quarter,
            Some((one_twenty_seventh, one_twenty_seventh)),
        );
        let ordinary = scale_by_fraction(
            crate::spacing::duration_stretch(1.5, fraction_to_ticks(quarter), 480),
            seg_ticks,
            quarter,
        );
        assert_eq!(
            got, ordinary,
            "prev shortest equal to prev ticks is adjacent"
        );
        let poly = segment_duration_stretch_fraction(
            1.5,
            seg_ticks,
            quarter,
            Some((Fraction::new(1, 36), one_twenty_seventh)),
        );
        let borrowed = scale_by_fraction(
            crate::spacing::duration_stretch(1.5, fraction_to_ticks(one_twenty_seventh), 480),
            seg_ticks,
            one_twenty_seventh,
        );
        assert_eq!(poly, borrowed);
        assert_ne!(got, poly);
    }
}
