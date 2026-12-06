// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : écriture CapXML 2.0 à partir du modèle pivot,
// d'après `CapXML-2.0.0.xsd` (Copyright © 2004-2025 Hartmut Ring, Bernd
// Jungmann, Christian Schauss) et `docs/agents/format-ref/capella.md`.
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

//! `Score` → `score.xml` → archive `.capx`.
//!
//! Les éléments sont écrits dans l'ordre du schéma : `info`, `layout`,
//! `systems`. Une barre est un objet du flux de voix (jamais un attribut de
//! mesure), et les objets de dessin suivent la durée à laquelle ils sont
//! attachés (`CapXML-2.0.0.xsd`, `Chord` / `Rest` / `DrawObjects`).

use std::collections::BTreeMap;
use std::io::Cursor;

use scoretk_capella_common::{
    articulation_name, articulation_type_to_code, clef_type_to_name, duration_to_base,
    dynamic_glyph, format_time, step_index, tuplet_flags_from_numbers, Error, NS_2_0, SCORE_ENTRY,
};
use scoretk_core::model::{
    Annotation, BarLineType, ChordRest, CreditStyle, Fraction, LyricsSyllabic, Note, NoteId,
    OttavaType, RichText, Score, SegmentItem, SpannerType, StaffId, Track, TupletId, VOICES,
};
use scoretk_xml_common::XmlWriter;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::CapellaOptions;

/// Texte d'un `<text>` CapXML, avec la police du `<font>` enfant.
#[derive(Clone, Debug, Default)]
struct DrawText {
    content: String,
    face: String,
    height: f64,
    italic: bool,
    bold: bool,
    align: &'static str,
}

/// Objet de dessin CapXML attaché à la durée qui commence à un tick.
#[derive(Clone, Debug, Default)]
struct Draw {
    /// Texte libre (nuance, texte de portée, tempo…).
    text: Option<DrawText>,
    /// `<slur>`.
    slur: bool,
    /// `<wedge decrescendo="…">`.
    wedge: Option<bool>,
    /// `<volta firstNumber lastNumber>`.
    volta: Option<(u32, u32)>,
    /// `<trill tr="…">`.
    trill: Option<bool>,
    /// `<octaveClef octave="…">`.
    octave: Option<i8>,
    /// Nombre de durées suivantes couvertes (`<basic noteRange>`).
    note_range: usize,
}

/// Produit le document `score.xml`.
pub fn score_xml(score: &Score, options: &CapellaOptions) -> Result<String, Error> {
    let mut writer = XmlWriter::new();
    writer.start_document();
    writer.start_element("score", &[("xmlns", NS_2_0)]);

    // Ordre du schéma CapXML 2.0 (`Info`) : author, keywords, comment,
    // encodingSoftware. Les champs vides sont omis (minOccurs="0").
    writer.start_element("info", &[]);
    if !score.metadata.composer.is_empty() {
        writer.tag("author", &score.metadata.composer);
    }
    if !score.metadata.work_title.is_empty() {
        writer.tag("keywords", &score.metadata.work_title);
    }
    if !score.metadata.lyricist.is_empty() {
        writer.tag("comment", &score.metadata.lyricist);
    }
    // Sans information source, n'écrire aucun `encodingSoftware` plutôt
    // qu'inventer une valeur : l'aller-retour doit garder « absent ».
    if !score.metadata.msc_version.is_empty() {
        writer.tag("encodingSoftware", &score.metadata.msc_version);
    }
    writer.end_element();

    write_layout(&mut writer, score);
    write_page_objects(&mut writer, score);

    writer.start_element("systems", &[]);
    let tempo = tempo_text(score);
    for (index, range) in system_ranges(score, options).into_iter().enumerate() {
        let measures: Vec<_> = score.measures[range.0..range.1].iter().collect();
        write_system(
            &mut writer,
            score,
            &measures,
            index == 0,
            measures.last().is_some_and(|measure| measure.page_break),
            if index == 0 { tempo.as_deref() } else { None },
        );
    }
    writer.end_element(); // systems
    writer.end_element(); // score
    Ok(writer.finish())
}

