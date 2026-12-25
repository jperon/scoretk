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

//! Kerning of a mid-measure clef against the notes before and after it
//! (`HorizontalSpacing::minHorizontalDistance`, `computeKerning`,
//! `computeNoteKerningType`, `doComputeKerningType` and
//! `moveRightAlignedSegments`, `horizontalspacing.cpp:1216-1283, 1614-1732`,
//! `paddingtable.cpp:60-125`).

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration,
    DurationType, Fraction, GraceChord, GraceType, Measure, Note, Part, Score, Segment,
    SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

/// Notation events before the mid-measure clef.
enum Before {
    Note { pitch: u8, tpc: i8, dots: u8 },
    Dotted,
    Rest,
}

fn score(before: Before, sharp_after: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut header = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    header.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(header);

    let push = |measure: &mut Measure, tick: Fraction, item: SegmentItem, kind| {
        let mut segment = Segment::new(kind, tick, 1);
        segment.set_element(track, item);
        measure.add_segment(segment);
    };
    let (first, first_duration) = match before {
        Before::Note { pitch, tpc, dots } => {
            let id = score.add_note(Note::new(pitch, tpc));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let mut cr = ChordRest::chord(Duration::with_dots(DurationType::Quarter, dots));
            cr.kind = ChordRestKind::Chord(chord);
            (
                SegmentItem::ChordRest(cr),
                Duration::with_dots(DurationType::Quarter, dots),
            )
        }
        Before::Dotted => {
            let id = score.add_note(Note::new(74, 16));
            let mut chord = Chord::default();
            chord.notes.push(id);
            let duration = Duration::with_dots(DurationType::Quarter, 1);
            let mut cr = ChordRest::chord(duration);
            cr.kind = ChordRestKind::Chord(chord);
            (SegmentItem::ChordRest(cr), duration)
        }
        Before::Rest => {
            let duration = Duration::quarter();
            (SegmentItem::ChordRest(ChordRest::rest(duration)), duration)
        }
    };
    push(&mut measure, Fraction::ZERO, first, SegmentType::ChordRest);

    let clef_tick = first_duration.ticks();
    let mut clef_segment = Segment::new(SegmentType::Clef, clef_tick, 1);
    clef_segment.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
    measure.add_segment(clef_segment);

    let mut chord = Chord::default();
    if sharp_after {
        // A low head at the clef height, plus a high head whose sharp is far
        // above the clef shape.
        chord.notes.push(score.add_note(Note::new(50, 16)));
        let high = score.add_note(Note::new(72, 14));
        let id = score.notes.get(high.index()).expect("note");
        let mut high_note = id.clone();
        high_note.accidental = Some(Accidental::new(AccidentalType::Sharp));
        chord.notes.push(score.add_note(high_note));
    } else {
        chord.notes.push(score.add_note(Note::new(67, 15)));
    }
    let mut cr = ChordRest::chord(Duration::eighth());
    cr.kind = ChordRestKind::Chord(chord);
    push(
        &mut measure,
        clef_tick,
        SegmentItem::ChordRest(cr),
        SegmentType::ChordRest,
    );
    score.add_measure(measure);
    score
}

fn page(before: Before, sharp_after: bool) -> DisplayList {
    let score = score(before, sharp_after);
    Engraver::from_score(&score).expect("engraving").page(0)
}

fn boxes(page: &DisplayList, kind: ItemKind) -> Vec<(i32, i32, i32, i32)> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn mid_clef(page: &DisplayList) -> (i32, i32, i32, i32) {
    let mut clefs = boxes(page, ItemKind::Clef);
    clefs.sort_by_key(|b| b.0);
    *clefs.last().expect("clef")
}

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= 4,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
}

const NOTE_CLEF: i32 = SP * 4 / 5 * 9 / 10;

#[test]
fn a_high_note_before_the_clef_has_no_margin() {
    // C6 above the staff, well clear of the F clef's shape: the note to
    // clef pair is KERN_UNTIL_RIGHT_EDGE without padding
    // (`horizontalspacing.cpp:1728-1731, 1267-1269`).
    let page = page(
        Before::Note {
            pitch: 84,
            tpc: 14,
            dots: 0,
        },
        false,
    );
    let note = boxes(&page, ItemKind::Notehead)
        .into_iter()
        .min_by_key(|b| b.0)
        .expect("note");
    let clef = mid_clef(&page);
    near(clef.0, note.2, "clef left against high note right");
}

#[test]
fn a_note_at_the_clef_height_keeps_its_margin() {
    // D5 overlaps the F clef shape: the intersect branch adds NOTE -> CLEF
    // padding 0.8 sp scaled by the average magnitude of small clef (0.8) and
    // note (1.0) (`horizontalspacing.cpp:1242-1256`, `1438-1460`).
    let page = page(
        Before::Note {
            pitch: 74,
            tpc: 16,
            dots: 0,
        },
        false,
    );
    let note = boxes(&page, ItemKind::Notehead)
        .into_iter()
        .min_by_key(|b| b.0)
        .expect("note");
    let clef = mid_clef(&page);
    near(clef.0 - note.2, NOTE_CLEF, "NOTE -> CLEF padding");
}

