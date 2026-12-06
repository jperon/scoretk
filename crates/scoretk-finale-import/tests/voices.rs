// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original. La correspondance Finale → voix du pivot suit
// denigma (`src/formats/musicxml/musicxml.h:84-90` : `staffIndex * 8 +
// layer * 2 + v1v2`) et musxdom (`src/musx/dom/Entries.h:407-408` : `<v2>`
// et `<controller>`/v2Launch), réécrits en Rust en 2026.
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

use scoretk_core::model::{SegmentType, Track};
use scoretk_finale_import::read_musx;

use common::musx_from_xml;

fn two_frames(v2_on_second: bool) -> String {
    let v2_first = "";
    let v2_second = if v2_on_second { "<v2/>" } else { "" };
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
      <frameSpec cmper="2" inci="0"><startEntry>2</startEntry><endEntry>2</endEntry></frameSpec>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1><frame2>2</frame2></gfhold>
    </details><entries>
      <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>{v2_first}
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="2" next="0"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>{v2_second}
        <note id="1"><harmLev>1</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#
    )
}

fn voices(xml: &str) -> Vec<u8> {
    let score = read_musx(&musx_from_xml(xml)).unwrap();
    let staff = score.staves[0].id;
    let mut result: Vec<u8> = (0..4)
        .filter(|voice| {
            score.measures[0]
                .segments_of_type(SegmentType::ChordRest)
                .any(|segment| segment.chord_rest(Track::new(staff, *voice)).is_some())
        })
        .collect();
    result.sort_unstable();
    result
}

#[test]
fn layers_1_and_2_get_distinct_voices() {
    assert_eq!(voices(&two_frames(false)), vec![0, 1]);
}

#[test]
fn finale_voice_2_in_layer_1_gets_the_second_voice() {
    // Une V2 dans la layer 1 occupe la voix 1, pas la voix 2 (réservée à la
    // layer 2 quand le fichier n'a pas de V2). Le code initial (`base + 2`)
    // la plaçait en voix 2, où elle entrait en collision avec la layer 3.
    let xml = r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>2</endEntry></frameSpec>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
    </details><entries>
      <entry entnum="1" next="2"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="2" next="0"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/><v2/>
        <note id="1"><harmLev>1</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#;
    assert_eq!(voices(xml), vec![0, 1]);
}

#[test]
fn v2_and_layer_2_stay_separate() {
    // `two_frames(true)` place la V2 dans la layer 2 : elle occupe la voix 3
    // sans écraser la voix 2 de la layer 2/V1 (schéma `layer * 2 + v1v2`).
    assert_eq!(voices(&two_frames(true)), vec![0, 3]);
}

fn six_streams_xml() -> String {
    let mut frames = String::new();
    let mut holders = String::new();
    let mut entries = String::new();
    let mut entnum = 1;
    // Couches 1, 3 et 4, chacune avec un flux V1 et un flux V2 (une même
    // frame enchaîne les deux flux, comme dans `crazy_jumps.musx`) : six
    // entrées simultanées pour quatre voix seulement dans le pivot.
    for (layer, frame) in [(1, 1), (3, 2), (4, 3)] {
        let first = entnum;
        let second = entnum + 1;
        frames.push_str(&format!(
            r#"<frameSpec cmper="{frame}" inci="0"><startEntry>{first}</startEntry><endEntry>{second}</endEntry></frameSpec>"#
        ));
        holders.push_str(&format!("<frame{layer}>{frame}</frame{layer}>"));
        for (entry, v2) in [(first, ""), (second, "<v2/>")] {
            entries.push_str(&format!(
                r#"<entry entnum="{entry}" next="{second}"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>{v2}
                   <note id="1"><harmLev>{entry}</harmLev><harmAlt>0</harmAlt></note></entry>"#
            ));
        }
        entnum += 2;
    }
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      {frames}
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID>{holders}</gfhold>
    </details><entries>{entries}</entries></finale>"#
    )
}

#[test]
fn v2_with_layers_3_and_4_loses_no_note() {
    // denigma numérote huit flux par portée (`musicxml.h:84-90`) ; le pivot
    // n'en a que quatre. Les flux surnuméraires sont fusionnés dans les
    // accords d'une voix libre, jamais écrasés silencieusement.
    let score = read_musx(&musx_from_xml(&six_streams_xml())).unwrap();
    let attached: usize = score
        .measures
        .iter()
        .flat_map(|measure| &measure.segments)
        .flat_map(|segment| segment.elements().iter().flatten())
        .filter_map(|item| item.as_chord_rest())
        .filter_map(|chord_rest| chord_rest.chord_ref())
        .map(|chord| chord.notes.len())
        .sum();
    assert_eq!(
        attached, 6,
        "six flux doivent restersix notes dans les mesures"
    );
    assert_eq!(voices(&six_streams_xml()), vec![0, 1, 2, 3]);
}
