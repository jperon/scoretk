// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// Portage de `engraving/dom/articulation.h` et de
// `engraving/rw/write/twrite.cpp`, modifié (réécrit en Rust) en 2026.

use scoretk_core::model::{ArticulationAnchor, ChordRestKind, Score, SegmentItem};
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

fn articulation_anchor_of(score: &Score) -> ArticulationAnchor {
    score
        .measures
        .iter()
        .flat_map(|measure| &measure.segments)
        .flat_map(|segment| segment.elements())
        .find_map(|item| match item {
            Some(SegmentItem::ChordRest(chord_rest)) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => chord.articulations.first().map(|a| a.anchor),
                ChordRestKind::Rest(_) => None,
            },
            _ => None,
        })
        .expect("articulation")
}

fn mscx_with_anchor(anchor_tag: &str) -> Vec<u8> {
    format!(
        r#"<museScore version="4.70"><Score>
<Division>480</Division>
<Part><Staff id="1"/><trackName>Voix</trackName>
  <Instrument id="voice.soprano"><longName>Voix</longName>
    <trackName>Voix</trackName><instrumentId>voice.soprano</instrumentId>
    <Channel><program value="52"/></Channel></Instrument></Part>
<Staff id="1">
  <Measure><voice>
    <Chord><durationType>half</durationType>
      <Articulation><subtype>articStaccatoAbove</subtype>{anchor_tag}</Articulation>
      <Note><pitch>64</pitch><tpc>18</tpc></Note>
    </Chord>
  </voice></Measure>
</Staff>
</Score></museScore>
"#
    )
    .into_bytes()
}

#[test]
fn articulation_anchor_round_trips() {
    let cases: &[(ArticulationAnchor, &str)] = &[
        (ArticulationAnchor::Up, "<anchor>0</anchor>"),
        (ArticulationAnchor::Down, "<anchor>1</anchor>"),
        (ArticulationAnchor::Auto, ""),
    ];
    for (expected, tag) in cases {
        let source = mscx_with_anchor(if tag.is_empty() { "" } else { tag });
        let partition = lire(&source);
        assert_eq!(articulation_anchor_of(&partition), *expected);

        let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
        match expected {
            ArticulationAnchor::Up => {
                assert!(ecrit.contains("<anchor>0</anchor>"), "Up doit écrire 0");
            }
            ArticulationAnchor::Down => {
                assert!(ecrit.contains("<anchor>1</anchor>"), "Down doit écrire 1");
            }
            ArticulationAnchor::Auto => {
                assert!(
                    !ecrit.contains("<anchor>"),
                    "Auto ne doit pas écrire <anchor>"
                );
            }
        }

        let relu = lire(ecrit.as_bytes());
        assert_eq!(articulation_anchor_of(&relu), *expected);
    }
}