/// Découpage en systèmes : les sauts lus du pivot sont réécrits tels quels ;
/// sans saut explicite, on retombe sur l'option `measures_per_system`.
fn system_ranges(score: &Score, options: &CapellaOptions) -> Vec<(usize, usize)> {
    let count = score.measures.len();
    let breaks: Vec<usize> = (1..count)
        .filter(|&index| {
            score.measures[index - 1].line_break || score.measures[index].section_break_before
        })
        .collect();
    if breaks.is_empty() {
        let per_system = options.measures_per_system.max(1);
        return (0..count)
            .step_by(per_system)
            .map(|start| (start, (start + per_system).min(count)))
            .collect();
    }
    let mut result = Vec::new();
    let mut start = 0;
    for end in breaks.into_iter().chain(std::iter::once(count)) {
        if end > start {
            result.push((start, end));
        }
        start = end;
    }
    result
}

/// Écrit les textes ancrés à la page comme `<pageObjects>` : CapXML n'a pas
/// d'autre emplacement pour les titres et noms d'auteur.
fn write_page_objects(writer: &mut XmlWriter, score: &Score) {
    if score.engraving.credits.is_empty() {
        return;
    }
    writer.start_element("pageObjects", &[]);
    for credit in &score.engraving.credits {
        let align = match credit.style {
            CreditStyle::Title | CreditStyle::Subtitle => "center",
            CreditStyle::Composer => "right",
            CreditStyle::Lyricist | CreditStyle::Other(_) => "left",
        };
        let size = credit.font_size.unwrap_or(match credit.style {
            CreditStyle::Title => score.engraving.style.title_font_size,
            CreditStyle::Composer => score.engraving.style.composer_font_size,
            CreditStyle::Lyricist => score.engraving.style.lyricist_font_size,
            _ => 11.0,
        });
        let text = draw_text(credit.text.plain(), "Times New Roman", size);
        writer.start_element("drawObj", &[]);
        writer.start_element("text", &[("x", "0"), ("y", "0"), ("align", align)]);
        writer.tag_empty(
            "font",
            &[
                ("face", &text.face),
                ("height", &format!("{:.2}", text.height)),
                ("italic", if text.italic { "true" } else { "false" }),
                ("weight", if text.bold { "700" } else { "400" }),
            ],
        );
        writer.tag("content", &text.content);
        writer.end_element();
        writer.end_element();
    }
    writer.end_element();
}

/// Attributs d'un `<text>` : la police du fragment conservée par le pivot.
fn font_attrs(text: &DrawText) -> Vec<(&'static str, String)> {
    vec![
        ("face", text.face.clone()),
        ("height", format!("{:.2}", text.height)),
        (
            "italic",
            if text.italic { "true" } else { "false" }.to_owned(),
        ),
        ("weight", if text.bold { "700" } else { "400" }.to_owned()),
    ]
}

fn draw_text(content: impl Into<String>, face: &str, height: f64) -> DrawText {
    DrawText {
        content: content.into(),
        face: face.to_owned(),
        height,
        italic: false,
        bold: false,
        align: "left",
    }
}

fn text_from_rich(rich: &RichText, face: &str, height: f64) -> DrawText {
    let mut result = draw_text(rich.plain(), face, height);
    if let Some(format) = rich.fragments().first().map(|fragment| &fragment.format) {
        if let Some(family) = &format.font_family {
            result.face.clone_from(family);
        }
        if let Some(size) = format.font_size {
            result.height = size;
        }
        result.italic = format.italic;
        result.bold = format.bold;
    }
    result
}

/// Texte du tempo tel que lu du format source, conservé sans conversion.
fn tempo_text(score: &Score) -> Option<String> {
    let track = Track::new(scoretk_core::model::StaffId::from_index(0), 0);
    score
        .measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .flat_map(|segment| segment.annotations_on(track))
        .find_map(|annotation| match annotation {
            scoretk_core::model::Annotation::Tempo(tempo) => Some(tempo.text.plain().to_owned()),
            _ => None,
        })
}

/// `<layout>` : une `staffLayout` par portée, avec noms, clef et instrument ;
/// les portées d'une même partie forment un `<bracket>`.
/// `PaperNorm` du schéma : écrire le nom normé quand les dimensions du style
/// en sont proches, sinon les dimensions explicites `paperSizeX/Y`.
fn paper_name(width_mm: f64, height_mm: f64) -> Option<&'static str> {
    let (short, long) = (width_mm.min(height_mm), width_mm.max(height_mm));
    let near = |value: f64, expected: f64| (value - expected).abs() < 0.6;
    Some(match (short, long) {
        (w, h) if near(w, 210.0) && near(h, 297.0) => "A4",
        (w, h) if near(w, 148.0) && near(h, 210.0) => "A5",
        (w, h) if near(w, 297.0) && near(h, 420.0) => "A3",
        (w, h) if near(w, 250.0) && near(h, 353.0) => "B4",
        (w, h) if near(w, 176.0) && near(h, 250.0) => "B5",
        (w, h) if near(w, 215.9) && near(h, 279.4) => "Letter",
        (w, h) if near(w, 215.9) && near(h, 355.6) => "Legal",
        (w, h) if near(w, 279.4) && near(h, 431.8) => "Tabloid",
        _ => return None,
    })
}

