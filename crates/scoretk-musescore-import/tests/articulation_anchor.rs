// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// Portage de `engraving/dom/articulation.h` et de
// `engraving/rw/compat/compatutils.cpp:568-582` (translateToNewArticulationAnchor),
// modifié (réécrit en Rust) en 2026.

use scoretk_core::model::{ArticulationAnchor, ChordRestKind, SegmentItem};
use scoretk_musescore_import::MsczContainer;

fn read_anchor(version: &str, anchor: Option<i32>) -> ArticulationAnchor {
    let anchor_tag = match anchor {
        Some(value) => format!("<anchor>{value}</anchor>"),
        None => String::new(),
    };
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
      <Articulation><subtype>articStaccatoAbove</subtype>{anchor_tag}</Articulation>
      <Note><pitch>64</pitch><tpc>18</tpc></Note>
    </Chord>
  </voice></Measure>
</Staff>
</Score></museScore>
"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    let score = scoretk_musescore_import::read::read_score(&container).expect("read");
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

#[test]
fn legacy_table_for_old_versions() {
    // Versions <= 4.00 use the legacy encoding.
    for version in ["3.02", "4.00"] {
        assert_eq!(read_anchor(version, Some(0)), ArticulationAnchor::Up);
        assert_eq!(read_anchor(version, Some(1)), ArticulationAnchor::Down);
        assert_eq!(read_anchor(version, Some(2)), ArticulationAnchor::Auto);
        assert_eq!(read_anchor(version, Some(3)), ArticulationAnchor::Up);
        assert_eq!(read_anchor(version, Some(4)), ArticulationAnchor::Down);
        assert_eq!(read_anchor(version, None), ArticulationAnchor::Auto);
    }
}

#[test]
fn new_table_for_recent_versions() {
    // Versions > 4.00 read the value as-is.
    let version = "4.70";
    assert_eq!(read_anchor(version, Some(0)), ArticulationAnchor::Up);
    assert_eq!(read_anchor(version, Some(1)), ArticulationAnchor::Down);
    assert_eq!(read_anchor(version, Some(2)), ArticulationAnchor::Auto);
    assert_eq!(read_anchor(version, Some(3)), ArticulationAnchor::Auto);
    assert_eq!(read_anchor(version, Some(4)), ArticulationAnchor::Auto);
    assert_eq!(read_anchor(version, None), ArticulationAnchor::Auto);
}
