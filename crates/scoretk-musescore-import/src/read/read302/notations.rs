// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read400/tread.cpp` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Notations des partitions 3.x : articulations, ornements, points d'orgue,
//! trémolos, arpèges, lignes d'accord, doigtés et détails des spanners.
//!
//! Portage des parties de `TRead::read(Articulation*)`, `Ornament*`,
//! `Fermata*`, `Tremolo*`, `Arpeggio*`, `ChordLine*` et `Fingering*`
//! (`engraving/rw/read400/tread.cpp`, utilisé aussi pour les fichiers 3.x) qui
//! alimentent l'export MusicXML.

use super::tables;
use super::xml::Node;
use crate::read::notation_names as names;
use scoretk_core::model::{
    Accidental, AccidentalType, Annotation, Arpeggio, Articulation, ArticulationAnchor,
    ArticulationType, ChordLineType, Fermata, FermataType, Fingering, Glissando, LineStyle,
    Ornament, OrnamentAccidental, Placement, Slur, Tremolo, TremoloKind, Trill,
};

/// Lit les articulations d'un `<Articulation>` (un élément peut en produire
/// plusieurs quand MuseScore éclate une articulation composée).
pub(crate) fn read_articulations(node: &Node) -> Vec<Articulation> {
    let explicit_anchor = articulation_anchor(node);
    let visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    let Some(subtype) = node.child("subtype").map(Node::trimmed_text) else {
        return Vec::new();
    };
    let play = node
        .child("play")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    // L'ancre du suffixe ne fixe pas `ArticulationAnchor` dans MuseScore :
    // elle donne seulement le sens du glyphe (`Articulation::up()`).
    let (_, suffix_anchor) = names::split_anchor(&subtype);
    let up = suffix_anchor != ArticulationAnchor::Down;
    // `articulationNames2SymId206` accepte aussi les anciens noms : les noms
    // inconnus deviennent `Other`.
    let parsed = names::articulations(&subtype);
    let kinds = if parsed.is_empty() {
        vec![(ArticulationType::Other(subtype.clone()), suffix_anchor)]
    } else {
        parsed
    };
    kinds
        .into_iter()
        .map(|(kind, _)| Articulation {
            kind,
            anchor: explicit_anchor,
            visible,
            up,
            play,
            joined: false,
        })
        .collect()
}

/// Ancre explicite d'une articulation (`<anchor>` ou `<direction>`).
fn articulation_anchor(node: &Node) -> ArticulationAnchor {
    if let Some(anchor) = node.child("anchor").and_then(Node::int_text) {
        return tables::articulation_anchor(Some(anchor));
    }
    if let Some(direction) = node.child("direction") {
        return match direction.trimmed_text().as_str() {
            "up" => ArticulationAnchor::Up,
            "down" => ArticulationAnchor::Down,
            _ => ArticulationAnchor::Auto,
        };
    }
    tables::articulation_anchor(node.attr_i32("anchor"))
}

/// Point d'orgue d'un `<Fermata>`.
///
/// `default_placement` vient de `MeasureRead::readVoice`, qui fait
/// `fermata->setPlacement(fermata->track() & 1 ? Below : Above)` avant
/// `TRead::read` (`rw/read400/measurerw.cpp:570-574`,
/// `rw/read410/measureread.cpp:535-538`) ; `<placement>` l'écrase ensuite.
/// C'est le défaut de `Fermata::propertyDefault` (`dom/fermata.cpp`).
pub(crate) fn read_fermata(node: &Node, default_placement: Placement) -> Annotation {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    let kind = names::fermata_type(&subtype).unwrap_or(FermataType::Normal);
    let placement = node
        .child("placement")
        .map(|child| tables::placement(&child.trimmed_text()))
        .unwrap_or(default_placement);
    let visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    Annotation::Fermata(Fermata {
        kind,
        placement,
        visible,
    })
}

/// Ornement d'un `<Ornament>` (sous-classe d'articulation en 3.x).
pub(crate) fn read_ornament(node: &Node) -> Ornament {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    let mut ornament = Ornament::new(names::ornament_type(&subtype));
    // `TRead::readProperties(Ornament*)` (`read460/tread.cpp:1868-1872`) :
    // `Pid::INTERVAL_ABOVE`/`Pid::INTERVAL_BELOW`.
    ornament.interval_above = node
        .child("intervalAbove")
        .map(Node::trimmed_text)
        .filter(|text| !text.is_empty());
    ornament.interval_below = node
        .child("intervalBelow")
        .map(Node::trimmed_text)
        .filter(|text| !text.is_empty());
    ornament.placement = node
        .child("placement")
        .map(|child| tables::placement(&child.trimmed_text()));
    ornament.visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    ornament.play = node
        .child("play")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    for accidental in node.children_named("Accidental") {
        let subtype = accidental
            .child("subtype")
            .map(Node::trimmed_text)
            .unwrap_or_default();
        let kind = tables::accidental_type(&subtype);
        if kind == AccidentalType::None {
            continue;
        }
        let placement = accidental
            .child("placement")
            .map(|child| tables::placement(&child.trimmed_text()))
            .unwrap_or(Placement::Below);
        let mut value = Accidental::new(kind);
        if let Some(bracket) = accidental.child("bracket").and_then(Node::int_text) {
            value.parentheses = bracket == 1;
            value.bracket = bracket == 2;
        }
        if let Some(parentheses) = accidental.child("parentheses").and_then(Node::int_text) {
            if parentheses != 0 {
                value.parentheses = true;
            }
        }
        ornament.accidentals.push(OrnamentAccidental {
            accidental: value,
            placement,
        });
    }
    ornament
}