fn write_pages(writer: &mut XmlWriter, score: &Score) {
    let style = &score.engraving.style;
    let width = style.page_width_in * 25.4;
    let height = style.page_height_in * 25.4;
    let landscape = width > height;
    let even_pages = style.page_two_sided
        && (style.page_even_left_margin_in != style.page_odd_left_margin_in
            || style.page_even_top_margin_in != style.page_odd_top_margin_in
            || style.page_even_right_margin_in != style.page_odd_right_margin_in
            || style.page_even_bottom_margin_in != style.page_odd_bottom_margin_in);
    for even in [false, true]
        .into_iter()
        .take(if even_pages { 2 } else { 1 })
    {
        let (left, top, right, bottom) = if even {
            (
                style.page_even_left_margin_in,
                style.page_even_top_margin_in,
                style.page_even_right_margin_in,
                style.page_even_bottom_margin_in,
            )
        } else {
            (
                style.page_odd_left_margin_in,
                style.page_odd_top_margin_in,
                style.page_odd_right_margin_in,
                style.page_odd_bottom_margin_in,
            )
        };
        let mut attributes = vec![
            ("left", format!("{:.2}", left * 25.4)),
            ("top", format!("{:.2}", top * 25.4)),
            ("right", format!("{:.2}", right * 25.4)),
            ("bottom", format!("{:.2}", bottom * 25.4)),
        ];
        if let Some(name) = paper_name(width, height) {
            attributes.push(("paperSize", name.to_owned()));
        } else {
            attributes.push(("paperSizeX", format!("{width:.2}")));
            attributes.push(("paperSizeY", format!("{height:.2}")));
        }
        if landscape {
            attributes.push(("landscape", "true".to_owned()));
        }
        if even {
            attributes.push(("even", "true".to_owned()));
        }
        let borrowed: Vec<(&str, &str)> = attributes
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        writer.tag_empty("pages", &borrowed);
    }
}

fn write_layout(writer: &mut XmlWriter, score: &Score) {
    let style = &score.engraving.style;
    writer.start_element("layout", &[]);
    write_pages(writer, score);
    writer.start_element("distances", &[]);
    writer.tag_empty(
        "staffLines",
        &[
            (
                "small",
                &format!("{:.4}", style.spatium_mm * style.small_staff_mag),
            ),
            ("normal", &format!("{:.4}", style.spatium_mm)),
        ],
    );
    writer.tag_empty(
        "systems",
        &[
            ("top", &format!("{:.0}", style.frame_system_distance_sp)),
            ("between", &format!("{:.0}", style.min_system_distance_sp)),
        ],
    );
    writer.end_element();

    writer.start_element("staves", &[]);
    for (index, staff) in score.staves.iter().enumerate() {
        let part = score.part(staff.part);
        // `description` est une clé de layout, pas un nom affiché : elle peut
        // être inventée. Les noms d'instrument, eux, doivent rester vides si
        // la source ne les portait pas (sinon MusicXML invente un `<part-name>`).
        let description = format!("Staff{}", index + 1);
        let name = &part.long_name;
        let abbrev = &part.short_name;
        writer.start_element("staffLayout", &[("description", &description)]);
        writer.start_element(
            "notation",
            &[("defaultClef", clef_type_to_name(staff.default_clef.concert))],
        );
        writer.tag_empty(
            "barlines",
            &[
                ("mode", "full"),
                ("from", "1"),
                ("to", &score.staves.len().to_string()),
            ],
        );
        writer.end_element(); // notation
        writer.tag_empty(
            "distances",
            &[
                ("lineDist", "normal"),
                ("top", &format!("{:.0}", style.akkolade_distance_sp)),
                ("bottom", &format!("{:.0}", style.staff_distance_sp)),
            ],
        );
        writer.start_element("instrument", &[("name", name), ("abbrev", abbrev)]);
        writer.tag("name", name);
        writer.tag("abbrev", abbrev);
        writer.tag("pairName", "");
        writer.tag("pairAbbrev", "");
        writer.end_element();
        writer.tag_empty(
            "sound",
            &[
                (
                    "instr",
                    &part.instrument.midi_program.unwrap_or(0).to_string(),
                ),
                ("volume", &part.instrument.volume.unwrap_or(80).to_string()),
            ],
        );
        writer.end_element();
    }
    writer.end_element(); // staves

    let brackets: Vec<&scoretk_core::model::Part> = score
        .parts
        .iter()
        .filter(|part| part.staves.len() > 1)
        .collect();
    if !brackets.is_empty() {
        writer.start_element("brackets", &[]);
        for part in brackets {
            let from = part.staves[0].index();
            let to = part.staves[part.staves.len() - 1].index();
            writer.tag_empty(
                "bracket",
                &[("from", &from.to_string()), ("to", &to.to_string())],
            );
        }
        writer.end_element(); // brackets
    }
    writer.end_element(); // layout
}

