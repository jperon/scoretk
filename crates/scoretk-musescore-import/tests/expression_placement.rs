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

//! An `<Expression>` without `<placement>` goes below the staff
//! (`expressionPlacement`, `styledef.cpp:1135`), in 3.x and 4.x.

use scoretk_core::model::{Annotation, Placement, Score};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn placements(version: &str, expression: &str) -> Vec<Placement> {
    let mscx = format!(
        r#"<museScore version="{version}"><Score><Division>480</Division>
<Part><Staff id="1"/><trackName>Flute</trackName></Part>
<Staff id="1"><Measure><voice>
  <TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
  {expression}
  <Rest><durationType>measure</durationType><duration>4/4</duration></Rest>
</voice></Measure></Staff></Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    let score: Score = read_score(&container).expect("score");
    score.measures[0]
        .segments
        .iter()
        .flat_map(|segment| &segment.annotations)
        .filter_map(|located| match &located.annotation {
            Annotation::Expression(text) => Some(text.placement),
            _ => None,
        })
        .collect()
}

#[test]
fn expression_defaults_below() {
    for version in ["3.02", "4.70"] {
        let bare = "<Expression><text>dolce</text></Expression>";
        assert_eq!(placements(version, bare), [Placement::Below], "{version}");
        let above = "<Expression><placement>above</placement><text>dolce</text></Expression>";
        assert_eq!(placements(version, above), [Placement::Above], "{version}");
    }
}
