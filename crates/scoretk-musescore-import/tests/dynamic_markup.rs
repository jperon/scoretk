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

//! Dynamic `<text>` markup is kept beside the flat text in 3.x and 4.x files.

use scoretk_core::model::{Annotation, SegmentType};
use scoretk_musescore_import::read::read_score;
use scoretk_musescore_import::MsczContainer;

fn mscx(version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="{version}">
  <Score>
    <Division>480</Division>
    <Part id="1">
      <Staff id="1">
        <StaffType group="pitched"><name>stdNormal</name></StaffType>
      </Staff>
      <trackName>Violin</trackName>
      <Instrument id="violin"><trackName>Violin</trackName></Instrument>
    </Part>
    <Staff id="1">
      <Measure>
        <voice>
          <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
          <Dynamic><subtype>p</subtype></Dynamic>
          <Dynamic><subtype>p</subtype><text><sym>dynamicPiano</sym> dolce</text></Dynamic>
          <Dynamic><subtype>other-dynamics</subtype><text>più <sym>dynamicForte</sym></text></Dynamic>
          <Chord><durationType>whole</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord>
        </voice>
      </Measure>
    </Staff>
  </Score>
</museScore>
"#
    )
}

fn dynamics(version: &str) -> Vec<(String, Option<String>, Option<String>, bool)> {
    let source = mscx(version);
    let container = MsczContainer::from_bytes(source.as_bytes()).expect("container");
    let score = read_score(&container).expect("read score");
    score.measures[0]
        .segments
        .iter()
        .find(|segment| segment.kind == SegmentType::ChordRest)
        .expect("chord segment")
        .annotations
        .iter()
        .filter_map(|annotation| match &annotation.annotation {
            Annotation::Dynamic(dynamic) => Some((
                dynamic.text.clone(),
                dynamic.markup.clone(),
                dynamic.subtype.clone(),
                dynamic.custom,
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn reads_markup_in_4x() {
    assert_eq!(
        dynamics("4.60"),
        vec![
            ("p".to_owned(), None, Some("p".to_owned()), false),
            (
                "dolce".to_owned(),
                Some("<sym>dynamicPiano</sym> dolce".to_owned()),
                Some("p".to_owned()),
                true,
            ),
            (
                "più".to_owned(),
                Some("più <sym>dynamicForte</sym>".to_owned()),
                Some("other-dynamics".to_owned()),
                true,
            ),
        ]
    );
}

#[test]
fn reads_markup_in_3x() {
    assert_eq!(
        dynamics("3.02"),
        vec![
            ("p".to_owned(), None, Some("p".to_owned()), false),
            (
                "dynamicPiano dolce".to_owned(),
                Some("<sym>dynamicPiano</sym> dolce".to_owned()),
                Some("p".to_owned()),
                true,
            ),
            (
                "più dynamicForte".to_owned(),
                Some("più <sym>dynamicForte</sym>".to_owned()),
                Some("other-dynamics".to_owned()),
                true,
            ),
        ]
    );
}
