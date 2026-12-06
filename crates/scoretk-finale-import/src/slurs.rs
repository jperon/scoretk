// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. La projection des liaisons suit les champs
// documentés par musxdom (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et l'export de denigma (MIT,
// Copyright (C) 2024 Robert Patterson, <https://github.com/rpatters1/denigma>),
// réécrits en Rust en 2026.
//
// Preuves :
// - musxdom `src/musx/dom/SmartShape.h:384-385` : `startTermSeg` et
//   `endTermSeg` portent chacun un `endPoint` (nœud `<endPt>`) ;
// - musxdom `src/musx/dom/SmartShape.cpp:82-115` : `calcAssociatedEntry()`
//   utilise `entryNumber`, sinon cherche l'entrée la plus proche de la
//   position `edu`, avec une tolérance d'un quart de pulsation ;
// - musxdom `tests/entries/slurs.cpp:66,171-188` : `shapeType` vaut
//   `SlurAuto`/`SlurUp`/`SlurDown` (et leurs variantes en pointillé) ;
// - musxdom `tests/entries/slurs.cpp:160-168` : `SameEntryAndBackwardSpan`
//   ne classe comme `InvalidSpan` que l'étendue à rebours ; l'égalité des
//   extrémités reste valable ;
// - denigma `src/classify/smartshapes.cpp:541-546` : les deux extrémités
//   d'un slur sont résolues par `calcAssociatedEntry()` et restent nulles
//   quand aucune entrée ne coïncide ;
// - denigma `src/formats/musicxml/musicxml_smartshapes.cpp:319-340` :
//   `resolveSpanEndpoints` ancre une extrémité flottante par un silence
//   caché au tick du point, dans une voix réservée ;
// - denigma `src/formats/musicxml/musicxml_smartshapes.cpp:344-391` :
//   `processSlur` attache un `CurveStart`/`CurveStop` aux notes d'extrémité ;
// - musx2mxl 0.2.9 `musx2mxl/converter.py:770-787` : les marques
//   `details/smartShapeEntryMark` référencent `others/smartShape` par `shapeNum`.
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

//! Liaisons d'expression (`Slur`) issues des smart shapes Finale.

use std::collections::BTreeMap;

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Placement, Score, Slur, Spanner, SpannerAnchor, SpannerNotation,
    SpannerType, StaffId, Track, VOICES,
};
use scoretk_xml_common::Element;

use crate::document::Document;
use crate::tables::fraction_from_edu;

/// Ancre d'une entrée Finale : position et piste de son accord dans le pivot.
pub type EntryAnchors = BTreeMap<i64, SpannerAnchor>;

/// Ancres existantes, indexées par `(portée, tick)`, et géométrie des mesures.
pub struct SlurContext<'a> {
    /// Portées Finale → portées du pivot.
    pub parts: &'a BTreeMap<i64, StaffId>,
    ///Ticks cumulés des mesures (longueur `nombre de mesures + 1`).
    pub measure_ticks: &'a [Fraction],
    /// tous les accords/silences déjà projetés, pour ancrer les extrémités.
    pub tick_anchors: &'a BTreeMap<(StaffId, Fraction), SpannerAnchor>,
}

/// Extrémité d'une forme, avant résolution vers une ancre du pivot.
#[derive(Clone, Copy, Debug)]
enum Endpoint {
    /// `<entryNum>` (ou marque d'entrée) explicite.
    Entry(i64),
    /// Extrémité attachée au temps : `(portée Finale, mesure 1-based, EDU)`.
    Beat { staff: i64, measure: i64, edu: i64 },
}

/// Numéro d'entrée d'une extrémité de forme (`startTermSeg`/`endTermSeg`).
fn shape_endpoint<'a>(shape: &'a Element, segment: &str) -> Option<&'a Element> {
    shape.child(segment)?.child("endPt")
}

