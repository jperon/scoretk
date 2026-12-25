// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `TRead::read(FretDiagram*)` (`engraving/rw/read400/tread.cpp:605-710`
// et `engraving/rw/read410/tread.cpp:805-915`) de MuseScore Studio,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026.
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

//! Grilles d'accord (`<FretDiagram>`) des fichiers 3.x.
//!
//! Le format 3.x écrit les cordes directement sous `<FretDiagram>` (points et
//! marqueurs ASCII `X`/`O`) ou dans le bloc `<fretDiagram>` plus récent ; le
//! C++ lit les deux (`rw/read400/tread.cpp:605-710`).

use scoretk_core::model::{
    FretBarre, FretDiagram, FretDot, FretDotType, FretMarker, FretMarkerType, FretOrientation,
    Harmony, Placement, StyleSettings, UserOffset,
};

use super::annotations;
use super::xml::Node;

/// Lit un `<FretDiagram>` et son éventuel `<Harmony>` enfant.
pub(crate) fn read_fret_diagram(
    node: &Node,
    style: &StyleSettings,
) -> (Option<Harmony>, FretDiagram) {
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
    let mut harmony = None;
    let mut has_new = false;
    let mut has_barre = false;
    for child in node.children() {
        match child.name() {
            "strings" => {
                if let Some(value) = child.int_text().and_then(|value| u8::try_from(value).ok()) {
                    if value > 0 {
                        diagram.strings = value;
                    }
                }
            }
            "frets" => {
                if let Some(value) = child.int_text().and_then(|value| u8::try_from(value).ok()) {
                    if value > 0 {
                        diagram.frets = value;
                    }
                }
            }
            "fretOffset" => {
                if let Some(value) = child.int_text().and_then(|value| u8::try_from(value).ok()) {
                    diagram.fret_offset = value;
                }
            }
            "showNut" => diagram.show_nut = child.int_text().unwrap_or(1) != 0,
            "orientation" => {
                diagram.orientation = match child.trimmed_text().to_ascii_lowercase().as_str() {
                    "horizontal" | "1" => FretOrientation::Horizontal,
                    _ => FretOrientation::Vertical,
                };
            }
            "mag" => {
                if let Ok(value) = child.trimmed_text().parse::<f64>() {
                    if value > 0.0 && value.is_finite() {
                        diagram.mag = value;
                    }
                }
            }
            "fretShowFingering" => {
                diagram.show_fingering = child.int_text().unwrap_or(1) != 0;
            }
            "fretFingering" => {
                if let Some(values) = parse_int_list(&child.trimmed_text()) {
                    diagram.fingering = values
                        .into_iter()
                        .map(|value| value.clamp(0, 255) as u8)
                        .collect();
                }
            }
            "offset" => {
                let value = |name: &str| {
                    child
                        .attr(name)
                        .and_then(|text| text.trim().parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                diagram.offset = Some(UserOffset {
                    x: value("x"),
                    y: value("y"),
                });
            }
            "visible" => diagram.visible = child.int_text().unwrap_or(1) != 0,
            "fretDiagram" => {
                has_new = true;
                for item in child.children() {
                    match item.name() {
                        "string" => {
                            let Some(string) = item
                                .attr_i32("no")
                                .and_then(|value| u8::try_from(value).ok())
                            else {
                                continue;
                            };
                            for entry in item.children() {
                                match entry.name() {
                                    "dot" => diagram.dots.push(FretDot {
                                        string,
                                        fret: entry
                                            .attr_i32("fret")
                                            .and_then(|value| u8::try_from(value).ok())
                                            .unwrap_or(0),
                                        kind: dot_type(&entry.trimmed_text()),
                                    }),
                                    "marker" => diagram.markers.push(FretMarker {
                                        string,
                                        kind: marker_type(&entry.trimmed_text()),
                                    }),
                                    _ => {}
                                }
                            }
                        }
                        "barre" => diagram.barres.push(FretBarre {
                            start: item.attr_i32("start").unwrap_or(-1) as i8,
                            end: item.attr_i32("end").unwrap_or(-1) as i8,
                            fret: item
                                .int_text()
                                .and_then(|value| u8::try_from(value).ok())
                                .unwrap_or(0),
                        }),
                        _ => {}
                    }
                }
            }
            "string" if !has_new => {
                let Some(string) = child
                    .attr_i32("no")
                    .and_then(|value| u8::try_from(value).ok())
                else {
                    continue;
                };
                for entry in child.children() {
                    match entry.name() {
                        "dot" => {
                            if let Some(fret) =
                                entry.int_text().and_then(|value| u8::try_from(value).ok())
                            {
                                diagram.dots.push(FretDot {
                                    string,
                                    fret,
                                    kind: FretDotType::Normal,
                                });
                            }
                        }
                        "marker" => {
                            let text = entry.trimmed_text();
                            let kind = if let Ok(code) = text.parse::<u32>() {
                                if code == u32::from('X') {
                                    FretMarkerType::Cross
                                } else {
                                    FretMarkerType::Circle
                                }
                            } else if text.eq_ignore_ascii_case("x") || text == "cross" {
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
            "barre" => has_barre = child.int_text().unwrap_or(0) != 0,
            "Harmony" => {
                let placement = match child.child("placement").map(Node::trimmed_text).as_deref() {
                    Some("below") => Some(Placement::Below),
                    Some("above") => Some(Placement::Above),
                    _ => None,
                };
                harmony = Some(annotations::read_harmony(child, placement));
            }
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
    (harmony, diagram)
}

fn parse_int_list(text: &str) -> Option<Vec<i32>> {
    let mut list = Vec::new();
    for part in text.split(',').filter(|part| !part.trim().is_empty()) {
        list.push(part.trim().parse::<i32>().ok()?);
    }
    Some(list)
}

fn dot_type(name: &str) -> FretDotType {
    match name {
        "cross" => FretDotType::Cross,
        "square" => FretDotType::Square,
        "triangle" => FretDotType::Triangle,
        _ => FretDotType::Normal,
    }
}

fn marker_type(name: &str) -> FretMarkerType {
    match name {
        "circle" => FretMarkerType::Circle,
        "cross" => FretMarkerType::Cross,
        _ => FretMarkerType::Other,
    }
}
