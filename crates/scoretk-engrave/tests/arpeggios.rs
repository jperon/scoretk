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

//! Arpeggios (`tlayout.cpp:763`, `chordlayout.cpp:120-300`). The expected
//! values come from the MuseScore 4.7.4 SVG of `signe-arpeges`, unless a test
//! says otherwise.

use scoretk_core::model::{
    Accidental, AccidentalType, Arpeggio, ArpeggioType, Chord, ChordRest, ChordRestKind, Duration,
    Fraction, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

/// 0.05 sp.
const EPS: i32 = SP / 20;

const C4: (u8, i8) = (60, 14);
const E4: (u8, i8) = (64, 18);
const G4: (u8, i8) = (67, 15);
const A3: (u8, i8) = (57, 17);
const F4: (u8, i8) = (65, 13);
const B4: (u8, i8) = (71, 19);
const C5: (u8, i8) = (72, 14);
const E5: (u8, i8) = (76, 18);
const G5: (u8, i8) = (79, 15);

/// One 4/4 measure of quarter chords, then whatever `edit` changes.
fn score(chords: &[&[(u8, i8)]], mut edit: impl FnMut(usize, &mut Chord, &mut [Note])) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::new(0, 1), Fraction::new(1, 1));
    for (index, pitches) in chords.iter().enumerate() {
        let tick = Fraction::new(index as i64, 4);
        let mut chord = Chord::default();
        let mut notes: Vec<Note> = pitches.iter().map(|&(p, t)| Note::new(p, t)).collect();
        edit(index, &mut chord, &mut notes);
        for note in notes {
            chord.notes.push(score.add_note(note));
        }
        let mut rest = ChordRest::chord(Duration::quarter());
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn arpeggiated(pitches: &[(u8, i8)], kind: ArpeggioType) -> DisplayList {
    page(&score(&[pitches], |_, chord, _| {
        chord.arpeggio = Some(Arpeggio::new(kind));
    }))
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn union(boxes: &[Box4]) -> Box4 {
    boxes
        .iter()
        .copied()
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .expect("boxes")
}

/// Centre of the top staff line.
fn top_line(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|b| (b.1 + b.3) / 2)
        .min()
        .expect("staff")
}

fn near(value: i32, expected: i32) {
    assert!((value - expected).abs() <= EPS, "{value} != {expected}");
}

/// `x` hundredths of a staff space.
fn sp(x: i32) -> i32 {
    x * SP / 100
}

/// Top and bottom under the top line, gap to the leftmost head, glyph count.
fn check(page: &DisplayList, top: i32, bottom: i32, gap: i32, glyphs: usize) {
    let boxes = bounds(page, ItemKind::Arpeggio);
    assert_eq!(boxes.len(), glyphs);
    let sign = union(&boxes);
    let line = top_line(page);
    near(sign.1 - line, sp(top));
    near(sign.3 - line, sp(bottom));
    near(union(&bounds(page, ItemKind::Notehead)).0 - sign.2, sp(gap));
}

#[test]
fn a_plain_arpeggio_stands_clear_of_the_ledger_line() {
    // First chord of the witness: ledger line, 0.3 + 0.33 sp.
    let page = arpeggiated(&[C4, E4, G4, C5], ArpeggioType::Normal);
    check(&page, 81, 539, 63, 5);
}

#[test]
fn the_arrow_points_up_or_down() {
    let up = arpeggiated(&[E4, G4, B4], ArpeggioType::Up);
    check(&up, 156, 444, 40, 3);
    let down = arpeggiated(&[C5, E5, G5], ArpeggioType::Down);
    check(&down, -112, 177, 40, 3);
    // The arrow, the widest glyph, is the top one going up, the bottom one
    // going down.
    let widest = |page: &DisplayList| {
        let boxes = bounds(page, ItemKind::Arpeggio);
        let sign = union(&boxes);
        let arrow = *boxes.iter().max_by_key(|b| b.2 - b.0).expect("glyph");
        (arrow.1 == sign.1, arrow.3 == sign.3)
    };
    assert_eq!(widest(&up), (true, false));
    assert_eq!(widest(&down), (false, true));
}

#[test]
fn a_bracket_is_three_strokes_around_the_chord() {
    // `tlayout.cpp:887` and `tdraw.cpp:536-546`: hook 0.8 sp, pen 0.18 sp,
    // from half a pen above the top head to the bottom one. C5 E5 G5.
    let page = arpeggiated(&[C5, E5, G5], ArpeggioType::Bracket);
    let boxes = bounds(&page, ItemKind::Arpeggio);
    assert_eq!(boxes.len(), 3);
    let sign = union(&boxes);
    near(sign.2 - sign.0, sp(89));
    // Top head G5 is one line above the staff: -0.5 - 0.5 sp, less half the
    // pen (`calcTop`) and the pen itself.
    near(sign.1 - top_line(&page), sp(-118));
    near(union(&bounds(&page, ItemKind::Notehead)).0 - sign.2, sp(40));
}

#[test]
fn accidentals_stay_between_the_arpeggio_and_the_heads() {
    // `chordlayout.cpp`: gap = 0.3 sp from the accidental's left edge.
    let page = page(&score(&[&[E4, G4, B4]], |_, chord, notes| {
        chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
        notes[1].accidental = Some(Accidental::new(AccidentalType::Sharp));
    }));
    let sign = union(&bounds(&page, ItemKind::Arpeggio));
    let accidental = union(&bounds(&page, ItemKind::Accidental));
    near(accidental.0 - sign.2, sp(30));
}

#[test]
fn the_spacing_keeps_room_for_the_arpeggio() {
    // `paddingtable.cpp:58-133`: 0.65 sp after a bar line or a clef, 0.6 sp
    // after a note.
    let chords: &[&[(u8, i8)]] = &[&[E4, G4, B4], &[E4, G4, B4]];
    let plain = page(&score(chords, |_, _, _| {}));
    let spread = page(&score(chords, |_, chord, _| {
        chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Up));
    }));
    let heads = |page: &DisplayList| {
        let mut x: Vec<i32> = bounds(page, ItemKind::Notehead)
            .iter()
            .map(|b| b.0)
            .collect();
        x.sort_unstable();
        x.dedup();
        x
    };
    assert!(heads(&spread)[0] > heads(&plain)[0]);
    let first_head = bounds(&spread, ItemKind::Notehead)
        .iter()
        .filter(|b| b.0 == heads(&spread)[0])
        .map(|b| b.2)
        .max()
        .expect("head");
    let second = bounds(&spread, ItemKind::Arpeggio)
        .iter()
        .map(|b| b.0)
        .filter(|&x| x > heads(&spread)[0])
        .min()
        .expect("second arpeggio");
    assert!(
        second - first_head >= sp(60) - EPS,
        "{}",
        second - first_head
    );
}

