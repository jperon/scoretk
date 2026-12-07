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

//! Décalage utilisateur des annotations (`<offset x="…" y="…"/>`).
//!
//! `TRead::readItemProperties` lit la propriété `OFFSET` d'`EngravingItem`
//! (`engraving/rw/read410/tread.cpp:529`, `engraving/dom/engravingitem.h`) ;
//! un attribut absent vaut zéro (`XmlReader::readPoint`).

use scoretk_core::model::{SegmentType, UserOffset};
use scoretk_musescore_import::read::read_score;
use scoretk_musescore_import::MsczContainer;

/// `.mscx` minimal d'une partie de piano, avec le contenu de `<voice>` fourni.
fn mscx(version: &str, voice: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="{version}">
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Staff id="1">
        <StaffType group="pitched"><name>stdNormal</name></StaffType>
      </Staff>
      <trackName>Piano</trackName>
      <Instrument id="keyboard.piano">
        <longName>Piano</longName>
        <shortName>Pno.</shortName>
        <trackName>Piano</trackName>
        <instrumentId>keyboard.piano</instrumentId>
        <Channel><program value="0"/></Channel>
      </Instrument>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
{voice}
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>
"#
    )
}

fn lire(version: &str, voice: &str) -> Vec<Option<UserOffset>> {
    let source = mscx(version, voice);
    let container = MsczContainer::from_bytes(source.as_bytes()).expect("conteneur");
    let score = read_score(&container).expect("lecture du .mscx");
    score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::ChordRest)
        .expect("segment d'annotations")
        .annotations
        .iter()
        .map(|annotation| annotation.offset)
        .collect()
}

const ANNOTATIONS: &str = r#"          <Dynamic>
            <subtype>mf</subtype>
            <offset x="-5.55947" y="6.39352"/>
          </Dynamic>
          <StaffText>
            <text>dolce</text>
            <offset y="-2.5"/>
          </StaffText>
          <Tempo>
            <text>Allegro</text>
          </Tempo>"#;

#[test]
fn lit_le_decalage_des_annotations_en_4x() {
    assert_eq!(
        lire("4.10", ANNOTATIONS),
        vec![
            Some(UserOffset {
                x: -5.55947,
                y: 6.39352
            }),
            // Un attribut absent vaut zéro.
            Some(UserOffset { x: 0.0, y: -2.5 }),
            // Pas de `<offset>` : aucun décalage.
            None,
        ]
    );
}

#[test]
fn lit_le_decalage_des_annotations_en_3x() {
    assert_eq!(
        lire("3.02", ANNOTATIONS),
        vec![
            Some(UserOffset {
                x: -5.55947,
                y: 6.39352
            }),
            Some(UserOffset { x: 0.0, y: -2.5 }),
            None,
        ]
    );
}