/// Trémolo d'un `<Tremolo>` enfant d'accord.
pub(crate) fn read_tremolo(node: &Node) -> Option<Tremolo> {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    let (double, count) = names::tremolo_bars(&subtype)?;
    Some(Tremolo {
        kind: if double {
            TremoloKind::Start
        } else {
            TremoloKind::Single
        },
        count,
    })
}

/// Arpège d'un `<Arpeggio>` enfant d'accord.
pub(crate) fn read_arpeggio(node: &Node) -> Arpeggio {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    let mut arpeggio = Arpeggio::new(names::arpeggio_type(&subtype));
    arpeggio.visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    arpeggio.play = node
        .child("play")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    arpeggio
}

/// Ligne d'accord d'un `<ChordLine>` enfant de note.
pub(crate) fn read_chord_line(node: &Node) -> Option<ChordLineType> {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    names::chord_line_type(&subtype)
}

/// Doigté d'un `<Fingering>` enfant de note.
pub(crate) fn read_fingering(node: &Node) -> Option<Fingering> {
    let text = node.child("text").map(Node::inner_markup)?;
    let text = text.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    // `TRead::read(Fingering*)` (`rw/read400/tread.cpp:2595-2602`) delegates to
    // `readProperties(TextBase*)` (`:4283-4349`), which ends with
    // `readItemProperties` (`:352-354`): `Pid::OFFSET` and `Pid::AUTOPLACE`.
    Some(Fingering {
        text,
        placement: node
            .child("placement")
            .map(|child| tables::placement(&child.trimmed_text())),
        visible: node
            .child("visible")
            .and_then(Node::int_text)
            .is_none_or(|value| value != 0),
        offset: super::annotations::read_offset(node),
        autoplace: node
            .child("autoplace")
            .and_then(Node::int_text)
            .is_none_or(|value| value != 0),
    })
}

/// Détails d'un `<Slur>` (`Spanner type="Slur"`).
pub(crate) fn read_slur(node: &Node) -> Slur {
    let mut slur = Slur::new();
    if let Some(up) = node.child("up") {
        slur.placement = match up.trimmed_text().as_str() {
            "up" => Some(Placement::Above),
            "down" => Some(Placement::Below),
            _ => None,
        };
    }
    slur.visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    slur
}

/// Détails d'un `<Glissando>` (`Spanner type="Glissando"`).
pub(crate) fn read_glissando(node: &Node) -> Glissando {
    let style = node
        .child("lineStyle")
        .map(|child| names::line_style(&child.trimmed_text()))
        .unwrap_or(LineStyle::Solid);
    let subtype = node.child("subtype").map(Node::trimmed_text);
    let mut glissando = Glissando::new(names::glissando_type(subtype.as_deref(), style));
    glissando.text = node.child("text").map(Node::text).unwrap_or_default();
    glissando.show_text = node
        .child("showText")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    glissando.visible = node
        .child("visible")
        .and_then(Node::int_text)
        .is_none_or(|value| value != 0);
    glissando
}

/// Détails d'un `<Trill>` (`Spanner type="Trill"`).
pub(crate) fn read_trill(node: &Node) -> Trill {
    let subtype = node
        .child("subtype")
        .map(Node::trimmed_text)
        .unwrap_or_default();
    let mut trill = Trill::new(names::trill_type(&subtype));
    if let Some(accidental) = node.child("Accidental") {
        let subtype = accidental
            .child("subtype")
            .map(Node::trimmed_text)
            .unwrap_or_default();
        let kind = tables::accidental_type(&subtype);
        if kind != AccidentalType::None {
            let mut value = Accidental::new(kind);
            if let Some(bracket) = accidental.child("bracket").and_then(Node::int_text) {
                value.parentheses = bracket == 1;
                value.bracket = bracket == 2;
            }
            if let Some(parentheses) = accidental.child("parentheses").and_then(Node::int_text) {
                if parentheses != 0 {
                    value.parentheses = true;
                }
            }
            trill.accidental = Some(value);
        }
    }
    trill
}
