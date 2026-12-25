// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/chordlayout.cpp`
// (`layoutChords3`, `getNoteListForDots`, `placeDots`) and
// `src/engraving/dom/note.cpp` (`setDotRelativeLine`) of MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! Augmentation-dot line offsets: the note's voice and its dotted neighbours
//! decide the side, not the stem (`chordlayout.cpp:2634-2703`, `:2468-2564`).

use scoretk_core::model::{
    Accidental, AccidentalType, Chord, ChordRest, ChordRestKind, Duration, DurationType, Fraction,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, StemDirection, Track,
};
use scoretk_engrave::atoms;
use scoretk_engrave::{DisplayList, Engraver, ItemKind, SP};

type Box4 = (i32, i32, i32, i32);

/// One note: `(pitch, tpc, accidental)`.
type TestNote = (u8, i8, Option<AccidentalType>);

/// One chord of a segment: `(voice, duration, stem, notes)`.
type TestChord = (u8, Duration, Option<StemDirection>, Vec<TestNote>);

fn score(segments: &[(Fraction, Vec<TestChord>)]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    for (tick, chords) in segments {
        let mut segment = Segment::new(SegmentType::ChordRest, *tick, 1);
        for (voice, duration, stem, notes) in chords {
            let mut chord = Chord::default();
            if let Some(stem) = stem {
                chord.engraving.stem = *stem;
            }
            for &(pitch, tpc, accidental) in notes {
                let mut note = Note::new(pitch, tpc);
                note.accidental = accidental.map(Accidental::new);
                chord.notes.push(score.add_note(note));
            }
            let mut rest = ChordRest::chord(*duration);
            rest.kind = ChordRestKind::Chord(chord);
            segment.set_element(
                Track::from_raw(u32::from(*voice)),
                SegmentItem::ChordRest(rest),
            );
        }
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn dotted(dots: u8) -> Duration {
    Duration::with_dots(DurationType::Quarter, dots)
}

/// `(voice, line, dot_offset)` of every note in measure 0, in atom order.
fn offsets(score: &Score) -> Vec<(u32, i32, i32)> {
    let all = atoms::compute(score);
    all[0][0]
        .events
        .iter()
        .flat_map(|event| {
            event.chord.as_ref().map_or_else(Vec::new, |chord| {
                chord
                    .notes
                    .iter()
                    .map(|note| (event.voice, note.line, note.dot_offset))
                    .collect()
            })
        })
        .collect()
}

fn offset_at(score: &Score, voice: u32, line: i32) -> i32 {
    offsets(score)
        .into_iter()
        .find(|&(event_voice, note_line, _)| event_voice == voice && note_line == line)
        .unwrap_or_else(|| panic!("no note at voice {voice}, line {line}"))
        .2
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn top_line(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|bbox| (bbox.1 + bbox.3) / 2)
        .min()
        .expect("staff line")
}

/// Centre y of the first dot.
fn dot_y(page: &DisplayList) -> i32 {
    let dot = bounds(page, ItemKind::Dot)[0];
    (dot.1 + dot.3) / 2
}

const G4: (u8, i8) = (67, 15); // line 6 (3.0 sp)
const A4: (u8, i8) = (69, 17); // line 5 (second above G4)
const E4: (u8, i8) = (64, 18); // line 8 (third below G4)
const F4: (u8, i8) = (65, 13); // line 7 (second below G4)
const C4: (u8, i8) = (60, 14); // line 10 (5.0 sp)

#[test]
fn voice_one_with_a_down_stem_on_a_line_moves_the_dot_up() {
    // One voice: `layoutChords3` falls back to voice parity, voice 1 -> UP
    // (`chordlayout.cpp:2699-2701`), so `placeDots` moves the dot by -1.
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            0,
            dotted(1),
            Some(StemDirection::Down),
            vec![(G4.0, G4.1, None)],
        )],
    )]);
    assert_eq!(offset_at(&score, 0, 6), -1);
    let page = page(&score);
    let note = bounds(&page, ItemKind::Notehead)[0];
    let note_y = (note.1 + note.3) / 2;
    let dot = dot_y(&page);
    assert!(
        (note_y - dot - SP / 2).abs() <= 4,
        "the dot must move up half a space: dot {dot}, note {note_y}"
    );
}

#[test]
fn voice_two_on_a_line_moves_the_dot_down() {
    // Voice 2 (odd): AUTO falls back to DOWN (`chordlayout.cpp:2699-2701`).
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            1,
            dotted(1),
            Some(StemDirection::Up),
            vec![(G4.0, G4.1, None)],
        )],
    )]);
    assert_eq!(offset_at(&score, 1, 6), 1);
    let page = page(&score);
    let note = bounds(&page, ItemKind::Notehead)[0];
    let note_y = (note.1 + note.3) / 2;
    let dot = dot_y(&page);
    assert!(
        (dot - note_y - SP / 2).abs() <= 4,
        "the dot must move down half a space: dot {dot}, note {note_y}"
    );
}

#[test]
fn a_second_above_moves_the_dot_down() {
    // `layoutChords3`: on a line, intervalAbove == 1 and intervalBelow != 1
    // selects DOWN (`chordlayout.cpp:2672-2676`).
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            0,
            dotted(1),
            Some(StemDirection::Up),
            vec![(G4.0, G4.1, None), (A4.0, A4.1, None)],
        )],
    )]);
    assert_eq!(offset_at(&score, 0, 5), 0, "the space note keeps its space");
    assert_eq!(offset_at(&score, 0, 6), 1, "the line note moves down");
}

