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

//! Annotations attached to an instant without a chord/rest: an empty active
//! `ChordRest` segment (MuseScore 3.x/4.x readers) or a `TimeTick` segment
//! (other importers). MuseScore splits the preceding segment's duration at
//! the former (`Measure::computeTicks`, `dom/measure.cpp:3423-3429`;
//! `HorizontalSpacing::ignoreSegmentForSpacing`,
//! `horizontalspacing.cpp:328-331`) and places the latter proportionally
//! inside the reference chord/rest segment
//! (`MeasureLayout::layoutTimeTickAnchors`, `measurelayout.cpp:3038-3082`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Dynamic,
    Fraction, Hairpin, HairpinType, Harmony, Measure, Note, Part, Score, Segment, SegmentItem,
    SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, TimeSig, Track,
};
use scoretk_engrave::atoms::{self, AtomKind, DirectionKind};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

/// One measure with one chord and, at `tick`, an extra segment carrying
/// `annotation`. `extra_kind` selects the empty `ChordRest` segment the
/// MuseScore readers create or a `TimeTick` segment.
fn score_with(
    measure_len: Fraction,
    duration: Duration,
    annotation: Option<(SegmentType, Fraction, Annotation)>,
    hairpin: bool,
) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, measure_len);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(
        track,
        SegmentItem::TimeSig(TimeSig::new(
            (measure_len.numerator() * 4 / measure_len.denominator()) as i32,
            4,
        )),
    );
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut chord_rest = ChordRest::chord(duration);
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    if let Some((kind, tick, value)) = annotation {
        let mut segment = Segment::new(kind, tick, 1);
        segment.add_annotation(track, value);
        measure.add_segment(segment);
    }
    if hairpin {
        let mut spanner = Spanner::new(
            SpannerType::Hairpin(HairpinType::Crescendo),
            SpannerAnchor::new(Fraction::new(1, 2), track),
            SpannerAnchor::new(Fraction::new(3, 4), track),
        );
        spanner.hairpin = Some(Hairpin::new());
        score.add_spanner(spanner);
    }
    score.add_measure(measure);
    score
}

fn chord_base(atom: &atoms::MeasureAtom) -> i32 {
    let segment = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, AtomKind::Chord))
        .expect("chord")
        .segment;
    atom.segment_bases[usize::from(segment)]
}

fn page(score: &Score) -> DisplayList {
    Engraver::new(score, PageSpec::from_score(score))
        .expect("engrave")
        .page(0)
}

fn dynamic_bbox(list: &DisplayList) -> (i32, i32, i32, i32) {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Dynamic)
        .and_then(|item| item.bbox(list))
        .expect("dynamic")
}

#[test]
fn a_harmony_at_the_middle_of_a_dotted_half_is_inside_the_measure() {
    let half_dotted = Duration::with_dots(DurationType::Half, 1);
    let plain = score_with(Fraction::new(3, 4), half_dotted, None, false);
    let with = score_with(
        Fraction::new(3, 4),
        half_dotted,
        Some((
            SegmentType::ChordRest,
            Fraction::new(1, 2),
            Annotation::Harmony(Harmony::new("G7")),
        )),
        false,
    );
    let plain_atoms = atoms::compute(&plain);
    let with_atoms = atoms::compute(&with);
    let plain_measure = &plain_atoms[0][0];
    let measure = &with_atoms[0][0];
    // `Measure::computeTicks` + `HorizontalSpacing`: the split preserves the
    // total duration stretch, so the measure width is unchanged.
    assert_eq!(measure.width, plain_measure.width);
    let base = chord_base(measure);
    let harmony = measure
        .directions
        .iter()
        .find(|direction| matches!(direction.kind, DirectionKind::Harmony { .. }))
        .expect("harmony");
    // The dotted half covers the whole 3/4 measure; the chord symbol at
    // 1/2 sits 2/3 of the way through the chord's span.
    let expected = base + (measure.width - base) * 2 / 3;
    assert!(
        (harmony.x - expected).abs() <= 2,
        "harmony x {} expected {expected} (base {base}, width {})",
        harmony.x,
        measure.width
    );
}

