// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original. Le regroupement des portées d'un même instrument
// suit musx2mxl 0.2.9 (`musx2mxl/converter.py:235-272,290-320` : une accolade
// de piano `bracket/id=3` regroupe les portées en un seul `<score-part>`) et
// musxdom (`src/musx/dom/Document.cpp:403-433` : cette accolade définit un
// instrument à plusieurs portées), réécrits en Rust en 2026.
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

use scoretk_finale_import::read_musx;

use common::musx_from_xml;

fn two_staves(brace: bool) -> String {
    let group = if brace {
        r#"<staffGroup cmper1="0" cmper2="1"><startInst>1</startInst><endInst>2</endInst>
             <startMeas>1</startMeas><endMeas>32767</endMeas><bracket><id>3</id></bracket></staffGroup>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="0"><partOrder>0</partOrder></partDef>
      <partDef cmper="1"><partOrder>1</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <partDef cmper="2"><partOrder>2</partOrder><defaultNameStaff>2</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <staffSpec cmper="2"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0"><inst>1</inst></instUsed>
      <instUsed cmper="0" inci="1"><inst>2</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
    </others><details>
      {group}
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
      <gfhold cmper1="2" cmper2="1"><clefID>0</clefID></gfhold>
    </details><entries>
      <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isNote/>
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#
    )
}

#[test]
fn piano_brace_merges_staves_into_one_part() {
    let score = read_musx(&musx_from_xml(&two_staves(true))).unwrap();
    assert_eq!(score.parts.len(), 1);
    assert_eq!(score.staves.len(), 2);
    assert_eq!(score.staves[0].part, score.staves[1].part);
    assert_eq!(score.parts[0].staves.len(), 2);
}

#[test]
fn staves_without_brace_stay_in_separate_parts() {
    let score = read_musx(&musx_from_xml(&two_staves(false))).unwrap();
    assert_eq!(score.parts.len(), 2);
    assert_ne!(score.staves[0].part, score.staves[1].part);
}

#[test]
fn corelli_export_has_three_named_parts() {
    // L'export MusicXML de Finale (`1grave.xml`) a trois parties : Violon I,
    // Violon II et Continuo. Les deux violons partagent bien une accolade,
    // mais la portée 2 porte son propre nom : musxdom
    // `dom/Document.cpp:411-425` ne la regroupe alors pas avec la portée 1.
    let Ok(path) = std::env::var("SCORETK_FINALE_CORPUS") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let score = read_musx(&bytes).unwrap();
    assert_eq!(score.parts.len(), 3);
    assert_eq!(score.parts[0].long_name, "Violino I.");
    assert_eq!(score.parts[1].long_name, "Violino II.");
    for part in &score.parts {
        assert_eq!(part.staves.len(), 1);
    }
}

