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
    SegmentType, Staff, StaffId, TimeSig, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};
use scoretk_smufl::{glyph, units_to_fixed};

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

#[allow(clippy::too_many_arguments)]
fn pitched_measure(
    score: &mut Score,
    number: usize,
    key: Option<Key>,
    with_time: bool,
    duration: Duration,
    accidental: Option<AccidentalType>,
    arpeggio: Option<ArpeggioType>,
    pitch: u8,
    tpc: i8,
) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::ONE);
    header(&mut measure, key, with_time);
    let mut chord = Chord::default();
    let mut note = Note::new(pitch, tpc);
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

fn note_measure(
    score: &mut Score,
    number: usize,
    key: Option<Key>,
    with_time: bool,
    duration: Duration,
    accidental: Option<AccidentalType>,
    arpeggio: Option<ArpeggioType>,
) -> Measure {
    pitched_measure(
        score, number, key, with_time, duration, accidental, arpeggio, 60, 14,
    )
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

/// `ChordLayout::centreChords` (`chordlayout.cpp:1839-1868`): a whole head is
/// wider than the nominal black head and is centred on it, so its ink starts
/// half the excess left of the chord origin (`head_shape_left`).
fn centred_whole_shift() -> i32 {
    let width = |name: &str| {
        let g = glyph(name).expect("glyph");
        units_to_fixed(g.bbox[2] - g.bbox[0])
    };
    let excess = width("noteheadBlack") - width("noteheadWhole");
    if excess < 0 {
        excess / 2
    } else {
        excess
    }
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

#[test]
fn a_whole_note_after_a_time_signature_is_centred_on_the_header_gap() {
    // `w = f->minRight() + systemHeaderTimeSigDistance` places the segment
    // origin 2 sp after the header; the centred whole head starts
    // `(noteheadBlack - noteheadWhole) / 2` left of it
    // (`chordlayout.cpp:1839-1868`).
    let time_score =
        score(|score| note_measure(score, 0, None, true, Duration::whole(), None, None));
    let page = render(&time_score);
    near(
        note_left(&page),
        header_right(&page) + 2 * SP + centred_whole_shift(),
        "whole note after a time signature",
    );
    // A high whole note has a down stem; `centreChords`
    // (`chordlayout.cpp:1871-1881`) centres its head the same way.
    let high =
        score(|score| pitched_measure(score, 0, None, true, Duration::whole(), None, None, 72, 14));
    let page = render(&high);
    near(
        note_left(&page),
        header_right(&page) + 2 * SP + centred_whole_shift(),
        "down-stem whole note after a time signature",
    );
}

#[test]
fn a_whole_note_opening_a_generated_system_header_is_centred() {
    // The second system's clef/key header is generated by breaking
    // (`measurelayout.cpp:2530-2660`); `systemHeaderDistance` is 2.5 sp
    // after the generated clef.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut first = pitched_measure(
        &mut score,
        0,
        None,
        true,
        Duration::whole(),
        None,
        None,
        60,
        14,
    );
    first.line_break = true;
    score.add_measure(first);
    let mut second = Measure::new(1, Fraction::new(1, 1), Fraction::ONE);
    let mut chord = Chord::default();
    chord.notes.push(score.add_note(Note::new(60, 14)));
    let mut cr = ChordRest::chord(Duration::whole());
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(1, 1), 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    second.add_segment(seg);
    score.add_measure(second);
    let page = render(&score);
    let mut clefs = bounds(&page, ItemKind::Clef);
    clefs.sort_by_key(|b| b.1);
    let mut notes = bounds(&page, ItemKind::Notehead);
    notes.sort_by_key(|b| b.1);
    assert_eq!(clefs.len(), 2);
    assert_eq!(notes.len(), 2);
    near(
        notes[1].0,
        clefs[1].2 + 5 * SP / 2 + centred_whole_shift(),
        "whole note after a generated header",
    );
}

#[test]
fn a_whole_note_after_a_clef_or_key_is_centred_on_the_header_gap() {
    // `systemHeaderDistance` 2.5 sp after a clef or key signature.
    let after_clef = render(&score(|score| {
        note_measure(score, 0, None, false, Duration::whole(), None, None)
    }));
    let clef_right = bounds(&after_clef, ItemKind::Clef)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("clef");
    near(
        note_left(&after_clef),
        clef_right + 5 * SP / 2 + centred_whole_shift(),
        "whole note after a clef",
    );
    let after_key = render(&score(|score| {
        note_measure(score, 0, Some(Key::G), false, Duration::whole(), None, None)
    }));
    let key_right = bounds(&after_key, ItemKind::Accidental)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("key signature");
    near(
        note_left(&after_key),
        key_right + 5 * SP / 2 + centred_whole_shift(),
        "whole note after a key signature",
    );
}

fn two_staff_measure(
    score: &mut Score,
    first: StaffId,
    second: StaffId,
    number: usize,
    with_header: bool,
    with_time: bool,
) -> Measure {
    let start = Fraction::new(number as i64, 1);
    let mut measure = Measure::new(number, start, Fraction::ONE);
    if with_header {
        let mut clef = Segment::new(SegmentType::HeaderClef, start, 1);
        clef.set_element(
            Track::new(first, 0),
            SegmentItem::Clef(Clef::new(ClefType::G)),
        );
        clef.set_element(
            Track::new(second, 0),
            SegmentItem::Clef(Clef::new(ClefType::F)),
        );
        measure.add_segment(clef);
        if with_time {
            let mut time = Segment::new(SegmentType::TimeSig, start, 1);
            time.set_element(
                Track::new(first, 0),
                SegmentItem::TimeSig(TimeSig::new(4, 4)),
            );
            time.set_element(
                Track::new(second, 0),
                SegmentItem::TimeSig(TimeSig::new(4, 4)),
            );
            measure.add_segment(time);
        }
    }
    let mut chord_segment = Segment::new(SegmentType::ChordRest, start, 1);
    for (staff, duration) in [(first, Duration::whole()), (second, Duration::quarter())] {
        let mut chord = Chord::default();
        let note = Note::new(if staff == first { 60 } else { 48 }, 14);
        chord.notes.push(score.add_note(note));
        let mut cr = ChordRest::chord(duration);
        cr.kind = ChordRestKind::Chord(chord);
        chord_segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
    }
    measure.add_segment(chord_segment);
    measure
}

#[test]
fn two_staves_share_the_first_system_header_origin_with_a_whole_note() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff_with(part, Staff::new(part));
    let measure = two_staff_measure(&mut score, first, second, 0, true, true);
    score.add_measure(measure);
    let page = render(&score);
    let time_right = bounds(&page, ItemKind::TimeSig)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("time signature");
    let mut notes = bounds(&page, ItemKind::Notehead);
    notes.sort_by_key(|b| b.1);
    assert_eq!(notes.len(), 2);
    // Staff 1 (below, bass clef) starts with a black head at the shared
    // origin; staff 0 (above) has a centred whole head.
    near(notes[1].0, time_right + 2 * SP, "shared origin");
    near(
        notes[0].0,
        time_right + 2 * SP + centred_whole_shift(),
        "centred whole head",
    );
}

