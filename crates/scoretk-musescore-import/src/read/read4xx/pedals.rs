// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/read400/connectorinforeader.cpp` et
// `engraving/rw/read400/tread.cpp` de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Pédales du lecteur 4.x.
//!
//! Portage de la lecture des `<Spanner type="Pedal">` : deux moitiés
//! (`<next>` / `<prev>`) portent une `<location>` relative, et l'enfant
//! `<Pedal>` (sur la moitié de départ) donne le trait, les textes et les
//! crochets.

use super::dom::Element;
use scoretk_core::model::{
    Fraction, HookType, PedalInfo, Placement, Score, Spanner, SpannerAnchor, SpannerType, Tick,
    Track, VOICES,
};

/// `<location>` relative d'une extrémité.
#[derive(Clone, Copy, Debug)]
struct Location {
    measures: i64,
    fractions: Fraction,
    staves: i64,
    voices: i64,
}

impl Location {
    fn absolute(
        self,
        measure: usize,
        tick: Tick,
        track: Track,
        measures: &[scoretk_core::model::Measure],
    ) -> (Tick, Track) {
        let current_base = measures
            .get(measure)
            .map_or(Fraction::ZERO, |value| value.start_tick);
        let target = measure as i64 + self.measures;
        let base = usize::try_from(target)
            .ok()
            .and_then(|index| measures.get(index))
            .map_or(current_base, |value| value.start_tick);
        let tick = base + (tick - current_base) + self.fractions;
        let raw_track = i64::from(track.raw()) + self.voices + self.staves * VOICES as i64;
        (tick, Track::from_raw(raw_track.max(0) as u32))
    }
}

/// Moitié de pédale en attente d'appariement.
#[derive(Clone, Debug)]
pub(crate) struct Half {
    info: PedalInfo,
    visible: bool,
    measure: usize,
    tick: Tick,
    track: Track,
    prev: Option<Location>,
    next: Option<Location>,
}

/// Lit une moitié de `<Spanner type="Pedal">`, ou `None` pour un autre type.
///
/// `version` est celle du fichier : avant 4.20, un texte absent est vide
/// (`read400/tread.cpp` et `read410/tread.cpp`, `TRead::read(Pedal*)`) ;
/// ensuite il prend le défaut du style.
pub(crate) fn read_half(
    element: &Element,
    measure: usize,
    tick: Tick,
    track: Track,
    version: u32,
) -> Option<Half> {
    if element.attr("type") != Some("Pedal") {
        return None;
    }
    let payload = element.child("Pedal");
    let mut info = PedalInfo::new();
    let mut begin_text = None;
    let mut end_text = None;
    if let Some(payload) = payload {
        for child in &payload.children {
            match child.name.as_str() {
                "beginText" => begin_text = Some(child.text().to_owned()),
                "endText" => end_text = Some(child.text().to_owned()),
                "lineVisible" => {
                    info.line_visible = child.int().is_none_or(|value| value != 0);
                }
                "beginHookType" => {
                    info.begin_hook = HookType::from_mcsx(child.int().unwrap_or(0) as i32);
                    // `TRead::read(Pedal*)` de `read410` et `read460` : un
                    // crochet de début efface le texte lu avant lui.
                    if version >= 410 && info.begin_hook != HookType::None {
                        begin_text = Some(String::new());
                    }
                }
                "endHookType" => {
                    info.end_hook = HookType::from_mcsx(child.int().unwrap_or(0) as i32);
                }
                "direction" => {
                    info.placement = if child.text() == "up" {
                        Placement::Above
                    } else {
                        Placement::Below
                    };
                }
                _ => {}
            }
        }
    }
    let styled = version >= 420;
    info.begin_text = begin_text.unwrap_or_else(|| match styled {
        true => PedalInfo::default_begin_text(info.begin_hook).to_owned(),
        false => String::new(),
    });
    info.end_text = end_text.unwrap_or_else(|| match styled {
        true => PedalInfo::default_end_text(info.line_visible).to_owned(),
        false => String::new(),
    });
    let visible = payload
        .and_then(|node| node.child("visible"))
        .and_then(Element::int)
        .is_none_or(|value| value != 0);
    let mut half = Half {
        info,
        visible,
        measure,
        tick,
        track,
        prev: None,
        next: None,
    };
    for child in &element.children {
        match child.name.as_str() {
            "prev" => half.prev = child.child("location").map(read_location),
            "next" => half.next = child.child("location").map(read_location),
            _ => {}
        }
    }
    Some(half)
}

fn read_location(element: &Element) -> Location {
    Location {
        measures: element
            .child("measures")
            .and_then(Element::int)
            .unwrap_or(0),
        fractions: element
            .child("fractions")
            .and_then(Element::fraction)
            .unwrap_or(Fraction::ZERO),
        staves: element.child("staves").and_then(Element::int).unwrap_or(0),
        voices: element.child("voices").and_then(Element::int).unwrap_or(0),
    }
}

/// Apparie les moitiés et ajoute les pédales à la partition.
pub(crate) fn resolve(score: &mut Score, halves: &[Half]) {
    let mut used = vec![false; halves.len()];
    for (start, half) in halves.iter().enumerate() {
        let Some(next) = half.next else {
            continue;
        };
        if half.prev.is_some() || used[start] {
            continue;
        }
        let (wanted_tick, wanted_track) =
            next.absolute(half.measure, half.tick, half.track, &score.measures);
        let partner = halves.iter().enumerate().find(|(index, candidate)| {
            *index != start
                && !used[*index]
                && candidate.prev.is_some()
                && candidate.next.is_none()
                && candidate.track == wanted_track
                && candidate.tick == wanted_tick
                && candidate.prev.map(|prev| {
                    prev.absolute(
                        candidate.measure,
                        candidate.tick,
                        candidate.track,
                        &score.measures,
                    )
                }) == Some((half.tick, half.track))
        });
        let Some((end, _)) = partner else {
            continue;
        };
        used[start] = true;
        used[end] = true;
        let last = &halves[end];
        let mut spanner = Spanner::new(
            SpannerType::Pedal,
            SpannerAnchor::new(half.tick, half.track),
            SpannerAnchor::new(last.tick, last.track),
        );
        spanner.visible = half.visible;
        spanner.text = Some(half.info.begin_text.clone());
        spanner.pedal = Some(half.info.clone());
        score.add_spanner(spanner);
    }
}