/// Résout une extrémité en tenant compte des marques d'entrée et des positions
/// EDU (denigma `src/classify/smartshapes.cpp:541-544`).
fn endpoint(
    shape: &Element,
    segment: &str,
    marks: Option<&Vec<i64>>,
    first: bool,
) -> Option<Endpoint> {
    let point = shape_endpoint(shape, segment);
    if let Some(entnum) = point.and_then(|point| point.child_int("entryNum")) {
        return Some(Endpoint::Entry(entnum));
    }
    // Une forme peut n'avoir que ses marques, sans segment d'extrémité.
    if let Some(entries) = marks {
        let entnum = if first {
            entries.first()
        } else {
            entries.last()
        }?;
        return Some(Endpoint::Entry(*entnum));
    }
    let point = point?;
    Some(Endpoint::Beat {
        staff: point.child_int("inst").unwrap_or(0),
        measure: point.child_int("meas")?,
        edu: point.child_int("edu").unwrap_or(0),
    })
}

/// Sens d'une liaison, tiré du `shapeType` Finale.
fn placement(shape_type: &str) -> Option<Placement> {
    let lower = shape_type.to_ascii_lowercase();
    if lower.contains("slurup") {
        Some(Placement::Above)
    } else if lower.contains("slurdown") {
        Some(Placement::Below)
    } else {
        None
    }
}

/// Tolérance de musxdom `SmartShape.cpp:107-113` : un quart de pulsation
/// (une croche dans une mesure à quatre temps, soit 1/16 de ronde).
fn beat_tolerance() -> Fraction {
    Fraction::new(1, 16)
}

/// Ancre d'un point attaché au temps : entrée coïncidente, entrée voisine
/// dans la tolérance d'une pulsation, sinon silence caché (denigma
/// `createFloatingSpanAnchor`, `musicxml_smartshapes.cpp:199-260`).
fn resolve_beat(
    staff: StaffId,
    measure_index: usize,
    tick: Fraction,
    context: &SlurContext<'_>,
    score: &mut Score,
    created: &mut BTreeMap<(StaffId, Fraction), SpannerAnchor>,
) -> Option<SpannerAnchor> {
    let key = (staff, tick);
    if let Some(anchor) = context.tick_anchors.get(&key).or_else(|| created.get(&key)) {
        return Some(*anchor);
    }
    let tolerance = beat_tolerance();
    let nearest = context
        .tick_anchors
        .iter()
        .filter(|((candidate_staff, candidate_tick), _)| {
            *candidate_staff == staff
                && *candidate_tick >= tick - tolerance
                && *candidate_tick <= tick + tolerance
        })
        .min_by_key(|((_, candidate_tick), _)| (*candidate_tick - tick).abs());
    if let Some((_, anchor)) = nearest {
        return Some(*anchor);
    }
    let staff_count = score.staves.len();
    let measure = score.measures.get_mut(measure_index)?;
    let segment_index = measure
        .segments
        .iter()
        .position(|segment| {
            segment.kind == scoretk_core::model::SegmentType::ChordRest && segment.tick == tick
        })
        .unwrap_or_else(|| {
            measure.add_segment(scoretk_core::model::Segment::new(
                scoretk_core::model::SegmentType::ChordRest,
                tick,
                staff_count,
            ));
            measure
                .segments
                .iter()
                .position(|segment| {
                    segment.kind == scoretk_core::model::SegmentType::ChordRest
                        && segment.tick == tick
                })
                .unwrap_or(measure.segments.len() - 1)
        });
    // Une voix libre reçoit le silence ; les quatre voix étant occupées, la
    // dernière sert de support (les notations de liaison y sont conservées).
    let voice = (0..VOICES).rev().find(|voice| {
        measure.segments[segment_index]
            .element(Track::new(staff, *voice as u8))
            .is_none()
    })? as u8;
    let mut rest = ChordRest::rest(Duration::quarter());
    rest.ticks = Some(Fraction::new(1, 16));
    if let scoretk_core::model::ChordRestKind::Rest(ref mut value) = rest.kind {
        value.visible = false;
    }
    let track = Track::new(staff, voice);
    measure.segments[segment_index]
        .set_element(track, scoretk_core::model::SegmentItem::ChordRest(rest));
    let anchor = SpannerAnchor::new(tick, track);
    created.insert(key, anchor);
    Some(anchor)
}