/// Un système CapXML contient toutes les portées pour une tranche de mesures.
fn write_system(
    writer: &mut XmlWriter,
    score: &Score,
    measures: &[&scoretk_core::model::Measure],
    first_system: bool,
    page_break: bool,
    tempo: Option<&str>,
) {
    let style = &score.engraving.style;
    let indent = if first_system && style.enable_indentation_on_first_system {
        format!("{:.0}", style.first_system_indentation_sp)
    } else {
        "-1".to_owned()
    };
    let mut attributes = vec![
        ("beamGrouping", "2".to_owned()),
        ("justified", "true".to_owned()),
        ("leftIndent", indent),
    ];
    if page_break {
        // `@pageBreak` du schéma CapXML (`xsd:253`) : la page se termine
        // après ce système.
        attributes.push(("pageBreak", "true".to_owned()));
    }
    if let Some(tempo) = tempo {
        attributes.push(("tempo", tempo.to_owned()));
    }
    let borrowed: Vec<(&str, &str)> = attributes
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    writer.start_element("system", &borrowed);
    writer.start_element("staves", &[]);
    for (staff_index, staff) in score.staves.iter().enumerate() {
        let part = score.part(staff.part);
        let description = format!("Staff{}", staff_index + 1);
        let nominal = measures
            .first()
            .map_or(Fraction::ONE, |measure| measure.nominal_len);
        let numerator = measures
            .first()
            .map_or(nominal.numerator(), |measure| measure.time_sig_numerator)
            .max(1);
        // `Measure::time_sig_numerator` garde le numérateur non réduit :
        // 4/4 est stocké comme 1/1 avec numérateur 4, 6/8 comme 3/4 avec
        // numérateur 6. Le dénominateur se reconstruit par ce rapport.
        let denominator = if nominal.numerator() > 0 {
            nominal.denominator() * (numerator / nominal.numerator())
        } else {
            4
        }
        .clamp(1, 128) as i32;
        writer.start_element(
            "staff",
            &[
                ("layout", &description),
                ("defaultTime", &format!("{numerator}/{denominator}")),
            ],
        );
        writer.start_element("voices", &[]);
        let any_events = (0..VOICES).any(|voice| {
            has_events(
                measures,
                Track::new(StaffId::from_index(staff_index), voice as u8),
            )
        });
        if any_events {
            for voice in 0..VOICES {
                let track = Track::new(StaffId::from_index(staff_index), voice as u8);
                if has_events(measures, track) {
                    write_voice(writer, score, measures, track, &part.long_name);
                }
            }
        } else {
            // Une portée vide d'un système doit quand même contenir une voix
            // (schéma `Staves`) : `convertCapella` la remplit de silences.
            write_empty_voice(writer, measures.len());
        }
        writer.end_element(); // voices
        writer.end_element(); // staff
    }
    writer.end_element(); // staves
    writer.end_element(); // system
}

fn write_empty_voice(writer: &mut XmlWriter, measures: usize) {
    writer.start_element("voice", &[("stemDir", "none")]);
    writer.start_element("lyricsSettings", &[("firstLine", "6"), ("lineDist", "2.5")]);
    writer.tag_empty("font", &[("face", "Times New Roman"), ("height", "11")]);
    writer.end_element(); // lyricsSettings
    writer.start_element("noteObjects", &[]);
    writer.start_element("rest", &[]);
    let base = measures.max(1).to_string();
    writer.tag_empty(
        "duration",
        &[("base", &base), ("dots", "0"), ("noDuration", "false")],
    );
    writer.end_element(); // rest
    writer.end_element(); // noteObjects
    writer.end_element(); // voice
}

