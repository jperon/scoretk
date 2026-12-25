// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/horizontalspacing.cpp:1294-1362,
// 1404-1417`, `engraving/dom/segment.cpp:2771-2782` et
// `engraving/infrastructure/shape.cpp:308-318` de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Gap between a system header and the first chord/rest, from the left
//! extent of the first segment's shape (`horizontalspacing.cpp:1346-1362`,
//! `segment.cpp:2771-2782`). Expected distances are derived from the C++
//! rules, not copied from a rendering.

use scoretk_core::model::{
    Accidental, AccidentalType, Arpeggio, ArpeggioType, Chord, ChordRest, ChordRestKind, Clef,
    ClefType, Duration, Fraction, Key, KeySig, Measure, Note, Part, Score, Segment, SegmentItem,
    SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

fn header(measure: &mut Measure, key: Option<Key>, with_time: bool) {
    let mut clef = Segment::new(SegmentType::HeaderClef, measure.start_tick, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    if let Some(key) = key {
        let mut seg = Segment::new(SegmentType::KeySig, measure.start_tick, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
        measure.add_segment(seg);
    }
    if with_time {
        let mut seg = Segment::new(SegmentType::TimeSig, measure.start_tick, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
    }
}

fn note_measure(
    score: &mut Score,
    number: usize,
    key: Option<Key>,
    with_time: bool,
    duration: Duration,
    accidental: Option<AccidentalType>,
    arpeggio: Option<ArpeggioType>,
) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
    header(&mut measure, key, with_time);
    let mut chord = Chord::default();
    let mut note = Note::new(60, 14);
    note.accidental = accidental.map(Accidental::new);
    chord.notes.push(score.add_note(note));
    chord.arpeggio = arpeggio.map(Arpeggio::new);
    let mut cr = ChordRest::chord(duration);
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, measure.start_tick, 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    measure.add_segment(seg);
    measure
}

fn score(measure: impl FnOnce(&mut Score) -> Measure) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let measure = measure(&mut score);
    score.add_measure(measure);
    score
}

fn render(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn header_right(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::TimeSig)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("time signature")
}

fn near(actual: i32, expected: i32, what: &str) {
    assert!(
        (actual - expected).abs() <= SP / 50,
        "{what}: got {actual}, expected {expected} ({} fixed units)",
        actual - expected
    );
}

fn note_left(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::Notehead)
        .into_iter()
        .map(|b| b.0)
        .min()
        .expect("notehead")
}

fn accidental_left(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::Accidental)
        .into_iter()
        .map(|b| b.0)
        .min()
        .expect("accidental")
}

fn arpeggio_left(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::Arpeggio)
        .into_iter()
        .map(|b| b.0)
        .min()
        .expect("arpeggio")
}

#[test]
fn a_plain_quarter_note_keeps_the_header_distances() {
    // `systemHeaderTimeSigDistance` 2 sp after a time signature; the head
    // shape has no left reach (`minLeft = 0`).
    let with_time =
        score(|score| note_measure(score, 0, None, true, Duration::quarter(), None, None));
    let page = render(&with_time);
    near(
        note_left(&page) - header_right(&page),
        2 * SP,
        "after a time signature",
    );
    // `systemHeaderDistance` 2.5 sp after a clef alone.
    let without_time =
        score(|score| note_measure(score, 0, None, false, Duration::quarter(), None, None));
    let page = render(&without_time);
    let clef_right = bounds(&page, ItemKind::Clef)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("clef");
    near(note_left(&page) - clef_right, 5 * SP / 2, "after a clef");
}

#[test]
fn an_accidental_after_a_time_signature_clears_the_header_by_one_and_a_half_space() {
    // `horizontalspacing.cpp:1356-1362`: `w >= f->minRight() + ns->minLeft()
    // + 1.5 sp`, so the accidental's left edge is 1.5 sp after the header.
    let score = score(|score| {
        note_measure(
            score,
            0,
            None,
            true,
            Duration::quarter(),
            Some(AccidentalType::Sharp),
            None,
        )
    });
    let page = render(&score);
    near(
        accidental_left(&page) - header_right(&page),
        3 * SP / 2,
        "accidental after a time signature",
    );
}

#[test]
fn an_accidental_after_a_key_signature_keeps_the_keysig_padding() {
    // `paddingtable.cpp:146`: KEYSIG → ACCIDENTAL = 1.6 sp, larger than the
    // 1.5 sp floor, so the accidental's left edge is 1.6 sp after the key.
    let score = score(|score| {
        note_measure(
            score,
            0,
            Some(Key::G),
            false,
            Duration::quarter(),
            Some(AccidentalType::Sharp),
            None,
        )
    });
    let page = render(&score);
    let mut accidentals = bounds(&page, ItemKind::Accidental);
    accidentals.sort_by_key(|b| b.0);
    assert_eq!(accidentals.len(), 2, "the key sharp and the note sharp");
    let key_right = accidentals[0].2;
    let note_accidental = accidentals[1].0;
    near(
        note_accidental - key_right,
        8 * SP / 5,
        "accidental after a key signature",
    );
}

#[test]
fn an_arpeggio_after_a_time_signature_clears_the_header_by_one_and_a_half_space() {
    // An arpeggio belongs to the segment's left shape (`chordlayout.cpp:
    // 3404-3410`); the 1.5 sp floor puts its left edge 1.5 sp after the
    // header (`horizontalspacing.cpp:1356-1362`).
    let score = score(|score| {
        note_measure(
            score,
            0,
            None,
            true,
            Duration::quarter(),
            None,
            Some(ArpeggioType::Normal),
        )
    });
    let page = render(&score);
    near(
        arpeggio_left(&page) - header_right(&page),
        3 * SP / 2,
        "arpeggio after a time signature",
    );
}