#[test]
fn two_staves_share_the_first_system_left_extent_with_an_accidental() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(first, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    clef.set_element(
        Track::new(second, 0),
        SegmentItem::Clef(Clef::new(ClefType::F)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(
        Track::new(first, 0),
        SegmentItem::TimeSig(TimeSig::new(4, 4)),
    );
    time.set_element(
        Track::new(second, 0),
        SegmentItem::TimeSig(TimeSig::new(4, 4)),
    );
    measure.add_segment(time);
    let mut chord_segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    for (staff, pitch, accidental) in [(first, 60, Some(AccidentalType::Sharp)), (second, 48, None)]
    {
        let mut chord = Chord::default();
        let mut note = Note::new(pitch, 14);
        note.accidental = accidental.map(Accidental::new);
        chord.notes.push(score.add_note(note));
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        chord_segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
    }
    measure.add_segment(chord_segment);
    score.add_measure(measure);
    let page = render(&score);
    let time_right = bounds(&page, ItemKind::TimeSig)
        .into_iter()
        .map(|b| b.2)
        .max()
        .expect("time signature");
    let mut notes = bounds(&page, ItemKind::Notehead);
    notes.sort_by_key(|b| b.1);
    assert_eq!(notes.len(), 2);
    near(notes[0].0, notes[1].0, "shared notehead x");
    let accidental = bounds(&page, ItemKind::Accidental);
    assert_eq!(accidental.len(), 1);
    near(
        accidental[0].0,
        time_right + 3 * SP / 2,
        "accidental clears the header on both staves",
    );
}

#[test]
fn two_staves_share_a_generated_system_header_origin_and_left_extent() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff_with(part, Staff::new(part));
    let mut opening = two_staff_measure(&mut score, first, second, 0, true, true);
    opening.line_break = true;
    score.add_measure(opening);
    let start = Fraction::new(1, 1);
    let mut second_measure = Measure::new(1, start, Fraction::ONE);
    let mut chord_segment = Segment::new(SegmentType::ChordRest, start, 1);
    for (staff, accidental) in [(first, Some(AccidentalType::Sharp)), (second, None)] {
        let mut chord = Chord::default();
        let mut note = Note::new(60, 14);
        note.accidental = accidental.map(Accidental::new);
        chord.notes.push(score.add_note(note));
        let duration = if staff == first {
            Duration::whole()
        } else {
            Duration::quarter()
        };
        let mut cr = ChordRest::chord(duration);
        cr.kind = ChordRestKind::Chord(chord);
        chord_segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
    }
    second_measure.add_segment(chord_segment);
    score.add_measure(second_measure);
    let page = render(&score);
    let mut clefs = bounds(&page, ItemKind::Clef);
    clefs.sort_by_key(|b| b.1);
    assert_eq!(clefs.len(), 4, "two staves, two systems");
    let generated_right = clefs[3].2.max(clefs[2].2);
    let mut notes = bounds(&page, ItemKind::Notehead);
    notes.sort_by_key(|b| b.1);
    // Notes of the second system are the last two in vertical order.
    let system_notes = &notes[notes.len() - 2..];
    near(
        system_notes[0].0,
        system_notes[1].0 + centred_whole_shift(),
        "same origin on both staves",
    );
    let accidental = bounds(&page, ItemKind::Accidental);
    assert_eq!(accidental.len(), 1);
    near(
        accidental[0].0,
        generated_right + 3 * SP / 2,
        "accidental clears the shared header right",
    );
}

#[test]
fn the_first_system_clefs_stay_at_their_own_left_margin() {
    // The synthetic header clef is not a chord/rest segment: aligning the
    // staves' header segment grids must not push the narrower clef right by
    // another staff's wider clef (fClef vs gClef width difference).
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff_with(part, Staff::new(part));
    let measure = two_staff_measure(&mut score, first, second, 0, true, true);
    score.add_measure(measure);
    let page = render(&score);
    let mut clefs = bounds(&page, ItemKind::Clef);
    clefs.sort_by_key(|b| b.1);
    assert_eq!(clefs.len(), 2);
    near(
        clefs[0].0,
        clefs[1].0,
        "both header clefs at clefLeftMargin",
    );
}

#[test]
fn a_generated_system_with_a_source_time_signature_places_the_arpeggio_after_the_header_gap() {
    // The measure keeps a source time signature after the generated clef
    // (`addHeaderKeySig`); the chord after that time signature is still
    // spaced by `needsHeaderSpacingExceptions` (`horizontalspacing.cpp:
    // 1346-1362, 1404-1417`): arpeggio left = time right + 1.5 sp.
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut first = pitched_measure(
        &mut score,
        0,
        None,
        true,
        Duration::whole(),
        None,
        None,
        60,
        14,
    );
    first.line_break = true;
    score.add_measure(first);
    let start = Fraction::new(1, 1);
    let mut second = Measure::new(1, start, Fraction::ONE);
    let mut time = Segment::new(SegmentType::TimeSig, start, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(3, 4)));
    second.add_segment(time);
    let mut chord = Chord::default();
    chord.notes.push(score.add_note(Note::new(60, 14)));
    chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, start, 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    second.add_segment(seg);
    score.add_measure(second);
    let page = render(&score);
    let mut times = bounds(&page, ItemKind::TimeSig);
    times.sort_by_key(|b| b.1);
    let time_right = times.last().expect("second time signature").2;
    let mut arpeggios = bounds(&page, ItemKind::Arpeggio);
    arpeggios.sort_by_key(|b| b.1);
    let arpeggio_left = arpeggios[0].0;
    near(
        arpeggio_left - time_right,
        3 * SP / 2,
        "arpeggio after the kept source time signature",
    );
}
