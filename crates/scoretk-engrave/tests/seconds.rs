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

//! Seconds (`ChordLayout::layoutChords2`, `chordlayout.cpp:2316-2430`). The
//! expected sides are those of the MuseScore 4.7.4 SVG of the same chords.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Measure, Note, Part, Score,
    Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

const C4: (u8, i8) = (60, 14);
const D4: (u8, i8) = (62, 16);
const E4: (u8, i8) = (64, 18);
const F4: (u8, i8) = (65, 13);
const G4: (u8, i8) = (67, 15);
const C5: (u8, i8) = (72, 14);
const D5: (u8, i8) = (74, 16);
const E5: (u8, i8) = (76, 18);
const F5: (u8, i8) = (77, 13);
const G5: (u8, i8) = (79, 15);
const A5: (u8, i8) = (81, 17);

/// Consecutive chords of one duration from the start of a 4/4 measure;
/// `hidden` names one invisible note.
fn page(chords: &[&[(u8, i8)]], duration: Duration, hidden: Option<u8>) -> DisplayList {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::new(0, 1), Fraction::new(1, 1));
    let mut tick = Fraction::new(0, 1);
    for pitches in chords {
        let mut chord = Chord::default();
        for &(pitch, tpc) in *pitches {
            let mut note = Note::new(pitch, tpc);
            note.visible = hidden != Some(pitch);
            chord.notes.push(score.add_note(note));
        }
        let mut rest = ChordRest::chord(duration);
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        tick += duration.ticks();
    }
    score.add_measure(measure);
    Engraver::from_score(&score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

/// `L` or `R` of its stem for every head, from the top one, chord by chord.
fn sides(page: &DisplayList, sizes: &[usize]) -> Vec<String> {
    let stems = bounds(page, ItemKind::Stem);
    let mut heads = bounds(page, ItemKind::Notehead).into_iter();
    assert_eq!(stems.len(), sizes.len());
    sizes
        .iter()
        .zip(stems)
        .map(|(&size, stem)| {
            heads
                .by_ref()
                .take(size)
                .map(|head| {
                    if head.0 + head.2 < stem.0 + stem.2 {
                        'L'
                    } else {
                        'R'
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn up_stem_seconds_go_right_of_the_stem() {
    let page = page(
        &[&[C4, D4], &[C4, D4, G4], &[C4, D4, E4], &[C4, F4, G4]],
        Duration::quarter(),
        None,
    );
    assert_eq!(sides(&page, &[2, 3, 3, 3]), ["RL", "LRL", "LRL", "RLL"]);
}

#[test]
fn down_stem_seconds_go_left_of_the_stem() {
    let page = page(
        &[&[C5, D5], &[C5, D5, G5], &[C5, D5, E5], &[C5, F5, G5]],
        Duration::quarter(),
        None,
    );
    assert_eq!(sides(&page, &[2, 3, 3, 3]), ["RL", "RRL", "RLR", "RLR"]);
}

#[test]
fn a_beam_imposes_its_direction_on_the_seconds() {
    // E-F alone would take an up stem; the two high notes turn the beam down.
    let page = page(&[&[E4, F4], &[A5], &[A5], &[A5]], Duration::eighth(), None);
    let stems = bounds(&page, ItemKind::Stem);
    let heads = bounds(&page, ItemKind::Notehead);
    // Down stem: F stays right of it, E crosses to the left.
    assert!(heads[0].0 + heads[0].2 > stems[0].0 + stems[0].2);
    assert!(heads[1].0 + heads[1].2 < stems[0].0 + stems[0].2);
}

#[test]
fn a_hidden_note_does_not_mirror_its_neighbour() {
    let page = page(&[&[C5, D5]], Duration::quarter(), Some(D5.0));
    assert_eq!(sides(&page, &[1]), ["R"]);
}

/// The dots of the chord share one column, after the rightmost head.
#[test]
fn dots_follow_the_head_right_of_the_stem() {
    let page = page(
        &[&[C4, D4]],
        Duration::with_dots(DurationType::Quarter, 1),
        None,
    );
    let right = bounds(&page, ItemKind::Notehead)
        .iter()
        .map(|head| head.2)
        .max()
        .unwrap();
    let dots = bounds(&page, ItemKind::Dot);
    assert_eq!(dots.len(), 2);
    assert_eq!(dots[0].0, dots[1].0);
    assert!(dots[0].0 > right);
}
