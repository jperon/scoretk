// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original. La projection des liaisons suit musxdom
// (`src/musx/dom/SmartShape.h:384-385` : `startTermSeg`/`endTermSeg`, et
// `tests/entries/slurs.cpp:66,171-188` : `SlurAuto`/`SlurUp`/`SlurDown`) et
// denigma (`src/formats/musicxml/musicxml_smartshapes.cpp:344-391` :
// `processSlur` attache `curveStarts` et `curveStops` aux notes aux extrémités),
// réécrits en Rust en 2026.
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

use scoretk_core::model::{SpannerNotation, SpannerType, Track};
use scoretk_finale_import::read_musx;

use common::musx_from_xml;

fn slur_xml(shape_type: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>2</endEntry></frameSpec>
      <smartShape cmper="7">
        <shapeType>{shape_type}</shapeType><entryBased/>
        <startTermSeg><endPt><inst>1</inst><meas>1</meas><entryNum>1</entryNum></endPt></startTermSeg>
        <endTermSeg><endPt><inst>1</inst><meas>1</meas><entryNum>2</entryNum></endPt></endTermSeg>
      </smartShape>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
      <smartShapeEntryMark entnum="1" inci="0"><shapeNum>7</shapeNum></smartShapeEntryMark>
      <smartShapeEntryMark entnum="2" inci="0"><shapeNum>7</shapeNum></smartShapeEntryMark>
    </details><entries>
      <entry entnum="1" next="2"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>
        <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>
      <entry entnum="2" next="0"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>
        <note id="1"><harmLev>1</harmLev><harmAlt>0</harmAlt></note></entry>
    </entries></finale>"#
    )
}

#[test]
fn entry_based_slur_becomes_a_spanner() {
    let score = read_musx(&musx_from_xml(&slur_xml("slurAuto"))).unwrap();
    assert_eq!(score.spanners.len(), 1);
    let slur = &score.spanners[0];
    assert_eq!(slur.kind, SpannerType::Slur);
    assert!(matches!(slur.notation, Some(SpannerNotation::Slur(_))));
    let staff = score.staves[0].id;
    assert_eq!(slur.start.track, Track::new(staff, 0));
    assert_eq!(slur.end.track, Track::new(staff, 0));
    assert_eq!(slur.start.tick, scoretk_core::model::Fraction::ZERO);
    assert_eq!(slur.end.tick, scoretk_core::model::Fraction::new(1, 4));
    if let Some(SpannerNotation::Slur(value)) = &slur.notation {
        assert_eq!(value.placement, None);
    }
}

#[test]
fn non_slur_smart_shape_is_ignored() {
    let score = read_musx(&musx_from_xml(&slur_xml("cresc"))).unwrap();
    assert!(score.spanners.is_empty());
}

#[test]
fn same_entry_slur_is_kept_as_a_zero_length_spanner() {
    // musxdom `tests/entries/slurs.cpp:160-168` ne classe comme `InvalidSpan`
    // qu'une étendue *à rebours* : quand les deux extrémités sont la même
    // entrée, la ligne reste valable (`Contour::Down`). denigma
    // (`src/classify/smartshapes.cpp:541-546`, `musicxml_smartshapes.cpp:344-391`)
    // attache alors `curveStart` et `curveStop` aux deux notes de cette entrée.
    let xml = slur_xml("slurAuto").replace("<entryNum>2</entryNum>", "<entryNum>1</entryNum>");
    let score = read_musx(&musx_from_xml(&xml)).unwrap();
    assert_eq!(score.spanners.len(), 1);
    let slur = &score.spanners[0];
    assert_eq!(slur.kind, SpannerType::Slur);
    assert_eq!(slur.start.tick, slur.end.tick);
    assert_eq!(slur.start.track, slur.end.track);
    assert_eq!(slur.start.tick, scoretk_core::model::Fraction::ZERO);
}

