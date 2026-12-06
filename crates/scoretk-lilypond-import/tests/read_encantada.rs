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
//! Both engraved scores also carry `\repeat volta`/`\alternative`, the second
//! one beside a parallel `ChordNames` grid with its own repeats, under
//! `\transpose a g`.

use scoretk_core::model::{
    BarLineType, ClefType, Score, SegmentItem, SegmentType, Spanner, SpannerType, StaffId, Track,
};
use scoretk_lilypond_import::{
    read_lilypond, read_lilypond_reporting, read_lilypond_with_options, LyReadOptions,
};

const SOURCE: &str = r#"
\version "2.22.2"
\header { title = "Encantada" }
upper = \relative a' { \numericTimeSignature\time 4/4 \key c \major c'4 d' e' f' }
lower = \relative a' { \numericTimeSignature\time 4/4 \key c \major c4 d e f }
theme = \fixed c' { \numericTimeSignature\time 4/4 \key c \major
    \partial 4. a16 b16 c8 b16 a16
    \repeat volta 2 { c4 d e f | }
    \alternative { { g4 a b c | } { g4 a b c | } }
    d1
}
accords = \chordmode {
    s4.
    \repeat volta 2 { c4 c c c g4 g g g }
    \alternative { { a4:m a:m a:m a:m } { a4:m a:m a:m a:m } }
    c4 c c c
}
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
            \context Voice = "theme" { \theme }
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
            \new ChordNames { \set chordChanges = ##t \accords }
            \new Staff << \context Staff << \context Voice = "theme" { \theme } >> >>
        >>
        \layout { }
    }
    \score {
        \unfoldRepeats
        <<
            \new ChordNames { \set chordChanges = ##t \accords }
            \new Staff << \context Staff << \context Voice = "theme" { \theme } >> >>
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

/// Number of repeat start/end bars, including those carried by a segment
/// inside a measure (`a16 \repeat volta 2`).
fn repeat_bars(score: &Score) -> (usize, usize) {
    let mut starts = score
        .measures
        .iter()
        .filter(|measure| measure.start_bar_line.is_repeat_start())
        .count();
    let mut ends = score
        .measures
        .iter()
        .filter(|measure| measure.end_bar_line.is_repeat_end())
        .count();
    for measure in &score.measures {
        for segment in &measure.segments {
            if segment.kind != SegmentType::BarLine {
                continue;
            }
            for (_, item) in segment.iter_elements() {
                if let SegmentItem::BarLine(bar) = item {
                    if bar.kind.is_repeat_start() {
                        starts += 1;
                    }
                    if bar.kind.is_repeat_end() {
                        ends += 1;
                    }
                }
            }
        }
    }
    (starts, ends)
}

fn voltas(score: &Score) -> Vec<&Spanner> {
    score
        .spanners
        .iter()
        .filter(|spanner| spanner.kind == SpannerType::Volta)
        .collect()
}

fn assert_one_volta_repetition(score: &Score) {
    let (starts, ends) = repeat_bars(score);
    assert_eq!(starts, 1, "one start-repeat bar: {score:?}");
    assert_eq!(ends, 1, "one end-repeat bar: {score:?}");
    let found = voltas(score);
    assert_eq!(found.len(), 2, "two alternatives: {score:?}");
    assert_eq!(found[0].text.as_deref(), Some("1."));
    assert_eq!(found[1].text.as_deref(), Some("2."));
    assert_eq!(
        found[0].volta.as_ref().map(|info| info.endings.as_slice()),
        Some(&[1][..])
    );
    assert_eq!(
        found[1].volta.as_ref().map(|info| info.endings.as_slice()),
        Some(&[2][..])
    );
    // La première alternative se ferme sur la barre `:|`, la dernière reste
    // ouverte à droite : c'est ce que le graveur utilise pour les crochets.
    assert_eq!(found[0].volta.as_ref().map(|info| info.closed), Some(true));
    assert_eq!(found[1].volta.as_ref().map(|info| info.closed), Some(false));
}

#[test]
fn engraved_repeats_and_voltas_survive_transpose_and_chordnames() {
    let (piano, _) = read_lilypond_reporting(SOURCE).expect("first score");
    // The repeat is in the second staff of the PianoStaff: collecting the
    // sections from the first staff only used to drop it entirely.
    assert_one_volta_repetition(&piano);

    let options = LyReadOptions {
        score: Some(2),
        ..LyReadOptions::default()
    };
    let (grid, _) = read_lilypond_with_options(SOURCE, &options).expect("second-book score");
    // `\transpose a g` and the parallel `ChordNames` (which has its own
    // repeats) leave the engraved voice's bars and voltas intact.
    assert_one_volta_repetition(&grid);
    assert_eq!(grid.staves.len(), 1);
    let xml = scoretk_musicxml_export::export_musicxml(&grid).expect("MusicXML");
    assert!(
        xml.contains(r#"<ending number="1" type="stop"/>"#)
            && xml.contains(r#"<ending number="2" type="discontinue"/>"#),
        "the last alternative must not be closed on export"
    );
    assert!(
        grid.measures
            .iter()
            .any(|measure| measure.segments.iter().any(|segment| {
                segment.annotations.iter().any(|annotation| {
                    matches!(
                        annotation.annotation,
                        scoretk_core::model::Annotation::Harmony(_)
                    )
                })
            })),
        "the ChordNames grid is still read"
    );
}

#[test]
fn chordnames_and_voice_repeats_are_both_read() {
    // Minimal version of the second-book score: a ChordNames context with its
    // own `\repeat volta`/`\alternative` beside a voice with the same shape.
    let source = r#"
\score {
    <<
        \new ChordNames { \chordmode {
            \repeat volta 2 { c4 d e f }
            \alternative { { g4 } { a4 } }
        } }
        \new Staff { \fixed c' {
            \time 4/4
            \repeat volta 2 { c4 d e f }
            \alternative { { g4 } { a4 } }
            b1
        } }
    >>
}
"#;
    let score = read_lilypond(source).expect("reading");
    assert_eq!(repeat_bars(&score).0, 1);
    assert_eq!(voltas(&score).len(), 2);
    assert_eq!(
        voltas(&score)
            .iter()
            .map(|spanner| spanner.text.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("1."), Some("2.")]
    );
}

#[test]
fn a_repeat_after_a_bare_note_keeps_its_bar_and_voltas() {
    // `musicxml2ly` often writes `a16 \repeat volta 2 { … }`: the body starts
    // in the middle of the measure, so the repeat bar is a segment there.
    let source = "\\score { \\fixed c' { \\time 4/4 c16 \\repeat volta 2 { c4 d e f } \
                 \\alternative { { g4 } { a4 } } b1 } }";
    let score = read_lilypond(source).expect("reading");
    assert_eq!(repeat_bars(&score), (1, 1));
    let start = score.measures[0]
        .segments
        .iter()
        .find(|segment| {
            segment.kind == SegmentType::BarLine
                && segment.iter_elements().any(|(_, item)| {
                    matches!(item, SegmentItem::BarLine(bar)
                        if bar.kind == BarLineType::StartRepeat)
                })
        })
        .expect("a start-repeat segment at the repeat's tick");
    assert_eq!(start.tick, scoretk_core::model::Fraction::new(1, 16));
    assert_eq!(voltas(&score).len(), 2);
}