#[test]
fn a_dynamic_at_the_middle_of_a_whole_note_is_centred_and_keeps_the_width() {
    let plain = score_with(Fraction::new(1, 1), Duration::whole(), None, false);
    let with = score_with(
        Fraction::new(1, 1),
        Duration::whole(),
        Some((
            SegmentType::ChordRest,
            Fraction::new(1, 2),
            Annotation::Dynamic(Dynamic::new("mf")),
        )),
        false,
    );
    let plain_atoms = atoms::compute(&plain);
    let with_atoms = atoms::compute(&with);
    let measure = &with_atoms[0][0];
    assert_eq!(measure.width, plain_atoms[0][0].width);
    let base = chord_base(measure);
    let dynamic = measure
        .directions
        .iter()
        .find(|direction| matches!(direction.kind, DirectionKind::Dynamic { .. }))
        .expect("dynamic");
    let expected = base + (measure.width - base) / 2;
    assert!(
        (dynamic.x - expected).abs() <= 2,
        "dynamic x {} expected {expected}",
        dynamic.x
    );
}

#[test]
fn a_time_tick_annotation_uses_the_layout_time_anchor() {
    let chord_score = score_with(
        Fraction::new(1, 1),
        Duration::whole(),
        Some((
            SegmentType::ChordRest,
            Fraction::new(1, 2),
            Annotation::Dynamic(Dynamic::new("mf")),
        )),
        false,
    );
    let time_score = score_with(
        Fraction::new(1, 1),
        Duration::whole(),
        Some((
            SegmentType::TimeTick,
            Fraction::new(1, 2),
            Annotation::Dynamic(Dynamic::new("mf")),
        )),
        false,
    );
    let atoms = atoms::compute(&time_score);
    let measure = &atoms[0][0];
    assert_eq!(measure.timing.time_ticks.len(), 1);
    let base = chord_base(measure);
    let dynamic = measure
        .directions
        .iter()
        .find(|direction| matches!(direction.kind, DirectionKind::Dynamic { .. }))
        .expect("dynamic");
    assert!(dynamic.time.is_some());
    let expected = base + (measure.width - base) / 2;
    assert!((dynamic.x - expected).abs() <= 2);
    // Both representations draw the dynamic at the same place.
    let a = dynamic_bbox(&page(&chord_score));
    let b = dynamic_bbox(&page(&time_score));
    assert!((a.0 - b.0).abs() <= 1, "{a:?} vs {b:?}");
}

#[test]
fn a_hairpin_starting_inside_a_whole_note_gets_a_time_anchor() {
    let score = score_with(Fraction::new(1, 1), Duration::whole(), None, true);
    let atoms = atoms::compute(&score);
    let measure = &atoms[0][0];
    let hairpin = &measure.hairpins[0];
    assert!(hairpin.start.time.is_some());
    assert!(hairpin.end.time.is_some());
    let list = page(&score);
    let stroke = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Hairpin)
        .and_then(|item| match item.geometry {
            Geometry::Beam { x1, x2, .. } => Some((x1, x2)),
            _ => None,
        })
        .expect("hairpin stroke");
    // The stroke starts well after the chord and ends before the bar line:
    // an anchor at the measure start or next measure would fail this.
    let note_x = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&list))
        .expect("notehead")
        .0;
    let bar_x = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(&list))
        .map(|bbox| bbox.0)
        .max()
        .expect("bar line");
    assert!(stroke.0 > note_x + SP, "{stroke:?}, note {note_x}");
    assert!(stroke.0 < bar_x, "{stroke:?}, bar {bar_x}");
    assert!(stroke.1 < bar_x, "{stroke:?}, bar {bar_x}");
}
