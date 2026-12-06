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
// - musxdom `tests/entries/slurs.cpp:66,171-188` : `shapeType` vaut
//   `SlurAuto`/`SlurUp`/`SlurDown` (et leurs variantes en pointillé) ;
// - musxdom `src/musx/dom/SmartShape.cpp:341-342` : une forme est associée à
//   une entrée quand son numéro d'entrée est celui d'une extrémité ;
// - musxdom `tests/entries/slurs.cpp:160-168` : `SameEntryAndBackwardSpan`
//   classe seulement l'étendue *à rebours* comme `InvalidSpan` ; l'égalité
//   des deux entrées reste une liaison valide (`Contour::Down`) ;
// - denigma `src/classify/smartshapes.cpp:541-546` et
//   `src/formats/musicxml/musicxml_smartshapes.cpp:344-391` : une forme dont
//   les deux extrémités sont la même entrée garde son `curveStart`/`curveStop`
//   (sur les deux notes de l'accord), elle n'est pas ignorée ;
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
    Placement, Score, Slur, Spanner, SpannerAnchor, SpannerNotation, SpannerType,
};
use scoretk_xml_common::Element;

use crate::document::Document;

/// Ancre d'une entrée Finale : position et piste de son accord dans le pivot.
pub type EntryAnchors = BTreeMap<i64, SpannerAnchor>;

/// Numéro d'entrée d'une extrémité de forme (`startTermSeg`/`endTermSeg`).
fn endpoint(shape: &Element, segment: &str) -> Option<i64> {
    shape.child(segment)?.child("endPt")?.child_int("entryNum")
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

/// Crée les spanners de liaison pour les formes de type slur du document.
pub fn read_slurs(document: &Document, anchors: &EntryAnchors, score: &mut Score) {
    let shapes = document.index_by("others", "smartShape", "cmper");
    // Une forme peut n'avoir que des marques d'entrée (`smartShapeEntryMark`)
    // sans `entryNum` explicite sur ses segments : les garder toutes pour ne
    // créer qu'un seul spanner par forme, jamais un par extrémité.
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
    for (number, marked) in marks {
        let Some(shape) = shapes.get(&number) else {
            continue;
        };
        let Some(shape_type) = shape.child_text("shapeType") else {
            continue;
        };
        if !shape_type.to_ascii_lowercase().contains("slur") {
            continue;
        }
        let start = endpoint(shape, "startTermSeg").or_else(|| marked.first().copied());
        let end = endpoint(shape, "endTermSeg").or_else(|| marked.last().copied());
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        let (Some(&start), Some(&end)) = (anchors.get(&start), anchors.get(&end)) else {
            continue;
        };
        // `InvalidSpan` de musxdom : seule une étendue à rebours est rejetée.
        // Une liaison de longueur nulle (même entrée aux deux bouts) est
        // conservée, comme dans denigma.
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