#[test]
fn a_clef_then_an_accidental_at_another_height_kerns_the_head() {
    // After the clef, the sharp is above the clef shape: CLEF -> ACCIDENTAL
    // is KERNING without padding outside vertical overlap
    // (`horizontalspacing.cpp:1715-1716`), and CLEF -> NOTE is
    // KERN_UNTIL_RIGHT_EDGE.
    let page = page(
        Before::Note {
            pitch: 84,
            tpc: 14,
            dots: 0,
        },
        true,
    );
    let clef = mid_clef(&page);
    let note = boxes(&page, ItemKind::Notehead)
        .into_iter()
        .filter(|b| b.0 > clef.0)
        .min_by_key(|b| b.0)
        .expect("following low head");
    near(note.0 - clef.2, NOTE_CLEF, "clef right before the low head");
}

#[test]
fn a_rest_before_the_clef_keeps_the_rest_margin() {
    // REST -> CLEF copies NOTE -> CLEF (`paddingtable.cpp:111`).
    let page = page(Before::Rest, false);
    let rest = boxes(&page, ItemKind::Rest)[0];
    let clef = mid_clef(&page);
    near(clef.0 - rest.2, NOTE_CLEF, "REST -> CLEF padding");
}

#[test]
fn a_dotted_note_before_the_clef_uses_the_dot_margin() {
    // NOTEDOT -> CLEF is 1.0 sp (`paddingtable.cpp:100`), scaled by the
    // average magnitude (0.9 sp here).
    let page = page(Before::Dotted, false);
    let dot = boxes(&page, ItemKind::Dot)[0];
    let clef = mid_clef(&page);
    near(clef.0 - dot.2, SP * 9 / 10, "NOTEDOT -> CLEF padding");
}

fn graced_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("T", "T."));
    score.add_staff_with(part, Staff::new(part));
    let track = Track::from_raw(0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut header = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    header.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(header);

    let quarter = Duration::quarter();
    let quarter_segment =
        |score: &mut Score, measure: &mut Measure, tick: Fraction, pitch: u8, grace: bool| {
            let mut chord = Chord::default();
            let id = score.add_note(Note::new(pitch, 15));
            chord.notes.push(id);
            if grace {
                for pitch in [50, 53] {
                    let mut grace_chord =
                        GraceChord::new(GraceType::Appoggiatura, Duration::eighth());
                    let id = score.add_note(Note::new(pitch, 15));
                    grace_chord.chord_mut().notes.push(id);
                    chord.grace_chords.push(grace_chord);
                }
            }
            let mut cr = ChordRest::chord(quarter);
            cr.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
            segment.set_element(track, SegmentItem::ChordRest(cr));
            measure.add_segment(segment);
        };

    quarter_segment(&mut score, &mut measure, Fraction::ZERO, 69, false);
    quarter_segment(&mut score, &mut measure, Fraction::new(1, 4), 69, false);
    let mut clef_segment = Segment::new(SegmentType::Clef, Fraction::new(1, 2), 1);
    clef_segment.set_element(track, SegmentItem::Clef(Clef::new(ClefType::F)));
    measure.add_segment(clef_segment);
    quarter_segment(&mut score, &mut measure, Fraction::new(1, 2), 50, true);
    quarter_segment(&mut score, &mut measure, Fraction::new(3, 4), 50, false);
    score.add_measure(measure);
    score
}

fn overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

#[test]
fn a_clef_stays_left_of_a_following_chord_grace_notes() {
    let score = graced_score();
    let page = Engraver::from_score(&score).expect("engraving").page(0);
    let clef = mid_clef(&page);

    let mut heads: Vec<(String, (i32, i32, i32, i32))> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| {
            let id = item.source.xml_id(&page.sources)?;
            Some((id, item.bbox(&page)?))
        })
        .collect();
    heads.sort_by_key(|(_, bbox)| bbox.0);
    let grace_heads: Vec<_> = heads
        .iter()
        .filter(|(id, _)| id.contains("-g"))
        .map(|(_, bbox)| *bbox)
        .collect();
    let heads_before: Vec<_> = heads
        .iter()
        .filter(|(id, _)| !id.contains("-g"))
        .map(|(_, bbox)| *bbox)
        .collect();
    assert_eq!(grace_heads.len(), 2, "two grace heads");
    assert_eq!(heads_before.len(), 4, "four main heads");
    let previous = heads_before[1];
    let following = heads_before[2];
    let last = heads_before[3];

    assert!(
        !(grace_heads.iter().any(|&h| overlap(clef, h))),
        "the clef {clef:?} must not overlap a grace head {grace_heads:?}"
    );
    let grace_stems: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem)
        .filter_map(|item| {
            let id = item.source.xml_id(&page.sources)?;
            id.contains("-g").then(|| item.bbox(&page))?
        })
        .collect();
    assert_eq!(grace_stems.len(), 2, "two grace stems");
    assert!(
        !grace_stems.iter().any(|&stem| overlap(clef, stem)),
        "the clef {clef:?} must not overlap a grace stem {grace_stems:?}"
    );
    assert!(
        previous.2 <= clef.0 && clef.2 <= grace_heads[0].0,
        "order must be previous note, clef, grace notes: {previous:?}, {clef:?}, {grace_heads:?}"
    );
    assert!(
        grace_heads[0].0 < grace_heads[1].0 && grace_heads[1].2 <= following.0,
        "order must be grace notes, following note: {grace_heads:?}, {following:?}"
    );
    assert!(
        following.0 < last.0,
        "the last quarter follows the graced one"
    );
}
