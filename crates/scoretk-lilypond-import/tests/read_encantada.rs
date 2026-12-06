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

//! Reduced version of `Encantada.ly`: two `\book`s, a MIDI-only `\score` with
//! `\unfoldRepeats` after each engraved one, and `musicxml2ly`'s nested
//! `\context Staff` inside `PianoStaff`. The first engraved score is the model.

use scoretk_core::model::{ClefType, SegmentItem, SegmentType, StaffId, Track};
use scoretk_lilypond_import::read_lilypond_reporting;

const SOURCE: &str = r#"
\version "2.22.2"
\header { title = "Encantada" }
upper = \relative a' { \numericTimeSignature\time 4/4 \key c \major c'4 d' e' f' }
lower = \relative a' { \numericTimeSignature\time 4/4 \key c \major c4 d e f }
piano = \new PianoStaff <<
    \new Staff <<
        \clef "treble"
        \context Staff <<
            \context Voice = "upper" { \upper }
        >>
    >>
    \new Staff <<
        \clef "bass"
        \context Staff <<
            \context Voice = "lower" { \lower }
        >>
    >>
>>
\book {
    \score { \transpose a g \piano \layout { indent = #0 } }
    \score { \transpose a g \unfoldRepeats \piano \midi { \tempo 4 = 70 } }
}
\book {
    \score {
        <<
            \new ChordNames { c1 }
            \new Staff << \context Staff << \context Voice = "upper" { \upper } >> >>
        >>
        \layout { }
    }
    \score {
        \unfoldRepeats
        <<
            \new ChordNames { c1 }
            \new Staff << \context Staff << \context Voice = "upper" { \upper } >> >>
        >>
        \midi { }
    }
}
"#;

fn clef_at(score: &scoretk_core::model::Score, staff: usize) -> ClefType {
    let track = Track::new(StaffId::from_index(staff), 0);
    score.measures[0]
        .segments
        .iter()
        .filter(|segment| segment.kind.is_clef_type())
        .find_map(|segment| match segment.element(track) {
            Some(SegmentItem::Clef(clef)) => Some(clef.concert),
            _ => None,
        })
        .expect("a clef on the first measure")
}

fn key_at(score: &scoretk_core::model::Score, staff: usize) -> i8 {
    let track = Track::new(StaffId::from_index(staff), 0);
    score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::KeySig)
        .and_then(|segment| match segment.element(track) {
            Some(SegmentItem::KeySig(key)) => Some(key.transposed_key.fifths()),
            _ => None,
        })
        .expect("a key signature on the first measure")
}

#[test]
fn first_engraved_score_gives_one_piano_staff_per_new_staff() {
    let (score, warnings) = read_lilypond_reporting(SOURCE).expect("reading");
    assert_eq!(
        score.staves.len(),
        2,
        "the MIDI and second-book scores must not add staves"
    );
    assert!(
        score.staves[0]
            .brackets
            .iter()
            .any(|bracket| bracket.kind == 1 && bracket.span == 2),
        "PianoStaff is a brace"
    );
    assert_eq!(clef_at(&score, 0), ClefType::G);
    assert_eq!(
        clef_at(&score, 1),
        ClefType::F,
        "the lower staff keeps its bass clef"
    );
    // `\transpose a g` is two semitones down: C major becomes B flat major.
    assert_eq!(key_at(&score, 0), -2);
    assert_eq!(key_at(&score, 1), -2);
    assert_eq!(
        warnings
            .iter()
            .filter(|warning| warning.message.contains("partition supplémentaire ignorée"))
            .count(),
        3,
        "the three other scores are ignored with a warning"
    );
    assert!(
        score.playback.unfold_repeats,
        "the MIDI-only score still drives playback"
    );
}