fn has_events(measures: &[&scoretk_core::model::Measure], track: Track) -> bool {
    measures.iter().any(|measure| {
        measure
            .segments
            .iter()
            .any(|segment| segment.element(track).is_some())
    })
}

/// Suite d'objets d'une voix, dans l'ordre du temps.
fn write_voice(
    writer: &mut XmlWriter,
    score: &Score,
    measures: &[&scoretk_core::model::Measure],
    track: Track,
    _part_name: &str,
) {
    writer.start_element("voice", &[("stemDir", "none")]);
    writer.start_element("lyricsSettings", &[("firstLine", "6"), ("lineDist", "2.5")]);
    writer.tag_empty("font", &[("face", "Times New Roman"), ("height", "11")]);
    writer.end_element();

    let mut draws = collect_draws(score, measures, track);
    let bracket_ticks = tuplet_brackets(score, measures, track);

    writer.start_element("noteObjects", &[]);
    for measure in measures {
        if track.voice() == 0 && measure.start_bar_line.is_repeat_start() {
            let kind = if measure.start_bar_line == BarLineType::StartRepeat {
                "repBegin"
            } else {
                "repEndBegin"
            };
            writer.tag_empty("barline", &[("type", kind)]);
        }
        for segment in &measure.segments {
            if let Some(item) = segment.element(track) {
                match item {
                    SegmentItem::Clef(clef) => {
                        writer.tag_empty("clefSign", &[("clef", clef_type_to_name(clef.concert))])
                    }
                    SegmentItem::KeySig(key) => writer.tag_empty(
                        "keySign",
                        &[("fifths", &key.concert_key.fifths().to_string())],
                    ),
                    SegmentItem::TimeSig(sig) => writer.tag_empty(
                        "timeSign",
                        &[("time", &format_time(sig.numerator, sig.denominator, false))],
                    ),
                    SegmentItem::ChordRest(chord_rest) => {
                        let extra = draws.remove(&segment.tick).unwrap_or_default();
                        write_duration(
                            writer,
                            score,
                            chord_rest,
                            &extra,
                            bracket_ticks.get(&segment.tick).copied(),
                            measure.len,
                        );
                    }
                    _ => {}
                }
            }
        }
        if track.voice() == 0 {
            let kind = match measure.end_bar_line {
                BarLineType::Normal | BarLineType::StartRepeat => None,
                BarLineType::Double | BarLineType::DoubleDotted => Some("double"),
                BarLineType::End => Some("end"),
                BarLineType::EndRepeat => Some("repEnd"),
                BarLineType::EndStartRepeat => Some("repEndBegin"),
                BarLineType::Dashed => Some("dashed"),
                _ => None,
            };
            if let Some(kind) = kind {
                writer.tag_empty("barline", &[("type", kind)]);
            }
        }
    }
    writer.end_element(); // noteObjects
    writer.end_element(); // voice
}

/// Nuances, textes, slurs, soufflets, voltas et trilles, rangés par tick de début.
fn collect_draws(
    score: &Score,
    measures: &[&scoretk_core::model::Measure],
    track: Track,
) -> BTreeMap<Fraction, Vec<Draw>> {
    let mut result: BTreeMap<Fraction, Vec<Draw>> = BTreeMap::new();
    for measure in measures {
        for segment in &measure.segments {
            for annotation in segment.annotations_on(track) {
                if let Some(text) = annotation_draw_text(annotation) {
                    result.entry(segment.tick).or_default().push(Draw {
                        text: Some(text),
                        note_range: 0,
                        ..Draw::default()
                    });
                }
            }
        }
    }
    let ticks: Vec<Fraction> = measures
        .iter()
        .flat_map(|measure| measure.segments.iter())
        .filter(|segment| segment.element(track).is_some())
        .map(|segment| segment.tick)
        .collect();
    for spanner in &score.spanners {
        if spanner.start.track != track {
            continue;
        }
        let range = ticks
            .iter()
            .skip_while(|tick| **tick < spanner.start.tick)
            .take_while(|tick| **tick <= spanner.end.tick)
            .count()
            .saturating_sub(1);
        let mut draw = Draw {
            note_range: range,
            ..Draw::default()
        };
        match &spanner.kind {
            SpannerType::Slur => draw.slur = true,
            SpannerType::Hairpin(kind) => {
                use scoretk_core::model::HairpinType;
                draw.wedge = Some(*kind == HairpinType::Diminuendo);
            }
            SpannerType::Volta => {
                let endings = spanner
                    .volta
                    .as_ref()
                    .map(|info| info.endings.clone())
                    .unwrap_or_default();
                let first = endings.first().copied().unwrap_or(1);
                let last = endings.last().copied().unwrap_or(first);
                draw.volta = Some((u32::from(first), u32::from(last)));
            }
            SpannerType::Trill => draw.trill = Some(true),
            SpannerType::Ottava(kind) => {
                draw.octave = Some(match kind {
                    OttavaType::FifteenthUp => 2,
                    OttavaType::OctaveUp => 1,
                    OttavaType::OctaveDown => -1,
                    OttavaType::FifteenthDown => -2,
                });
            }
            _ => continue,
        }
        result.entry(spanner.start.tick).or_default().push(draw);
    }
    result
}