fn beat_slur_xml() -> String {
    let mut entries = String::new();
    for entnum in 1..=4 {
        let next = if entnum == 4 { 0 } else { entnum + 1 };
        entries.push_str(&format!(
            r#"<entry entnum="{entnum}" next="{next}"><dura>1024</dura><numNotes>1</numNotes><isValid/><isNote/>
                 <note id="1"><harmLev>0</harmLev><harmAlt>0</harmAlt></note></entry>"#
        ));
    }
    format!(
        r#"<?xml version="1.0"?><finale><others>
      <partDef cmper="1"><partOrder>0</partOrder><defaultNameStaff>1</defaultNameStaff></partDef>
      <staffSpec cmper="1"><staffLines>5</staffLines></staffSpec>
      <instUsed cmper="0" inci="0" part="1"><inst>1</inst></instUsed>
      <measSpec cmper="1"><beats>4</beats><divbeat>1024</divbeat></measSpec>
      <frameSpec cmper="1" inci="0"><startEntry>1</startEntry><endEntry>4</endEntry></frameSpec>
      <smartShape cmper="7"><shapeType>slurUp</shapeType>
        <startTermSeg><endPt><inst>1</inst><meas>1</meas><edu>1024</edu></endPt></startTermSeg>
        <endTermSeg><endPt><inst>1</inst><meas>1</meas><edu>2048</edu></endPt></endTermSeg>
      </smartShape>
    </others><details>
      <gfhold cmper1="1" cmper2="1"><clefID>0</clefID><frame1>1</frame1></gfhold>
    </details><entries>{entries}</entries></finale>"#
    )
}

#[test]
fn beat_attached_slur_uses_edu_endpoints() {
    // denigma `src/classify/smartshapes.cpp:541-544` résout les extrémités
    // sans `entryNum` par `calcAssociatedEntry()` (positions EDU), puis
    // `musicxml_smartshapes.cpp:319-340` ancre les extrémités flottantes.
    let score = read_musx(&musx_from_xml(&beat_slur_xml())).unwrap();
    assert_eq!(score.spanners.len(), 1);
    let slur = &score.spanners[0];
    let staff = score.staves[0].id;
    assert_eq!(slur.start.tick, scoretk_core::model::Fraction::new(1, 4));
    assert_eq!(slur.end.tick, scoretk_core::model::Fraction::new(1, 2));
    assert_eq!(slur.start.track, Track::new(staff, 0));
    assert_eq!(slur.end.track, Track::new(staff, 0));
}

fn corpus_slur_ties() -> Option<scoretk_core::model::Score> {
    let directory = std::env::var("SCORETK_FINALE_CORPUS_DIR").ok()?;
    let bytes = std::fs::read(std::path::Path::new(&directory).join("slur_ties.musx")).unwrap();
    Some(read_musx(&bytes).unwrap())
}

#[test]
fn slur_ties_keeps_the_same_entry_shapes() {
    // Les six formes `slur*` de `slur_ties.musx` produisent six spanners :
    // deux avec des extrémités sur la même entrée (23 et 38) et quatre
    // attachées au temps (positions EDU), dont deux aux extrémités confondues.
    let Some(score) = corpus_slur_ties() else {
        return;
    };
    assert_eq!(score.spanners.len(), 6);
}

fn corpus_score() -> Option<scoretk_core::model::Score> {
    let path = std::env::var("SCORETK_FINALE_CORPUS").ok()?;
    let bytes = std::fs::read(path).unwrap();
    Some(read_musx(&bytes).unwrap())
}

#[test]
fn corelli_has_exactly_one_spanner_per_finale_slur() {
    // `1grave.enigmaxml` contient dix formes de type slur ; chacune doit
    // produire un seul spanner, même quand ses extrémités ne portent pas
    // d'`entryNum` et sont retrouvées par `smartShapeEntryMark`.
    let Some(score) = corpus_score() else { return };
    assert_eq!(score.spanners.len(), 10);
}

#[test]
fn corelli_measures_cover_the_timeline_without_overlap() {
    // Une mesure de 4/4 dure un tick de ronde : les positions d'entrées ne
    // doivent pas déborder sur la mesure suivante, sinon le même accord (et
    // ses liaisons) est réécrit dans plusieurs mesures.
    let Some(score) = corpus_score() else { return };
    for (index, measure) in score.measures.iter().enumerate() {
        for segment in &measure.segments {
            if segment
                .chord_rest(scoretk_core::model::Track::new(score.staves[0].id, 0))
                .is_some()
            {
                assert!(
                    segment.tick >= measure.start_tick
                        && segment.tick < measure.start_tick + measure.len,
                    "mesure {} : accord à {} hors de [{}, {})",
                    index + 1,
                    segment.tick,
                    measure.start_tick,
                    measure.start_tick + measure.len
                );
            }
        }
    }
}
