// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `TRead::read(FretDiagram*)` (`engraving/rw/read460/tread.cpp:806-870`,
// `engraving/rw/read410/tread.cpp:805-915`, `engraving/rw/read400/tread.cpp:605-710`)
// de MuseScore Studio, Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Grilles d'accord (`<FretDiagram>`).
//!
//! Le `.mscx` range points, marqueurs et barres sous `<fretDiagram>` ; le
//! `<Harmony>` voisin porte l'accord chiffré. Les propriétés absentes prennent
//! la valeur du style (`FretDiagram::initElementStyle`, `dom/fret.cpp:62-72`).

use scoretk_core::model::{
    FretBarre, FretDiagram, FretDot, FretDotType, FretMarker, FretMarkerType, FretOrientation,
    StyleSettings, UserOffset,
};

use super::dom::Element;

/// Lit un `<FretDiagram>`.
pub(crate) fn read_fret_diagram(element: &Element, style: &StyleSettings) -> FretDiagram {
    let mut diagram = FretDiagram {
        strings: style.fret_strings,
        frets: style.fret_frets,
        show_nut: style.fret_nut,
        orientation: if style.fret_orientation == 1 {
            FretOrientation::Horizontal
        } else {
            FretOrientation::Vertical
        },
        mag: style.fret_mag,
        show_fingering: style.fret_show_fingerings,
        ..FretDiagram::default()
    };
    let mut has_new = false;
    let mut has_barre = false;
    for child in &element.children {
        match child.name.as_str() {
            "strings" => {
                if let Some(value) = child.int().and_then(|value| u8::try_from(value).ok()) {
                    if value > 0 {
                        diagram.strings = value;
                    }
                }
            }
            "frets" => {
                if let Some(value) = child.int().and_then(|value| u8::try_from(value).ok()) {
                    if value > 0 {
                        diagram.frets = value;
                    }
                }
            }
            "fretOffset" => {
                if let Some(value) = child.int().and_then(|value| u8::try_from(value).ok()) {
                    diagram.fret_offset = value;
                }
            }
            "showNut" => diagram.show_nut = child.int().unwrap_or(1) != 0,
            "orientation" => {
                diagram.orientation = match child.text().trim().to_ascii_lowercase().as_str() {
                    "horizontal" | "1" => FretOrientation::Horizontal,
                    _ => FretOrientation::Vertical,
                };
            }
            "mag" => {
                if let Ok(value) = child.text().trim().parse::<f64>() {
                    if value > 0.0 && value.is_finite() {
                        diagram.mag = value;
                    }
                }
            }
            "fretShowFingering" => diagram.show_fingering = child.int().unwrap_or(1) != 0,
            "fretFingering" => {
                if let Some(values) = parse_int_list(child.text()) {
                    diagram.fingering = values
                        .into_iter()
                        .map(|value| value.clamp(0, 255) as u8)
                        .collect();
                }
            }
            "offset" => diagram.offset = read_offset(child),
            "visible" => diagram.visible = child.int().unwrap_or(1) != 0,
            "fretDiagram" => {
                has_new = true;
                read_new_block(&mut diagram, child);
            }
            "string" if !has_new => read_old_string(&mut diagram, child),
            "barre" => has_barre = child.int().unwrap_or(0) != 0,
            _ => {}
        }
    }
    if has_barre {
        // `TRead::read(FretDiagram*)` (`rw/read410/tread.cpp:900-912`).
        if let Some((string, dot)) = (0..diagram.strings).find_map(|string| {
            diagram
                .dots
                .iter()
                .find(|dot| dot.string == string && dot.fret > 0)
                .map(|dot| (string, dot))
        }) {
            diagram.barres.push(FretBarre {
                start: string as i8,
                end: -1,
                fret: dot.fret,
            });
        }
    }
    diagram
}

fn read_new_block(diagram: &mut FretDiagram, block: &Element) {
    for item in &block.children {
        match item.name.as_str() {
            "string" => {
                let Some(string) = item
                    .attr_i64("no")
                    .and_then(|value| u8::try_from(value).ok())
                else {
                    continue;
                };
                for entry in &item.children {
                    match entry.name.as_str() {
                        "dot" => {
                            diagram.dots.push(FretDot {
                                string,
                                fret: entry
                                    .attr_i64("fret")
                                    .and_then(|value| u8::try_from(value).ok())
                                    .unwrap_or(0),
                                kind: dot_type(entry.text()),
                            });
                        }
                        "marker" => {
                            diagram.markers.push(FretMarker {
                                string,
                                kind: marker_type(entry.text()),
                            });
                        }
                        _ => {}
                    }
                }
            }
            "barre" => {
                diagram.barres.push(FretBarre {
                    start: item.attr_i64("start").unwrap_or(-1) as i8,
                    end: item.attr_i64("end").unwrap_or(-1) as i8,
                    fret: item
                        .int()
                        .and_then(|value| u8::try_from(value).ok())
                        .unwrap_or(0),
                });
            }
            _ => {}
        }
    }
}

fn read_old_string(diagram: &mut FretDiagram, item: &Element) {
    let Some(string) = item
        .attr_i64("no")
        .and_then(|value| u8::try_from(value).ok())
    else {
        return;
    };
    for entry in &item.children {
        match entry.name.as_str() {
            "dot" => {
                if let Some(fret) = entry.int().and_then(|value| u8::try_from(value).ok()) {
                    diagram.dots.push(FretDot {
                        string,
                        fret,
                        kind: FretDotType::Normal,
                    });
                }
            }
            "marker" => {
                let value = entry.text().trim();
                let kind = if let Ok(code) = value.parse::<u32>() {
                    if code == u32::from('X') {
                        FretMarkerType::Cross
                    } else {
                        FretMarkerType::Circle
                    }
                } else if value.eq_ignore_ascii_case("x") || value == "cross" {
                    FretMarkerType::Cross
                } else {
                    FretMarkerType::Circle
                };
                diagram.markers.push(FretMarker { string, kind });
            }
            _ => {}
        }
    }
}

/// `TConv::fromXml(const String&, std::vector<int>)`
/// (`types/typesconv.cpp:141-153`): comma-separated integers.
pub(crate) fn parse_int_list(text: &str) -> Option<Vec<i32>> {
    let mut list = Vec::new();
    for part in text.split(',').filter(|part| !part.trim().is_empty()) {
        list.push(part.trim().parse::<i32>().ok()?);
    }
    Some(list)
}

/// `<offset x y/>` (`readItemProperties`, `rw/read410/tread.cpp:529`).
fn read_offset(element: &Element) -> Option<UserOffset> {
    let value = |name: &str| {
        element
            .attr(name)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    Some(UserOffset {
        x: value("x"),
        y: value("y"),
    })
}

/// `FretItem::nameToDotType` (`dom/fret.cpp:1515-1524`).
fn dot_type(name: &str) -> FretDotType {
    match name.trim() {
        "cross" => FretDotType::Cross,
        "square" => FretDotType::Square,
        "triangle" => FretDotType::Triangle,
        _ => FretDotType::Normal,
    }
}

/// `FretItem::nameToMarkerType` (`dom/fret.cpp:1477-1486`).
fn marker_type(name: &str) -> FretMarkerType {
    match name.trim() {
        "circle" => FretMarkerType::Circle,
        "cross" => FretMarkerType::Cross,
        _ => FretMarkerType::Other,
    }
}
