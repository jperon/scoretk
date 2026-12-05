// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `importexport/musicxml/internal/import/importmusicxmlpass2.cpp`
// (`MusicXmlParserPass2::barline`, `doEnding`) de MuseScore Studio, Copyright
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

//! Barres de mesure, reprises et voltas.
//!
//! Le modèle range le style de barre dans la mesure (`start_bar_line` /
//! `end_bar_line`), les reprises dans les mêmes champs et les voltas dans les
//! spanners. L'export les réécrit dans `<barline location="left|right">`.

use scoretk_core::model::{
    Annotation, BarLine, BarLineType, Fermata, FermataType, Fraction, Placement, Score,
    SegmentItem, SegmentType, Spanner, SpannerAnchor, SpannerType, Track, VoltaInfo,
};

use crate::pass2;
use crate::xml::Element;

/// Lit un `<barline>` (`MusicXmlParserPass2::barline`).
///
/// `tick` est la position courante dans la mesure (`time + mTime` du C++),
/// c'est-à-dire l'endroit où MuseScore place une barre `location="middle"`
/// (`locTick`, importmusicxmlpass2.cpp:5745-5750).
pub(crate) fn read_barline(
    score: &mut Score,
    part_index: usize,
    measure_index: usize,
    element: &Element,
    tick: Fraction,
    senza_misura: bool,
) {
    let location = element.attribute("location").unwrap_or("right");
    let Some(first_staff) = score.parts[part_index].staves.first().copied() else {
        return;
    };
    let first_track = Track::new(first_staff, 0);
    let measure_end = score.measures[measure_index].end_tick();

    if let Some(style) = element.child_text("bar-style") {
        let (kind, span) = barline_type(style, senza_misura);
        if location == "left" {
            let current = score.measures[measure_index].start_bar_line;
            if !current.is_repeat_start() {
                score.measures[measure_index].start_bar_line = kind;
            }
        } else if location == "right" {
            let current = score.measures[measure_index].end_bar_line;
            if !current.is_repeat_end() {
                score.measures[measure_index].end_bar_line = kind;
            }
            // MuseScore représente aussi la barre par un élément sur le
            // segment de fin (`engraving/dom/barline.h`) ; le lecteur ne
            // conservait que le champ de mesure et perdait l'objet à un
            // aller-retour MusicXML (85 items du corpus). Le C++ ajoute la
            // barre à la première voix de *chaque* portée de la partie
            // (`MusicXmlParserPass2::barline`, importmusicxmlpass2.cpp:5819-5832).
            let index =
                pass2::get_segment(score, measure_index, SegmentType::EndBarLine, measure_end);
            let staves = score.parts[part_index].staves.clone();
            for staff_id in staves {
                let mut bar = BarLine::new(kind);
                if let Some((from, to)) = span {
                    bar.span_from = from;
                    bar.span_to = to;
                }
                score.measures[measure_index].segments[index]
                    .set_element(Track::new(staff_id, 0), SegmentItem::BarLine(bar));
            }
        } else if location == "middle" {
            // `loc == "middle"` force la création de l'élément même pour un
            // `bar-style` ordinaire (importmusicxmlpass2.cpp:5819). Sans cet
            // élément, la barre disparaissait à l'import : le champ de mesure
            // ne décrit que les barres de début/fin. Le C++ la pose à la
            // position courante de la mesure (`locTick = tick`), dans la
            // première voix de toutes les portées de la partie.
            add_barline_to_measure(score, part_index, measure_index, kind, span, tick);
        }
    }

    if let Some(repeat) = element.children_named("repeat").next() {
        let times = repeat
            .attribute("times")
            .and_then(|times| times.parse::<u8>().ok())
            .filter(|times| *times > 0)
            .unwrap_or(2);
        match repeat.attribute("direction") {
            Some("forward") => {
                score.measures[measure_index].start_bar_line = BarLineType::StartRepeat;
            }
            Some("backward") => {
                score.measures[measure_index].end_bar_line = BarLineType::EndRepeat;
                score.measures[measure_index].repeat_count = times;
            }
            _ => {}
        }
    }

    if let Some(ending) = element.child("ending") {
        read_ending(score, measure_index, ending, location, first_track);
    }

    for fermata in element.children_named("fermata") {
        let mut value = Fermata::new(fermata_type(fermata));
        value.placement = if fermata.attribute("type") == Some("inverted") {
            Placement::Below
        } else {
            Placement::Above
        };
        value.visible = fermata.attribute("print-object") != Some("no");
        let index = pass2::get_segment(
            score,
            measure_index,
            scoretk_core::model::SegmentType::ChordRest,
            measure_end,
        );
        score.measures[measure_index].segments[index]
            .add_annotation(first_track, Annotation::Fermata(value));
    }
}

