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

//! Parentheses around noteheads (`ParenthesisLayout::layoutChordParentheses`,
//! `parenthesislayout.cpp:65-87`, `layoutParentheses`, `:89-172`,
//! `setChordValues`, `:443-475`, `createPathAndShape`, `:280-334`,
//! `getParentShape`/`getNoteShape`, `:546-572`).

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRest, ChordRestKind, Duration, DurationType, Fraction,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, EngraveOptions, Engraver, Geometry, ItemKind, PageSpec};

type Box4 = (i32, i32, i32, i32);

#[derive(Clone, Copy, Debug)]
struct NoteSpec {
    pitch: u8,
    tpc: i8,
    parentheses: bool,
    visible: bool,
    accidental: Option<AccidentalType>,
}

impl NoteSpec {
    fn new(pitch: u8, tpc: i8) -> Self {
        Self {
            pitch,
            tpc,
            parentheses: false,
            visible: true,
            accidental: None,
        }
    }

    fn parenthesized(mut self) -> Self {
        self.parentheses = true;
        self
    }

    fn hidden(mut self) -> Self {
        self.visible = false;
        self
    }

    fn sharp(mut self) -> Self {
        self.accidental = Some(AccidentalType::Sharp);
        self
    }
}

#[derive(Clone, Debug)]
struct ChordSpec {
    duration: Duration,
    notes: Vec<NoteSpec>,
}

impl ChordSpec {
    fn quarter(notes: &[NoteSpec]) -> Self {
        Self {
            duration: Duration::quarter(),
            notes: notes.to_vec(),
        }
    }

    fn with_duration(duration: Duration, notes: &[NoteSpec]) -> Self {
        Self {
            duration,
            notes: notes.to_vec(),
        }
    }
}

fn render_with(chords: &[ChordSpec], options: &EngraveOptions) -> DisplayList {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut tick = Fraction::ZERO;
    for spec in chords {
        let mut chord = Chord::default();
        for &note in &spec.notes {
            let mut value = Note::new(note.pitch, note.tpc);
            value.parentheses = note.parentheses;
            value.visible = note.visible;
            value.accidental = note.accidental.map(Accidental::new);
            chord.notes.push(score.add_note(value));
        }
        let mut rest = ChordRest::chord(spec.duration);
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        tick += spec.duration.ticks();
    }
    score.add_measure(measure);
    Engraver::new_with_options(&score, PageSpec::default(), options)
        .expect("engrave")
        .page(0)
}

fn render(chords: &[ChordSpec]) -> DisplayList {
    render_with(chords, &EngraveOptions::default())
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn curves(page: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    page.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Curve(path) if item.kind == ItemKind::Parenthesis => Some(path.bbox()),
            _ => None,
        })
        .collect()
}

fn near(value: i32, expected: i32, tolerance: i32, label: &str) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{label}: {value} vs {expected} (diff {})",
        value - expected
    );
}

fn first_head(page: &DisplayList) -> Box4 {
    let mut heads = bounds(page, ItemKind::Notehead);
    heads.sort_by_key(|b| (b.0, b.1));
    heads[0]
}