fn annotation_draw_text(annotation: &Annotation) -> Option<DrawText> {
    match annotation {
        Annotation::Dynamic(dynamic) => Some(draw_text(
            dynamic_glyph(&dynamic.text).map_or(dynamic.text.clone(), |glyph| glyph.to_string()),
            "capella3",
            11.0,
        )),
        Annotation::StaffText(text) => Some(text_from_rich(&text.text, "Times New Roman", 11.0)),
        Annotation::SystemText(text) => Some(text_from_rich(&text.text, "Times New Roman", 11.0)),
        Annotation::Fermata(_) => Some(draw_text("u", "capella3", 11.0)),
        // Le tempo est réécrit dans `@tempo` du système, pas comme texte :
        // le relire ici produirait un StaffText supplémentaire.
        Annotation::Tempo(_) => None,
        Annotation::RehearsalMark(mark) => {
            Some(text_from_rich(&mark.text, "Times New Roman", 11.0))
        }
        _ => None,
    }
}

/// Premier membre de chaque n-olet porte le `<bracket noteRange>` indiquant
/// combien de durées suivantes appartiennent au même n-olet.
fn tuplet_brackets(
    score: &Score,
    _measures: &[&scoretk_core::model::Measure],
    track: Track,
) -> BTreeMap<Fraction, (usize, u32)> {
    // Les groupes sont calculés sur toute la partition, pas sur le système en
    // cours : un n-olet qui chevauche deux systèmes ne doit pas être réouvert.
    let mut groups: BTreeMap<TupletId, Vec<Fraction>> = BTreeMap::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            if let Some(SegmentItem::ChordRest(chord_rest)) = segment.element(track) {
                if let Some(id) = chord_rest.tuplet {
                    groups.entry(id).or_default().push(segment.tick);
                }
            }
        }
    }
    let mut result = BTreeMap::new();
    for (id, ticks) in groups {
        // Même un n-olet d'une seule durée porte son `<bracket noteRange="0">`
        // : sans lui, la relecture regrouperait les n-olets voisins.
        let count = score.tuplet(id).actual_notes.clamp(2, 15) as u32;
        result.insert(ticks[0], (ticks.len() - 1, count));
    }
    result
}

/// `<chord>` ou `<rest>` : durée, paroles, dessins, puis têtes (ordre XSD).
fn write_duration(
    writer: &mut XmlWriter,
    score: &Score,
    chord_rest: &ChordRest,
    draws: &[Draw],
    bracket: Option<(usize, u32)>,
    measure_len: Fraction,
) {
    if let Some(chord) = chord_rest.chord_ref() {
        for grace in &chord.grace_chords {
            write_grace(writer, score, grace);
        }
    }
    writer.start_element(
        if chord_rest.is_chord() {
            "chord"
        } else {
            "rest"
        },
        &[],
    );
    write_duration_element(writer, score, chord_rest, bracket, measure_len);
    if let Some(chord) = chord_rest.chord_ref() {
        // `articulation/@type` est une liste XSD : les types CapXML sont
        // réécrits sous leur nom exact, y compris `staccato tenuto`.
        let names: Vec<&str> = chord
            .articulations
            .iter()
            .filter_map(|articulation| {
                articulation_type_to_code(&articulation.kind).and_then(articulation_name)
            })
            .collect();
        if !names.is_empty() {
            writer.tag_empty("articulation", &[("type", &names.join(" "))]);
        }
    }
    write_lyrics(writer, chord_rest);
    if !draws.is_empty() || bracket.is_some() {
        writer.start_element("drawObjects", &[]);
        for draw in draws {
            write_draw(writer, draw);
        }
        if let Some((range, count)) = bracket {
            writer.start_element("drawObj", &[]);
            writer.tag_empty(
                "bracket",
                &[
                    ("x1", "1"),
                    ("y1", "-2"),
                    ("x2", "1"),
                    ("y2", "-2"),
                    ("orientation", "up"),
                    ("number", &count.to_string()),
                ],
            );
            writer.tag_empty("basic", &[("noteRange", &range.to_string())]);
            writer.end_element();
        }
        writer.end_element();
    }
    if let Some(chord) = chord_rest.chord_ref() {
        if !chord.notes.is_empty() {
            writer.start_element("heads", &[]);
            for note_id in &chord.notes {
                write_head(writer, score, *note_id);
            }
            writer.end_element();
        }
    }
    writer.end_element();
}

