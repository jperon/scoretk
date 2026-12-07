// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it under
// the terms of the GNU General Public License version 3 as published by the
// Free Software Foundation.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Ligatures lues : `[ … ]` manuelles et `autoBeaming` faux.
//!
//! Le modèle porte le mode de ligature de chaque accord
//! (`BeamMode`, `engraving/types/types.h` de MuseScore) : LilyPond n'a pas de
//! modèle équivalent, mais `Beam_engraver` décide à la fois des ligatures
//! manuelles (`lily/beam-engraver.cc`) et des automatiques, gouvernées par
//! `autoBeaming` (`ly/engraver-init.ly`).

use scoretk_core::model::{BeamMode, ChordRestKind, Score, SegmentItem, Track, VOICES};
use scoretk_lilypond_import::read_lilypond;

/// Lit une musique dans une portée unique, en mode `\fixed c'`.
fn lire(music: &str) -> Score {
    let source = format!(
        "\\version \"2.24.0\"\n\
         \\language \"english\"\n\
         \\score {{ \\new Staff {{ \\fixed c' {{ {music} }} }} }}\n"
    );
    read_lilypond(&source).unwrap_or_else(|error| panic!("lecture : {error}"))
}

/// Modes de ligature des accords (les silences de comblement sont ignorés),
/// dans l'ordre temps puis piste.
fn modes(score: &Score) -> Vec<BeamMode> {
    let mut found = Vec::new();
    for (measure_index, measure) in score.measures.iter().enumerate() {
        for segment in &measure.segments {
            for raw in 0..score.staves.len() * VOICES {
                let Some(SegmentItem::ChordRest(chord_rest)) =
                    segment.element(Track::from_raw(raw as u32))
                else {
                    continue;
                };
                if matches!(chord_rest.kind, ChordRestKind::Chord(_)) {
                    found.push((
                        measure_index,
                        segment.tick,
                        raw,
                        chord_rest.engraving.beam_mode,
                    ));
                }
            }
        }
    }
    found.sort_by_key(|(measure, tick, raw, _)| (*measure, *tick, *raw));
    found.into_iter().map(|(_, _, _, mode)| mode).collect()
}

#[test]
fn auto_beam_off_interdit_toutes_les_ligatures() {
    // Cas mesuré : aucune des croches ni doubles croches n'est ligaturée, la
    // noire finale n'a pas de hampe à ligaturer.
    let source = "\\version \"2.24.0\"\n\
         \\score { \\new Staff { \\relative c'' { \\autoBeamOff c8 d e f g16 a b c c,4 } } }\n";
    let score = read_lilypond(source).expect("lecture");
    assert_eq!(
        modes(&score),
        vec![
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::Auto,
        ]
    );
}

#[test]
fn ligature_manuelle_prime_sur_auto_beam_off() {
    // Une ligature `[ … ]` explicite reste gravée même quand l'automatique est
    // coupé : le premier accord ouvre, le dernier ferme.
    let score = lire("\\autoBeamOff c8[ d] e8 f8 c4 c4");
    assert_eq!(
        modes(&score),
        vec![
            BeamMode::Begin,
            BeamMode::End,
            BeamMode::None,
            BeamMode::None,
            BeamMode::Auto,
            BeamMode::Auto,
        ]
    );
}

#[test]
fn auto_beam_on_reactive_les_ligatures_automatiques() {
    // `\autoBeamOn` en cours de musique : les accords suivants repartent en
    // mode automatique, les précédents restent sans ligature.
    let score = lire("\\autoBeamOff c8 d \\autoBeamOn e8 f8");
    assert_eq!(
        modes(&score),
        vec![
            BeamMode::None,
            BeamMode::None,
            BeamMode::Auto,
            BeamMode::Auto,
        ]
    );
}

#[test]
fn export_musicxml_rend_les_modes_de_ligature() {
    // `c8[ d]` est une ligature de deux notes : l'export doit la fermer sur
    // `d` et laisser `e8 f8` former la leur (croches du temps suivant).
    let score = lire("c8[ d] e8 f8 c4 c4");
    let xml = scoretk_musicxml_export::export_musicxml(&score).expect("export MusicXML");
    let beams: Vec<&str> = xml
        .split("<beam number=\"1\">")
        .skip(1)
        .map(|fragment| fragment.split("</beam>").next().unwrap_or(""))
        .collect();
    assert_eq!(beams, vec!["begin", "end", "begin", "end"]);
}

#[test]
fn set_staff_auto_beaming_hors_musique_est_l_etat_initial() {
    // `\set Staff.autoBeaming = ##f` porté par le `\score`, hors de la musique
    // de la portée : c'est l'état initial de toutes les voix
    // (`ly/engraver-init.ly`), pas un changement daté dans le flux.
    let source = "\\version \"2.24.0\"\n\
         \\language \"english\"\n\
         \\score { \\set Staff.autoBeaming = ##f \\new Staff { \\fixed c' { c8 d e f } } }\n";
    let score = read_lilypond(source).expect("lecture");
    assert_eq!(
        modes(&score),
        vec![
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
            BeamMode::None,
        ]
    );
}
