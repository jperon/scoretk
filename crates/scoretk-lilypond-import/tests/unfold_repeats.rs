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

//! Non-régression du déroulement des reprises lues depuis LilyPond.
//!
//! Un `\bar "|."` peut suivre un `\repeat volta` : la fermeture porte à la fois
//! les points de reprise et le trait épais final, avec le compteur de lectures.
//! Ces tests vérifient que la barre gravée garde les points et que le MIDI
//! déplie quand même la reprise, sans toucher aux voltas.

use scoretk_core::model::{BarLineType, SegmentItem};
use scoretk_lilypond_import::{
    read_lilypond, read_lilypond_with_includes, read_lilypond_with_options, LyReadOptions,
};
use scoretk_midi_export::write_midi_with_timemap;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/ly/alde-friezen/"
);

/// Hauteurs des attaques d'un fichier SMF (canal 10 exclu, vélocité nulle
/// exclue), dans l'ordre d'exécution.
fn note_pitches(bytes: &[u8]) -> Vec<u8> {
    let smf = midly::Smf::parse(bytes).expect("SMF valide");
    let mut pitches = Vec::new();
    for track in &smf.tracks {
        for event in track {
            if let midly::TrackEventKind::Midi {
                channel,
                message: midly::MidiMessage::NoteOn { key, vel },
            } = event.kind
            {
                if vel.as_int() > 0 && channel.as_int() != 9 {
                    pitches.push(key.as_int());
                }
            }
        }
    }
    pitches
}

#[test]
fn partituer_barre_finale_et_reprise_dépliée() {
    let source = std::fs::read_to_string(format!("{CORPUS}partituer.ly")).expect("partituer.ly");
    let included = std::fs::read_to_string(format!("{CORPUS}noaten.ily")).expect("noaten.ily");
    let (score, _) = read_lilypond_with_includes(&source, &mut |name, _| {
        (name == "noaten.ily").then(|| included.clone())
    })
    .expect("lecture avec include");

    // `\repeat volta 4 { … } \bar "|."` : la mesure ferme bien une reprise à
    // quatre lectures. `EndRepeat` garde les points de reprise et le trait
    // épais de la barre finale (`:|.`), sans casser le déroulement ci-dessous.
    assert_eq!(score.measures[0].start_bar_line, BarLineType::StartRepeat);
    let last = score.measures.last().expect("dernière mesure");
    assert_eq!(last.end_bar_line, BarLineType::EndRepeat);
    assert_eq!(last.repeat_count, 4);

    let reference = std::fs::read(format!("{CORPUS}partituer.ref.mid")).expect("référence MIDI");
    let expected = note_pitches(&reference);
    assert_eq!(expected.len(), 332, "référence LilyPond");

    let (midi, timeline) = write_midi_with_timemap(&score).expect("MIDI");
    assert_eq!(
        note_pitches(&midi),
        expected,
        "les quatre couplets sont joués"
    );

    // `convertWithTimeline` et `convert(..., { to: 'midi' })` passent par le
    // même rendu : les octets doivent rester identiques.
    assert_eq!(
        midi,
        scoretk_midi_export::write_midi(&score).expect("MIDI simple")
    );
    assert_eq!(timeline.measures.len(), 100, "25 mesures × 4 passages");
    assert_eq!(
        timeline
            .measures
            .iter()
            .map(|measure| measure.pass)
            .collect::<Vec<_>>(),
        (1..=4)
            .flat_map(|pass| std::iter::repeat_n(pass, 25))
            .collect::<Vec<_>>(),
        "chaque mesure est jouée aux quatre passages"
    );
}

/// Réduction de `read_encantada.rs` : `--ly-score 0` est la première partition
/// gravée, avec une reprise à deux passages et deux `\alternative`.
const ENCANTADA: &str = r#"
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

#[test]
fn encantada_score_zero_joue_chaque_alternative_une_fois() {
    let (score, _) = read_lilypond_with_options(
        ENCANTADA,
        &LyReadOptions {
            score: Some(0),
            ..LyReadOptions::default()
        },
    )
    .expect("lecture de la première partition");

    // Cinq mesures écrites : lever, corps de la reprise, deux alternatives,
    // et la mesure finale. Le corps est rejoué, chaque alternative ne l'est
    // qu'une fois : six mesures jouées.
    assert_eq!(score.measures.len(), 5);
    assert_eq!(score.measures[2].repeat_count, 2);
    let (_, timeline) = write_midi_with_timemap(&score).expect("MIDI");
    assert_eq!(
        timeline
            .measures
            .iter()
            .map(|measure| measure.measure)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 1, 3, 4],
        "corps rejoué, puis l'alternative 2 et la mesure finale"
    );
    assert_eq!(
        timeline
            .measures
            .iter()
            .map(|measure| measure.pass)
            .collect::<Vec<_>>(),
        vec![1, 1, 1, 2, 2, 2],
        "deux passages"
    );
}

/// `\bar "|."` juste après un `\repeat volta` : la fin de reprise garde ses
/// deux points et son trait épais final, et le compteur joue toujours deux
/// passages.
#[test]
fn barre_finale_apres_reprise_garde_les_points() {
    let score = read_lilypond(
        r#"\score { \fixed c' { \time 4/4
            \repeat volta 2 { c'4 d' e' f' }
            \bar "|."
        } }"#,
    )
    .expect("lecture");
    assert_eq!(score.measures.len(), 1);
    let measure = &score.measures[0];
    assert_eq!(measure.start_bar_line, BarLineType::StartRepeat);
    assert_eq!(measure.end_bar_line, BarLineType::EndRepeat);
    assert_eq!(measure.repeat_count, 2);
    assert!(
        measure.segments.iter().any(|segment| {
            segment.tick == measure.end_tick()
                && segment.iter_elements().any(|(_, item)| {
                    matches!(item, SegmentItem::BarLine(bar)
                        if bar.kind == BarLineType::EndRepeat)
                })
        }),
        "le segment final synchronisé porte aussi la fin de reprise"
    );
    let (_, timeline) = write_midi_with_timemap(&score).expect("MIDI");
    assert_eq!(timeline.measures.len(), 2, "deux passages joués");
}

/// Un `\bar "||"` au même tick que la fin de reprise (et un autre à l'intérieur
/// de la mesure) ne doit ni effacer les points de reprise ni déplacer la
/// double barre interne.
#[test]
fn double_barre_avant_la_fin_de_reprise_garde_les_points() {
    let score = read_lilypond(
        r#"\score { \fixed c' { \time 4/4
            \repeat volta 2 { c'4 d' \bar "||" e' f' \bar "||" }
            \bar "|."
        } }"#,
    )
    .expect("lecture");
    let measure = &score.measures[0];
    assert_eq!(measure.end_bar_line, BarLineType::EndRepeat);
    assert_eq!(measure.repeat_count, 2);
    assert!(
        measure.segments.iter().any(|segment| {
            segment.tick == scoretk_core::model::Fraction::new(1, 2)
                && segment.iter_elements().any(|(_, item)| {
                    matches!(item, SegmentItem::BarLine(bar)
                        if bar.kind == BarLineType::Double)
                })
        }),
        "la double barre au milieu de la mesure reste à son tick"
    );
    let (_, timeline) = write_midi_with_timemap(&score).expect("MIDI");
    assert_eq!(timeline.measures.len(), 2, "deux passages joués");
}