fn write_draw(writer: &mut XmlWriter, draw: &Draw) {
    writer.start_element("drawObj", &[]);
    if let Some(text) = &draw.text {
        writer.start_element("text", &[("x", "0"), ("y", "-6"), ("align", text.align)]);
        let attributes = font_attrs(text);
        let borrowed: Vec<(&str, &str)> = attributes
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        writer.tag_empty("font", &borrowed);
        writer.tag("content", &text.content);
        writer.end_element();
    }
    if draw.slur {
        // Le schéma exige quatre points de Bézier ; le modèle n'en porte pas,
        // nous écrivons une courbe neutre qui ne change pas la lecture.
        writer.tag_empty(
            "slur",
            &[
                ("x1", "0"),
                ("y1", "0"),
                ("x2", "1"),
                ("y2", "0"),
                ("x3", "1"),
                ("y3", "0"),
                ("x4", "2"),
                ("y4", "0"),
            ],
        );
    }
    if let Some(decrescendo) = draw.wedge {
        writer.tag_empty(
            "wedge",
            &[
                ("x1", "0"),
                ("y1", "-6"),
                ("x2", "1"),
                ("y2", "-6"),
                ("decrescendo", if decrescendo { "true" } else { "false" }),
            ],
        );
    }
    if let Some((first, last)) = draw.volta {
        writer.tag_empty(
            "volta",
            &[
                ("x1", "0"),
                ("x2", "1"),
                ("y", "-6"),
                ("firstNumber", &first.to_string()),
                ("lastNumber", &last.to_string()),
            ],
        );
    }
    if let Some(trill) = draw.trill {
        writer.tag_empty(
            "trill",
            &[
                ("x1", "0"),
                ("x2", "1"),
                ("y", "0"),
                ("tr", if trill { "true" } else { "false" }),
            ],
        );
    }
    if let Some(octave) = draw.octave {
        writer.tag_empty(
            "octaveClef",
            &[
                ("x1", "0"),
                ("x2", "1"),
                ("y", "0"),
                ("octave", &octave.to_string()),
            ],
        );
    }
    if draw.note_range > 0 {
        writer.tag_empty("basic", &[("noteRange", &draw.note_range.to_string())]);
    }
    writer.end_element();
}

fn write_duration_element(
    writer: &mut XmlWriter,
    score: &Score,
    chord_rest: &ChordRest,
    bracket: Option<(usize, u32)>,
    measure_len: Fraction,
) {
    let (base, dots, no_duration) = if chord_rest.is_full_measure_rest() {
        let count = (chord_rest.ticks_in_measure(measure_len) / measure_len)
            .numerator()
            .max(1);
        (count.to_string(), 0, false)
    } else {
        let base = duration_to_base(chord_rest.duration.kind).unwrap_or("1/4");
        (
            base.to_owned(),
            u32::from(chord_rest.duration.dots).min(3),
            chord_rest.duration.ticks() <= Fraction::ZERO,
        )
    };
    writer.start_element(
        "duration",
        &[
            ("base", &base),
            ("dots", &dots.to_string()),
            ("noDuration", if no_duration { "true" } else { "false" }),
        ],
    );
    if let Some(id) = chord_rest.tuplet {
        let tuplet = score.tuplet(id);
        let (actual, normal) = tuplet.displayed_numbers();
        let count = actual.clamp(2, 15) as u32;
        let (tripartite, prolong) = tuplet_flags_from_numbers(actual, normal);
        writer.tag_empty(
            "tuplet",
            &[
                ("count", &count.to_string()),
                ("tripartite", if tripartite { "true" } else { "false" }),
                ("prolong", if prolong { "true" } else { "false" }),
            ],
        );
    }
    writer.end_element();
    let _ = bracket;
}