#[test]
fn a_second_below_moves_the_dot_up() {
    // `layoutChords3`: intervalBelow == 1 and intervalAbove != 1 selects UP
    // (`chordlayout.cpp:2677-2679`).
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            0,
            dotted(1),
            Some(StemDirection::Down),
            vec![(G4.0, G4.1, None), (F4.0, F4.1, None)],
        )],
    )]);
    assert_eq!(offset_at(&score, 0, 6), -1, "the line note moves up");
    assert_eq!(offset_at(&score, 0, 7), 0);
}

#[test]
fn a_three_note_chord_of_thirds_and_a_second_places_each_dot() {
    // E4-G4-A4: E4 line 8 and G4 line 6 are a third apart, G4-A4 a second.
    // `layoutChords3` sets G4 DOWN from its second above and A4 (space) UP;
    // `placeDots` then flips E4 to +1 because G4's own slot 7 is occupied
    // (`chordlayout.cpp:2519-2541`).
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            0,
            dotted(1),
            Some(StemDirection::Up),
            vec![(E4.0, E4.1, None), (G4.0, G4.1, None), (A4.0, A4.1, None)],
        )],
    )]);
    assert_eq!(offset_at(&score, 0, 5), 0, "the space note A4");
    assert_eq!(offset_at(&score, 0, 6), 1, "G4, the second below A4");
    assert_eq!(offset_at(&score, 0, 8), 1, "E4, flipped by G4's dot slot");
}

#[test]
fn two_dotted_voices_on_different_lines_keep_separate_dots() {
    // Voice 1 up on G4 (line 6) and voice 2 down on E4 (line 8), a third
    // apart: `layoutChords3` gives each note its voice parity direction
    // (`chordlayout.cpp:2699-2701`), and `placeDots` places the top voice at
    // -1 and the bottom voice at +1 (`:2495-2540`).
    let score = score(&[(
        Fraction::ZERO,
        vec![
            (
                0,
                dotted(1),
                Some(StemDirection::Up),
                vec![(G4.0, G4.1, None)],
            ),
            (
                1,
                dotted(1),
                Some(StemDirection::Down),
                vec![(E4.0, E4.1, None)],
            ),
        ],
    )]);
    assert_eq!(offset_at(&score, 0, 6), -1);
    assert_eq!(offset_at(&score, 1, 8), 1);
    let page = page(&score);
    let dots: Vec<Box4> = bounds(&page, ItemKind::Dot);
    assert_eq!(dots.len(), 2);
    let mut ys: Vec<i32> = dots.iter().map(|bbox| (bbox.1 + bbox.3) / 2).collect();
    ys.sort_unstable();
    assert!(
        (ys[1] - ys[0] - 2 * SP).abs() <= 4,
        "the two dots sit at lines 5 and 9 (two spaces apart): {ys:?}"
    );
}

#[test]
fn a_unison_inside_one_chord_moves_the_second_dot_two_lines() {
    // Two notes on the same space (A4 and A#4 both on line 5) inside one
    // down-stem voice-2 chord: `placeDots` keeps the first on the space and
    // sends the second two half-spaces down because `adjustDown` is true
    // (`chordlayout.cpp:2549-2560`).
    let score = score(&[(
        Fraction::ZERO,
        vec![(
            1,
            dotted(1),
            Some(StemDirection::Down),
            vec![(69, 17, None), (70, 24, None)],
        )],
    )]);
    let notes = offsets(&score);
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0], (1, 5, 0));
    assert_eq!(notes[1], (1, 5, 2));
}

#[test]
fn an_accidental_after_a_dot_below_clears_the_real_glyph_box() {
    // Voice 2 dotted quarter on G4 (dot below at line 7, y = 3.5 sp); the
    // next note C4 (line 10, y = 5 sp) carries a natural whose top overlaps
    // that dot glyph box. The accidental must sit `NOTEDOT -> ACCIDENTAL`
    // after the dot's actual right edge (`paddingtable.cpp:98`,
    // `tlayout.cpp:4110-4125`), not after the old notehead band.
    let dotted_eighth = Duration::with_dots(DurationType::Eighth, 1);
    let score = score(&[
        (
            Fraction::ZERO,
            vec![(
                1,
                dotted_eighth,
                Some(StemDirection::Up),
                vec![(G4.0, G4.1, None)],
            )],
        ),
        (
            dotted_eighth.ticks(),
            vec![(
                1,
                Duration::with_dots(DurationType::Eighth, 0),
                Some(StemDirection::Up),
                vec![(C4.0, C4.1, Some(AccidentalType::Natural))],
            )],
        ),
    ]);
    assert_eq!(offset_at(&score, 1, 6), 1, "the dot moves below its line");
    let page = page(&score);
    let dot = bounds(&page, ItemKind::Dot)[0];
    let accidental = bounds(&page, ItemKind::Accidental)[0];
    let gap = accidental.0 - dot.2;
    let padding = SP * 35 / 100;
    assert!(
        (gap - padding).abs() <= 4,
        "the accidental must clear the real dot box by 0.35 sp: gap {gap}, padding {padding}"
    );
    // The dot's glyph box is no longer the full head-height band: its centre
    // sits 0.5 sp below the note's line.
    let line_y = top_line(&page) + 6 * (SP / 2);
    let dot_center = (dot.1 + dot.3) / 2;
    assert!(
        (dot_center - (line_y + SP / 2)).abs() <= 4,
        "dot centre {dot_center} vs line {line_y}"
    );
}
