// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original. La projection des articulations suit musxdom
// (`src/musx/dom/Details.h:106-119` : `ArticulationAssign` porte `articDef` ;
// `src/musx/dom/Others.h:276,291` : `charMain`/`charAlt` de `ArticulationDef`)
// et la table de musx2mxl 0.2.9 (`musx2mxl/helper.py:32-50`,
// `musx2mxl/converter.py:789-800,1107-1115`), réécrits en Rust en 2026.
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

mod common;

use scoretk_core::model::{ArticulationType, ChordRestKind, SegmentType, Track};
use scoretk_finale_import::read_musx;

use common::musx_from_xml;

fn articulation_xml(char_main: i64) -> String {
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
      <articDef cmper="1"><charMain>{char_main}</charMain><charAlt>62</charAlt></articDef>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
      <articAssign entnum="1" inci="0"><articDef>1</articDef></articAssign>
    </details><entries>
      <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/><articDetail/>
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#
    )
}

fn articulation_kinds(char_main: i64) -> Vec<ArticulationType> {
    let score = read_musx(&musx_from_xml(&articulation_xml(char_main))).unwrap();
    let staff = score.staves[0].id;
    let chord = score.measures[0]
        .segments_of_type(SegmentType::ChordRest)
        .find_map(|segment| segment.chord_rest(Track::new(staff, 0)))
        .unwrap();
    match &chord.kind {
        ChordRestKind::Chord(value) => value
            .articulations
            .iter()
            .map(|articulation| articulation.kind.clone())
            .collect(),
        ChordRestKind::Rest(_) => panic!("attendu un accord"),
    }
}

#[test]
fn engraver_character_46_is_staccato() {
    assert_eq!(articulation_kinds(46), vec![ArticulationType::Staccato]);
}

#[test]
fn strong_accent_direction_comes_from_the_character() {
    assert_eq!(
        articulation_kinds(94),
        vec![ArticulationType::Marcato]
    );
}

#[test]
fn unknown_character_is_kept_as_other_articulation() {
    assert!(matches!(
        articulation_kinds(123).as_slice(),
        [ArticulationType::Other(_)]
    ));
}