/// Un accord d'agrément CapXML est un `<chord noDuration="true">` placé
/// avant l'accord principal (`noDuration` + visible = grace, `capella.cpp:659`).
fn write_grace(writer: &mut XmlWriter, score: &Score, grace: &scoretk_core::model::GraceChord) {
    writer.start_element("chord", &[]);
    let base = duration_to_base(grace.duration.kind).unwrap_or("1/8");
    writer.start_element(
        "duration",
        &[
            ("base", base),
            ("dots", &grace.duration.dots.to_string()),
            ("noDuration", "true"),
        ],
    );
    writer.end_element();
    use scoretk_core::model::GraceType;
    match grace.chord.grace {
        Some(GraceType::Grace8After)
        | Some(GraceType::Grace16After)
        | Some(GraceType::Grace32After) => {
            writer.tag_empty("display", &[("postGrace", "true")]);
        }
        Some(GraceType::Acciaccatura) => {
            writer.tag_empty("stem", &[("tremoloBars", "1")]);
        }
        _ => {}
    }
    if !grace.chord.notes.is_empty() {
        writer.start_element("heads", &[]);
        for id in &grace.chord.notes {
            write_head(writer, score, *id);
        }
        writer.end_element();
    }
    writer.end_element();
}

fn write_head(writer: &mut XmlWriter, score: &Score, id: NoteId) {
    let note: &Note = score.note(id);
    let tpc_name = scoretk_core::model::tpc::name(note.tpc);
    let step = tpc_name.as_bytes().first().copied().unwrap_or(b'C') as char;
    let alter = tpc_name
        .chars()
        .filter(|character| *character == '#')
        .count() as i32
        - tpc_name
            .chars()
            .filter(|character| *character == 'b')
            .count() as i32;
    let mut octave = note.pitch / 12;
    if step == 'B' && note.pitch.is_multiple_of(12) {
        octave -= 1;
    } else if step == 'C' && note.pitch % 12 == 11 {
        octave += 1;
    }
    let pitch = format!("{step}{octave}");
    writer.start_element("head", &[("pitch", &pitch)]);
    if let Some(accidental) = &note.accidental {
        let display = if !accidental.visible {
            "suppress"
        } else if accidental.parentheses {
            "parenth"
        } else if accidental.user {
            "force"
        } else {
            "auto"
        };
        writer.tag_empty(
            "alter",
            &[("step", &alter.to_string()), ("display", display)],
        );
    } else if alter != 0 {
        writer.tag_empty("alter", &[("step", &alter.to_string())]);
    }
    if note.tie_forward.is_some() {
        writer.tag_empty("tie", &[("begin", "true")]);
    }
    writer.end_element();
    let _ = step_index(step);
}

fn write_lyrics(writer: &mut XmlWriter, chord_rest: &ChordRest) {
    if chord_rest.lyrics.is_empty() {
        return;
    }
    writer.start_element("lyric", &[]);
    for lyric in &chord_rest.lyrics {
        let hyphen = lyric.syllabic == LyricsSyllabic::Begin;
        let mut attributes = vec![
            ("i".to_owned(), lyric.verse.to_string()),
            (
                "hyphen".to_owned(),
                if hyphen { "true" } else { "false" }.to_owned(),
            ),
        ];
        if let Some(stanza) = &lyric.stanza {
            attributes.push(("verseNumber".to_owned(), stanza.clone()));
        }
        let borrowed: Vec<(&str, &str)> = attributes
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        writer.tag_with("verse", &borrowed, &lyric.text);
    }
    writer.end_element();
}

/// Écrit l'archive ZIP : une seule entrée `score.xml`.
pub fn zip_capx(xml: &str) -> Result<Vec<u8>, Error> {
    let mut output = Vec::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut output));
        zip.start_file(SCORE_ENTRY, SimpleFileOptions::default())
            .map_err(|error| Error::Zip(error.to_string()))?;
        std::io::Write::write_all(&mut zip, xml.as_bytes())
            .map_err(|error| Error::Zip(error.to_string()))?;
        zip.finish()
            .map_err(|error| Error::Zip(error.to_string()))?;
    }
    Ok(output)
}
