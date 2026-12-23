// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// Portage de `engraving/rw/compat/compatutils.cpp:166` (combined articulations
// are split only in files older than 4.10), modifié (réécrit en Rust) en 2026.

use scoretk_core::model::{ChordRestKind, SegmentItem};
use scoretk_musescore_import::MsczContainer;

/// The `joined` flags of the articulations of an accent+staccato chord.
fn joined_flags(version: &str) -> Vec<bool> {
    let mscx = format!(
        r#"<museScore version="{version}"><Score>
<Division>480</Division>
<Part><Staff id="1"/><trackName>Voix</trackName>
  <Instrument id="voice.soprano"><longName>Voix</longName>
    <trackName>Voix</trackName><instrumentId>voice.soprano</instrumentId>
    <Channel><program value="52"/></Channel></Instrument></Part>
<Staff id="1">
  <Measure><voice>
    <Chord><durationType>half</durationType>
      <Articulation><subtype>articAccentStaccatoAbove</subtype></Articulation>
      <Note><pitch>64</pitch><tpc>18</tpc></Note>
    </Chord>
  </voice></Measure>
</Staff>
</Score></museScore>
"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    let score = scoretk_musescore_import::read::read_score(&container).expect("read");
    let flags = score.measures[0]
        .segments
        .iter()
        .flat_map(|segment| segment.iter_elements())
        .find_map(|(_, item)| match item {
            SegmentItem::ChordRest(chord_rest) => match &chord_rest.kind {
                ChordRestKind::Chord(chord) => {
                    Some(chord.articulations.iter().map(|a| a.joined).collect())
                }
                ChordRestKind::Rest(_) => None,
            },
            _ => None,
        })
        .expect("chord");
    flags
}

#[test]
fn combined_symbol_is_joined_from_4_10() {
    assert_eq!(joined_flags("4.10"), [false, true]);
    assert_eq!(joined_flags("4.00"), [false, false]);
}