/// Pose une barre de milieu de mesure à sa position (`addBarlineToMeasure`,
/// importmusicxmlpass2.cpp:2073-2085) dans la première voix de chaque portée
/// de la partie (`:5819-5832`). Aux extrémités de la mesure, MuseScore utilise
/// le segment de début/fin correspondant ; au milieu, un `BarLine`.
fn add_barline_to_measure(
    score: &mut Score,
    part_index: usize,
    measure_index: usize,
    kind: BarLineType,
    span: Option<(i8, i8)>,
    tick: Fraction,
) {
    let measure_start = score.measures[measure_index].start_tick;
    let kind_segment = if tick == measure_start {
        SegmentType::BeginBarLine
    } else if tick == score.measures[measure_index].end_tick() {
        SegmentType::EndBarLine
    } else {
        SegmentType::BarLine
    };
    let index = pass2::get_segment(score, measure_index, kind_segment, tick);
    let staves = score.parts[part_index].staves.clone();
    let staff_count = staves.len();
    for (position, staff_id) in staves.into_iter().enumerate() {
        // `createBarline` (importmusicxmlpass2.cpp:2047-2063) étend la barre
        // à la portée suivante dans une partie à plusieurs portées, sinon
        // suit `Staff::barLineSpan()`.
        let span_staff = if staff_count > 1 {
            position + 1 < staff_count
        } else {
            score.staff(staff_id).bar_line_span
        };
        let mut bar = BarLine::new(kind);
        bar.span_staff = span_staff;
        if let Some((from, to)) = span {
            bar.span_from = from;
            bar.span_to = to;
        }
        score.measures[measure_index].segments[index]
            .set_element(Track::new(staff_id, 0), SegmentItem::BarLine(bar));
    }
}

/// Type de barre MusicXML et portée associée.
///
/// `dashed`est l'alias C++ de `BROKEN` (`engraving/types/types.h:414-415`) ; le
/// modèle pivot distingue les deux noms, on choisit celui que le lecteur `.mscx`
/// produit pour `<subtype>dashed</subtype>` afin que les deux lectures
/// coïncident. `short`/`tick` ne sont pas des subtypes mais des barres
/// **normales** dont `createBarline` (`importmusicxmlpass2.cpp:2055-2061`)
/// règle l'extension — sauf dans le chant grégorien : la vue dérivée construite
/// par `Gregorian::build_derived_score` (`model/gregorian.rs`) y range ces
/// barres dans les subtypes `Tick`/`Short`, que le porteur XSD `senza-misura`
/// (`xsd:time`) distingue d'une métrique ordinaire. L'aller-retour GABC doit
/// retrouver ces subtypes (régression corrigée en 2026-11-26), sans perdre le
/// gain de lecture des barres courtes métriques.
fn barline_type(style: &str, senza_misura: bool) -> (BarLineType, Option<(i8, i8)>) {
    match style {
        "light-light" => (BarLineType::Double, None),
        "light-heavy" => (BarLineType::End, None),
        "heavy-light" => (BarLineType::StartRepeat, None),
        "heavy-heavy" => (BarLineType::End, None),
        "dashed" => (BarLineType::Dashed, None),
        "dotted" => (BarLineType::Dotted, None),
        "tick" if senza_misura => (BarLineType::Tick, None),
        "short" if senza_misura => (BarLineType::Short, None),
        "tick" => (BarLineType::Normal, Some((-1, -7))),
        "short" => (BarLineType::Normal, Some((2, -2))),
        _ => (BarLineType::Normal, None),
    }
}

/// Type de point d'orgue.
fn fermata_type(element: &Element) -> FermataType {
    match element.text_trimmed() {
        "angled" => FermataType::Short,
        "square" => FermataType::Long,
        "double-angled" => FermataType::VeryShort,
        "double-square" => FermataType::VeryLong,
        "double-dot" => FermataType::LongHenze,
        "half-curve" => FermataType::ShortHenze,
        "curlew" => FermataType::Curlew,
        _ => FermataType::Normal,
    }
}

/// Lit un `<ending>` (`doEnding`).
fn read_ending(
    score: &mut Score,
    measure_index: usize,
    element: &Element,
    _location: &str,
    track: Track,
) {
    let kind = element.attribute("type").unwrap_or("");
    let endings = element
        .attribute("number")
        .unwrap_or("")
        .split([',', ' '])
        .filter_map(|number| number.trim().parse::<u8>().ok())
        .collect::<Vec<_>>();
    let text = element.text_trimmed();
    match kind {
        "start" => {
            let tick = score.measures[measure_index].start_tick;
            let anchor = SpannerAnchor::new(tick, track);
            let mut spanner = Spanner::new(SpannerType::Volta, anchor, anchor);
            spanner.text = Some(text.to_owned());
            spanner.volta = Some(VoltaInfo {
                endings,
                closed: false,
            });
            score.spanners.push(spanner);
        }
        "stop" | "discontinue" => {
            let tick = score.measures[measure_index].end_tick();
            let mut target = None;
            for (index, spanner) in score.spanners.iter().enumerate().rev() {
                if matches!(spanner.kind, SpannerType::Volta)
                    && spanner.end.tick == spanner.start.tick
                {
                    target = Some(index);
                    break;
                }
            }
            if let Some(index) = target {
                score.spanners[index].end = SpannerAnchor::new(tick, track);
                if let Some(info) = score.spanners[index].volta.as_mut() {
                    info.closed = kind == "stop";
                    if !endings.is_empty() {
                        info.endings = endings;
                    }
                }
            }
        }
        _ => {}
    }
}