#[test]
fn a_hidden_arpeggio_changes_nothing() {
    let chords: &[&[(u8, i8)]] = &[&[A3, C4, F4]];
    let plain = page(&score(chords, |_, _, _| {}));
    let hidden = page(&score(chords, |_, chord, _| {
        let mut arpeggio = Arpeggio::new(ArpeggioType::Normal);
        arpeggio.visible = false;
        chord.arpeggio = Some(arpeggio);
    }));
    assert_eq!(plain.items, hidden.items);
}

#[test]
fn a_small_staff_reduces_the_arpeggio() {
    // `tlayout.cpp:865`: the sign takes the staff's magnitude.
    let small = |mag: i32| {
        let mut score = score(&[&[E4, G4, B4]], |_, chord, _| {
            chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
        });
        score.staves[0].small = mag != 1024;
        let sign = union(&bounds(&page(&score), ItemKind::Arpeggio));
        (sign.2 - sign.0, sign.3 - sign.1)
    };
    let (full, reduced) = (small(1024), small(717));
    near(reduced.0, full.0 * 7 / 10);
    near(reduced.1, full.1 * 7 / 10);
}

#[test]
fn an_arpeggio_follows_its_chord_to_the_other_staff() {
    // `chordlayout.cpp`: the sign belongs to the chord, so it is laid out on
    // the staff the chord is moved to. The model has no arpeggio spanning two
    // chords (`Arpeggio::span`), so that case is not drawn as one sign.
    let pitches: &[(u8, i8)] = &[C4, E4, G4];
    let moved = |step: i8| {
        let mut score = score(&[pitches], |_, chord, _| {
            chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
            chord.staff_move = step;
        });
        let part = score.staves[0].part;
        score.add_staff_with(part, Staff::new(part));
        let page = page(&score);
        (
            union(&bounds(&page, ItemKind::Arpeggio)),
            union(&bounds(&page, ItemKind::Notehead)),
            top_line(&page),
        )
    };
    let (home, _, home_top) = moved(0);
    let (sign, heads, top) = moved(1);
    assert!(sign.1 - top > home.1 - home_top + sp(400), "{sign:?}");
    assert!((sign.1 - heads.1).abs() < sp(50), "{sign:?} {heads:?}");
    assert!((sign.3 - heads.3).abs() < sp(50), "{sign:?} {heads:?}");
    assert!(heads.0 > sign.2, "{sign:?} {heads:?}");
}