/// Résout l'une des deux extrémités d'une forme.
fn resolve(
    endpoint: Endpoint,
    anchors: &EntryAnchors,
    context: &SlurContext<'_>,
    score: &mut Score,
    created: &mut BTreeMap<(StaffId, Fraction), SpannerAnchor>,
) -> Option<SpannerAnchor> {
    match endpoint {
        Endpoint::Entry(entnum) => anchors.get(&entnum).copied(),
        Endpoint::Beat {
            staff,
            measure,
            edu,
        } => {
            let staff = *context.parts.get(&staff)?;
            let measure_index = (measure - 1).max(0) as usize;
            if measure_index + 1 >= context.measure_ticks.len() {
                return None;
            }
            let start = context.measure_ticks[measure_index];
            let end = context.measure_ticks[measure_index + 1];
            let mut tick = start + fraction_from_edu(edu.max(0));
            if tick >= end {
                // Une extrémité en fin de mesure s'ancre au dernier accord de
                // la portée (denigma `musicxml_smartshapes.cpp:224-247`).
                tick = context
                    .tick_anchors
                    .iter()
                    .filter(|((candidate_staff, candidate_tick), _)| {
                        *candidate_staff == staff
                            && *candidate_tick >= start
                            && *candidate_tick < end
                    })
                    .map(|((_, candidate_tick), _)| *candidate_tick)
                    .max()
                    .unwrap_or(end - Fraction::new(1, 1024));
            }
            resolve_beat(staff, measure_index, tick, context, score, created)
        }
    }
}

/// Crée les spanners de liaison pour les formes de type slur du document.
pub fn read_slurs(
    document: &Document,
    anchors: &EntryAnchors,
    context: &SlurContext<'_>,
    score: &mut Score,
) {
    let shapes = document.index_by("others", "smartShape", "cmper");
    // Une forme peut n'avoir que des marques d'entrée (`smartShapeEntryMark`)
    // sans `entryNum` explicite : les garder toutes pour ne créer qu'un seul
    // spanner par forme, jamais un par extrémité.
    let mut marks: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for mark in document.elements("details", "smartShapeEntryMark") {
        let (Some(number), Some(entnum)) = (
            mark.child_int("shapeNum"),
            mark.attribute("entnum")
                .and_then(|value| value.parse().ok()),
        ) else {
            continue;
        };
        let entries = marks.entry(number).or_default();
        if !entries.contains(&entnum) {
            entries.push(entnum);
        }
    }
    let mut created: BTreeMap<(StaffId, Fraction), SpannerAnchor> = BTreeMap::new();
    for (number, shape) in &shapes {
        let Some(shape_type) = shape.child_text("shapeType") else {
            continue;
        };
        if !shape_type.to_ascii_lowercase().contains("slur") {
            continue;
        }
        let marked = marks.get(number).filter(|entries| !entries.is_empty());
        let (Some(start), Some(end)) = (
            endpoint(shape, "startTermSeg", marked, true)
                .and_then(|value| resolve(value, anchors, context, score, &mut created)),
            endpoint(shape, "endTermSeg", marked, false)
                .and_then(|value| resolve(value, anchors, context, score, &mut created)),
        ) else {
            continue;
        };
        // `InvalidSpan` de musxdom : une étendue à rebours est rejetée, mais
        // une liaison de longueur nulle est conservée.
        if end.tick < start.tick {
            continue;
        }
        let mut slur = Slur::new();
        slur.placement = placement(shape_type);
        let mut spanner = Spanner::new(SpannerType::Slur, start, end);
        spanner.notation = Some(SpannerNotation::Slur(slur));
        score.add_spanner(spanner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beat_tolerance_is_a_sixteenth_of_a_whole_note() {
        assert_eq!(beat_tolerance(), Fraction::new(1, 16));
    }
}