#[test]
fn a_lone_note_is_surrounded_by_two_parentheses() {
    let page = render(&[
        ChordSpec::quarter(&[NoteSpec::new(67, 15).parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let head = first_head(&page);
    let parens = curves(&page);
    assert_eq!(parens.len(), 2, "left and right parentheses");
    let left = parens.iter().min_by_key(|b| b.0).unwrap();
    let right = parens.iter().max_by_key(|b| b.0).unwrap();
    assert!(left.2 <= head.0, "left {left:?} before head {head:?}");
    assert!(right.0 >= head.2, "right {right:?} after head {head:?}");
    near(head.0 - left.2, 3 * SP / 10, SP / 20, "left padding");
    near(right.0 - head.2, 3 * SP / 10, SP / 20, "right padding");
    assert!(left.1 < head.1 && left.3 > head.3, "left taller than head");
    assert!(
        right.1 < head.1 && right.3 > head.3,
        "right taller than head"
    );
    let head_centre = (head.1 + head.3) / 2;
    let left_centre = (left.1 + left.3) / 2;
    near(left_centre, head_centre, SP / 20, "left centre");
    // `startY = top - 0.25 sp`, `height = head height + 0.5 sp`.
    near(head.1 - left.1, SP / 4, SP / 20, "start above the head");
    near(left.3 - head.3, SP / 4, SP / 20, "end below the head");
}

#[test]
fn only_the_parenthesized_note_of_a_chord_is_bracketed() {
    // E4, G4 and B4: only G4 is parenthesized.
    let page = render(&[
        ChordSpec::quarter(&[
            NoteSpec::new(64, 18),
            NoteSpec::new(67, 15).parenthesized(),
            NoteSpec::new(71, 19),
        ]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let parens = curves(&page);
    assert_eq!(parens.len(), 2, "one pair for the middle note");
    let mut heads = bounds(&page, ItemKind::Notehead);
    heads.sort_by_key(|b| b.1);
    assert_eq!(heads.len(), 6, "chord of three plus three single notes");
    let middle = heads[1];
    let paren_centre = (parens[0].1 + parens[0].3) / 2;
    let middle_centre = (middle.1 + middle.3) / 2;
    near(paren_centre, middle_centre, SP / 20, "centred on its note");
    // The pair spans the chord width (all heads share the same x here).
    let left = parens.iter().min_by_key(|b| b.0).unwrap();
    let right = parens.iter().max_by_key(|b| b.0).unwrap();
    assert!(left.2 <= heads[0].0, "left paren {left:?} before chord");
    assert!(right.0 >= heads[0].2, "right paren {right:?} after chord");
    // Height is the one note's `getNoteShape` plus 0.5 sp, not the chord's.
    near(
        parens[0].3 - parens[0].1,
        (middle.3 - middle.1) + SP / 2,
        SP / 20,
        "one-note height",
    );
}

#[test]
fn two_adjacent_notes_each_get_their_own_pair() {
    // Two neighbouring heads of a chord, both parenthesized: one
    // `NoteParenthesisInfo` per note (`dom/chord.cpp:1301-1325`, `<Symbol>`
    // per note gives one pair each), so four parenthesis curves.
    let page = render(&[
        ChordSpec::quarter(&[
            NoteSpec::new(72, 14).parenthesized(),
            NoteSpec::new(76, 18).parenthesized(),
        ]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let parens = curves(&page);
    assert_eq!(parens.len(), 4, "two pairs, not one shared pair");
    // Two left curves share the same outer x, two right curves their own.
    let xs: Vec<_> = parens.iter().map(|b| (b.0, b.2)).collect();
    let distinct_left: Vec<_> = {
        let mut v: Vec<_> = xs.iter().map(|&(l, _)| l).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    assert_eq!(
        distinct_left.len(),
        2,
        "two pairs at the same horizontal span"
    );
    let mut centres: Vec<_> = parens.iter().map(|b| (b.1 + b.3) / 2).collect();
    centres.sort_unstable();
    centres.dedup();
    assert_eq!(centres.len(), 2, "each pair has its note's height");
    near(centres[1] - centres[0], SP, SP / 10, "heads a third apart");
}

#[test]
fn two_neighbouring_notes_in_time_each_get_a_pair() {
    let page = render(&[
        ChordSpec::quarter(&[NoteSpec::new(67, 15).parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15).parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let parens = curves(&page);
    assert_eq!(parens.len(), 4, "two separate pairs");
    let mut heads = bounds(&page, ItemKind::Notehead);
    heads.sort_by_key(|b| b.0);
    for head in &heads[..2] {
        let inside: Vec<_> = parens
            .iter()
            .filter(|p| p.2 <= head.0 && p.0 >= head.2 - 4 * SP)
            .collect();
        assert!(!inside.is_empty(), "parentheses around head {head:?}");
    }
}

#[test]
fn an_accidental_is_inside_the_pair_but_outside_its_height() {
    let sharp = render(&[
        ChordSpec::quarter(&[NoteSpec::new(61, 21).sharp().parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let plain = render(&[
        ChordSpec::quarter(&[NoteSpec::new(60, 14).parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let sharp_parens = curves(&sharp);
    let plain_parens = curves(&plain);
    assert_eq!(sharp_parens.len(), 2);
    let accidental = bounds(&sharp, ItemKind::Accidental);
    assert_eq!(accidental.len(), 1);
    let accidental = accidental[0];
    let head = first_head(&sharp);
    let left = sharp_parens.iter().min_by_key(|b| b.0).unwrap();
    let right = sharp_parens.iter().max_by_key(|b| b.0).unwrap();
    assert!(
        left.2 <= accidental.0,
        "left {left:?} before accidental {accidental:?}"
    );
    assert!(accidental.2 <= head.0, "accidental before head");
    assert!(right.0 >= head.2, "right after head");
    assert!(accidental.2 < head.0, "accidental left of head");
    // Height comes from `getNoteShape` (no accidental): same as a plain note.
    let mut sy: Vec<_> = sharp_parens.iter().map(|b| (b.1, b.3)).collect();
    let mut py: Vec<_> = plain_parens.iter().map(|b| (b.1, b.3)).collect();
    sy.sort_unstable();
    py.sort_unstable();
    assert_eq!(sy.len(), py.len());
    for ((st, sb), (pt, pb)) in sy.iter().zip(&py) {
        near(*st, *pt, 4, "same start y as plain note");
        near(*sb, *pb, 4, "same height as plain note");
    }
}

#[test]
fn dots_stay_inside_the_right_parenthesis() {
    let dotted = render(&[
        ChordSpec::with_duration(
            Duration::with_dots(DurationType::Half, 1),
            &[NoteSpec::new(67, 15).parenthesized()],
        ),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let dots = bounds(&dotted, ItemKind::Dot);
    assert_eq!(dots.len(), 1, "one augmentation dot");
    let dot = dots[0];
    let parens = curves(&dotted);
    assert_eq!(parens.len(), 2);
    let right = parens.iter().max_by_key(|b| b.0).unwrap();
    assert!(right.0 > dot.2, "right paren {right:?} after dot {dot:?}");
    // NOTEDOT -> PARENTHESIS internal padding is 0.15 sp.
    near(right.0 - dot.2, 15 * SP / 100, SP / 20, "dot padding");
}

#[test]
fn parentheses_scale_with_a_reduced_staff() {
    let chords = [
        ChordSpec::quarter(&[NoteSpec::new(67, 15).parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ];
    let full = render(&chords);
    let options = EngraveOptions {
        part_mag_percent: vec![(0, 60)],
        ..EngraveOptions::default()
    };
    let small = render_with(&chords, &options);
    let full_head = first_head(&full);
    let small_head = first_head(&small);
    let full_left = curves(&full).into_iter().min_by_key(|b| b.0).unwrap();
    let small_left = curves(&small).into_iter().min_by_key(|b| b.0).unwrap();
    near(
        small_head.0 - small_left.2,
        (full_head.0 - full_left.2) * 6 / 10,
        SP / 20,
        "left gap scaled",
    );
    near(
        small_left.3 - small_left.1,
        (full_left.3 - full_left.1) * 6 / 10,
        SP / 20,
        "height scaled",
    );
}

#[test]
fn a_hidden_note_does_not_draw_its_parentheses() {
    let shown = render(&[
        ChordSpec::quarter(&[NoteSpec::new(67, 15).hidden()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    let hidden = render(&[
        ChordSpec::quarter(&[NoteSpec::new(67, 15).hidden().parenthesized()]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
        ChordSpec::quarter(&[NoteSpec::new(67, 15)]),
    ]);
    assert!(
        curves(&hidden).is_empty(),
        "hidden note draws no parenthesis"
    );
    assert_eq!(hidden, shown, "an invisible head takes the same room");
}

#[test]
fn parentheses_widen_a_tight_segment() {
    let chords = |parenthesized: bool| {
        let mut first = NoteSpec::new(67, 15);
        first.parentheses = parenthesized;
        let mut v = vec![ChordSpec::with_duration(
            Duration::with_dots(DurationType::SixtyFourth, 0),
            &[first],
        )];
        for _ in 0..7 {
            v.push(ChordSpec::with_duration(
                Duration::with_dots(DurationType::SixtyFourth, 0),
                &[NoteSpec::new(67, 15)],
            ));
        }
        v
    };
    let bare = render(&chords(false));
    let with = render(&chords(true));
    let mut bare_heads = bounds(&bare, ItemKind::Notehead);
    let mut with_heads = bounds(&with, ItemKind::Notehead);
    bare_heads.sort_by_key(|b| b.0);
    with_heads.sort_by_key(|b| b.0);
    assert!(
        with_heads[1].0 > bare_heads[1].0,
        "the next head moves right for the right parenthesis: {:?} vs {:?}",
        with_heads[1],
        bare_heads[1]
    );
}
