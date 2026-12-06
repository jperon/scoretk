// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original. Les clefs et armures propres à chaque portée
// suivent musxdom (`src/musx/dom/Options.h:285-311` : `ClefDef::calcInfo` ;
// `src/musx/dom/Details.h:1279-1282,1306-1308` : `IndependentStaffDetails`
// (`<floats>`) porte `hasKey`/`keySig`) et denigma
// (`src/formats/musicxml/musicxml_smartshapes.cpp` voisin, et
// `src/formats/musicxml/design-decisions.md:463-469` : clé ignorée/transposée
// par portée), réécrits en Rust en 2026.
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

use scoretk_core::model::{ClefType, SegmentItem, SegmentType};
use scoretk_finale_import::read_musx;

use common::musx_from_xml;

fn score_xml(staff_specs: &str, details: &str, clef: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><finale><options><clefOptions>
      <clefDef index="0"><clefYDisp>0</clefYDisp><adjust>-4</adjust>{clef}</clefDef>
    </clefOptions></options><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <partDef cmper="2"><partOrder>1</partOrder><defaultNameStaff>2</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      {staff_specs}
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <instUsed cmper="0" inci="0" part="2"><inst>2</inst></instUsed>
      <measSpec cmper="1"><keySig><key>256</key></keySig><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>1</endEntry></frameSpec>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
      <gfhold cmper1="2" cmper2="1"><clefID>0</clefID></gfhold>
      {details}
    </details><entries>
      <entry entnum="1" next="0"><dura>1024</dura><numNotes>1</numNotes><isNote/>
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#
    )
}

fn key_at(score: &scoretk_core::model::Score, staff_index: usize) -> Option<i8> {
    let staff = score.staves[staff_index].id;
    score.measures[0]
        .segments_of_type(SegmentType::KeySig)
        .find_map(
            |segment| match segment.element(scoretk_core::model::Track::new(staff, 0)) {
                Some(SegmentItem::KeySig(signature)) => Some(signature.concert_key.fifths()),
                _ => None,
            },
        )
}

#[test]
fn percussion_clef_comes_from_the_glyph_not_the_position() {
    let xml = score_xml("", "", "<clefChar>139</clefChar>");
    let score = read_musx(&musx_from_xml(&xml)).unwrap();
    assert_eq!(score.staves[0].default_clef.concert, ClefType::Perc);
}

#[test]
fn floated_key_is_specific_to_its_staff() {
    let details =
        r#"<floats cmper1="2" cmper2="1"><hasKey/><keySig><key>258</key></keySig></floats>"#;
    let second = r#"<staffSpec cmper="2"><staffLines>5</staffLines></staffSpec>"#;
    let score = read_musx(&musx_from_xml(&score_xml(second, details, ""))).unwrap();
    assert_eq!(key_at(&score, 0), Some(0));
    assert_eq!(key_at(&score, 1), Some(2));
}

#[test]
fn transposition_adjust_changes_the_staff_key() {
    let spec = r#"<staffSpec cmper="2"><staffLines>5</staffLines><transposition><keysig><adjust>2</adjust></keysig></transposition></staffSpec>"#;
    let score = read_musx(&musx_from_xml(&score_xml(spec, "", ""))).unwrap();
    assert_eq!(key_at(&score, 0), Some(0));
    assert_eq!(key_at(&score, 1), Some(2));
}

#[test]
fn minor_key_byte_is_decoded_as_relative_major_fifths() {
    let xml = score_xml("", "", "").replace("<key>256</key>", "<key>505</key>");
    let score = read_musx(&musx_from_xml(&xml)).unwrap();
    assert_eq!(key_at(&score, 0), Some(-7));
}
