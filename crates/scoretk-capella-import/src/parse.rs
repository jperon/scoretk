// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `src/importexport/capella/internal/capxml.cpp` de MuseScore
// Studio 4.7.4, Copyright (C) MuseScore Limited and others, modifié (réécrit
// en Rust) en 2026.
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

//! CapXML → modèle intermédiaire [`Capella`].
//!
//! Les noms d'éléments et d'attributs suivent le schéma CapXML 5.4 publié et
//! `importCapXml` (`capxml.cpp:1412-1440`) : l'archive ne contient que
//! `score.xml` et la racine est `<score>`. Comme dans le C++, les noms sont
//! comparés sans namespace (le schéma utilise 1.0, 2.0 ou 5.4).

use std::io::{Cursor, Read};

use scoretk_capella_common::{
    articulation_code, barline_type, base_to_duration, clef_name_to_type, parse_time,
    tuplet_normal_denominator, Error, Result, SCORE_ENTRY,
};
use scoretk_core::model::{BarLineType, Duration, Fraction};
use scoretk_xml_common::Element;
use zip::ZipArchive;

use crate::model::{
    Bracket, Capella, DrawObject, DurEvent, Event, Head, Layout, PageSetup, PageText, Staff,
    System, TextData, Voice,
};

/// Lit l'archive ZIP et analyse `score.xml`.
pub fn read(bytes: &[u8]) -> Result<Capella> {
    let xml = zip_score_xml(bytes)?;
    let text = decode_xml(&xml)?;
    let root = scoretk_xml_common::parse(text.as_bytes())
        .map_err(|error| Error::Xml(error.to_string()))?;
    if root.name != "score" {
        return Err(Error::Invalid(format!(
            "racine « {} » (attendu score)",
            root.name
        )));
    }
    let mut capella = Capella::default();
    if let Some(info) = root.child("info") {
        capella.info.author = info.child_text("author").unwrap_or_default().to_owned();
        capella.info.keywords = info.child_text("keywords").unwrap_or_default().to_owned();
        capella.info.comment = info.child_text("comment").unwrap_or_default().to_owned();
        capella.info.encoding_software = info
            .child_text("encodingSoftware")
            .unwrap_or_default()
            .to_owned();
    }
    if let Some(layout) = root.child("layout") {
        read_layout(layout, &mut capella);
    }
    if let Some(page_objects) = root.child("pageObjects") {
        for draw_obj in page_objects.children_named("drawObj") {
            for child in &draw_obj.children {
                match child.name.as_str() {
                    "text" => capella.page_texts.push(PageText::Text(read_text(child))),
                    "richText" => capella.page_texts.push(PageText::RichText),
                    _ => {}
                }
            }
        }
    }
    if let Some(systems) = root.child("systems") {
        for system in systems.children_named("system") {
            capella.systems.push(read_system(system, &capella.layouts));
        }
    }
    if capella.layouts.is_empty() {
        return Err(Error::Invalid("aucun staffLayout dans <layout>".to_owned()));
    }
    Ok(capella)
}

/// `importCapXml` (`capxml.cpp:1414-1439`) : une seule entrée, `score.xml`.
fn zip_score_xml(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|error| Error::Zip(error.to_string()))?;
    let mut entry = archive
        .by_name(SCORE_ENTRY)
        .map_err(|error| Error::Zip(format!("{SCORE_ENTRY} : {error}")))?;
    let mut xml = Vec::new();
    entry
        .read_to_end(&mut xml)
        .map_err(|error| Error::Zip(error.to_string()))?;
    Ok(xml)
}

/// CapXML 1.0 déclare `ISO-8859-1`, CapXML 2.0 `utf-8`
/// (`format-ref/capella.md` §1) : respecter la déclaration, pas supposer UTF-8.
fn decode_xml(bytes: &[u8]) -> Result<String> {
    let header = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_ascii_lowercase();
    if header.contains("iso-8859-1") || header.contains("latin1") || header.contains("latin-1") {
        return Ok(bytes.iter().map(|byte| char::from(*byte)).collect());
    }
    if header.contains("utf-16") {
        return Err(Error::Unsupported("score.xml encodé en UTF-16".to_owned()));
    }
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

fn attribute_f64(element: &Element, name: &str) -> Option<f64> {
    element
        .attribute(name)
        .and_then(|value| value.parse().ok())
        .filter(|value: &f64| value.is_finite())
}

fn attribute_bool(element: &Element, name: &str) -> bool {
    matches!(element.attribute(name), Some("true" | "1"))
}

/// `PaperNorm` du schéma CapXML 5.4, en millimètres (feuille à l'endroit).
fn paper_size_mm(name: &str) -> Option<(f64, f64)> {
    Some(match name {
        "A4" => (210.0, 297.0),
        "A5" => (148.0, 210.0),
        "A3" => (297.0, 420.0),
        "B4" => (250.0, 353.0),
        "B5" => (176.0, 250.0),
        "Letter" => (215.9, 279.4),
        "Legal" => (215.9, 355.6),
        "Tabloid" => (279.4, 431.8),
        _ => return None,
    })
}

/// `<layout><pages>` : `@paperSize` prime `@paperSizeX/Y` (schéma `Pages`).
fn read_page(element: &Element) -> PageSetup {
    let (width_mm, height_mm) = element
        .attribute("paperSize")
        .and_then(paper_size_mm)
        .or_else(|| {
            let width = attribute_f64(element, "paperSizeX")?;
            let height = attribute_f64(element, "paperSizeY")?;
            Some((width, height))
        })
        .map(|(width, height)| {
            if attribute_bool(element, "landscape") {
                (height, width)
            } else {
                (width, height)
            }
        })
        .unzip();
    PageSetup {
        even: attribute_bool(element, "even"),
        left_mm: attribute_f64(element, "left"),
        top_mm: attribute_f64(element, "top"),
        right_mm: attribute_f64(element, "right"),
        bottom_mm: attribute_f64(element, "bottom"),
        width_mm,
        height_mm,
    }
}

/// `<layout><distances>` : `staffLines` en millimètres, `systems` en unités
/// de distance entre lignes de portée (`capxLayoutDistances`, `capxml.cpp:1228`).
fn read_layout_distances(element: &Element, capella: &mut Capella) {
    for child in &element.children {
        match child.name.as_str() {
            "staffLines" => {
                let small = attribute_f64(child, "small");
                let normal = attribute_f64(child, "normal");
                if let (Some(small), Some(normal)) = (small, normal) {
                    capella.staff_lines = Some((small, normal));
                }
            }
            "systems" => {
                let top = attribute_f64(child, "top");
                let between = attribute_f64(child, "between");
                capella.system_distances = Some((top.unwrap_or(0.0), between.unwrap_or(0.0)));
            }
            _ => {}
        }
    }
}

/// `<layout><staves><staffLayout>` et `<layout><brackets><bracket>`.
fn read_layout(layout: &Element, capella: &mut Capella) {
    for page in layout.children_named("pages") {
        capella.pages.push(read_page(page));
    }
    for distances in layout.children_named("distances") {
        read_layout_distances(distances, capella);
    }
    if let Some(staves) = layout.child("staves") {
        for staff in staves.children_named("staffLayout") {
            let mut result = Layout {
                description: staff
                    .attribute("description")
                    .unwrap_or_default()
                    .to_owned(),
                ..Layout::default()
            };
            if let Some(notation) = staff.child("notation") {
                result.clef = clef_name_to_type(notation.attribute("defaultClef").unwrap_or(""));
                if let Some(barlines) = notation.child("barlines") {
                    result.bar_line_span = barlines.attribute("mode") == Some("internal");
                }
            }
            // `<distances top bottom>` sont des `Gap` (unités de portée) et
            // s'ajoutent aux distances globales (`StaffLayout` du schéma).
            if let Some(distances) = staff.child("distances") {
                result.distance_top = attribute_f64(distances, "top");
                result.distance_bottom = attribute_f64(distances, "bottom");
            }
            if let Some(instrument) = staff.child("instrument") {
                result.name = instrument.child_text("name").unwrap_or_default().to_owned();
                result.abbrev = instrument
                    .child_text("abbrev")
                    .unwrap_or_default()
                    .to_owned();
                if result.name.is_empty() {
                    result.name = instrument.attribute("name").unwrap_or_default().to_owned();
                }
                if result.abbrev.is_empty() {
                    result.abbrev = instrument
                        .attribute("abbrev")
                        .unwrap_or_default()
                        .to_owned();
                }
            }
            if let Some(sound) = staff.child("sound") {
                result.program = sound
                    .attribute("instr")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                result.volume = sound
                    .attribute("volume")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(80);
            }
            capella.layouts.push(result);
        }
    }
    if let Some(brackets) = layout.child("brackets") {
        for bracket in brackets.children_named("bracket") {
            let from = bracket
                .attribute("from")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let to = bracket
                .attribute("to")
                .and_then(|v| v.parse().ok())
                .unwrap_or(from);
            capella.brackets.push(Bracket { from, to });
        }
    }
}

/// `<system>` : les portées sont indexées par `staffLayout/@description`
/// (`findStaffIndex`, `capxml.cpp:939-951`).
fn read_system(system: &Element, layouts: &[Layout]) -> System {
    let result = System {
        tempo: system.attribute("tempo").map(str::to_owned),
        page_break: attribute_bool(system, "pageBreak"),
        left_indent: system
            .attribute("leftIndent")
            .and_then(|value| value.parse().ok()),
        staves: Vec::new(),
    };
    let mut result = result;
    if let Some(staves) = system.child("staves") {
        for staff in staves.children_named("staff") {
            let layout = staff
                .attribute("layout")
                .and_then(|wanted| layouts.iter().position(|entry| entry.description == wanted))
                .unwrap_or(result.staves.len());
            let default_time = parse_time(staff.attribute("defaultTime").unwrap_or("4/4"));
            let mut parsed = Staff {
                layout,
                default_time,
                voices: Vec::new(),
            };
            if let Some(voices) = staff.child("voices") {
                for voice in voices.children_named("voice") {
                    parsed.voices.push(read_voice(voice));
                }
            }
            result.staves.push(parsed);
        }
    }
    // `initUnreadStaves` (`capxml.cpp:997-1014`) : une portée absente du
    // système hérite de l'indication de mesure de la première portée lue.
    if result.staves.is_empty() && !layouts.is_empty() {
        result.staves.push(Staff {
            layout: 0,
            default_time: parse_time("4/4"),
            voices: Vec::new(),
        });
    }
    let default_time = result
        .staves
        .first()
        .map(|staff| staff.default_time)
        .unwrap_or_else(|| parse_time("4/4"));
    for index in 0..layouts.len() {
        if !result.staves.iter().any(|staff| staff.layout == index) {
            result.staves.push(Staff {
                layout: index,
                default_time,
                voices: Vec::new(),
            });
        }
    }
    result.staves.sort_by_key(|staff| staff.layout);
    result
}

/// `<voice><noteObjects>` : la suite d'objets est parcourue dans l'ordre du
/// document, avec un curseur de temps propre à la voix.
fn read_voice(voice: &Element) -> Voice {
    let mut result = Voice::default();
    let Some(objects) = voice.child("noteObjects") else {
        return result;
    };
    for object in &objects.children {
        match object.name.as_str() {
            "clefSign" => result.push(Event::Clef(clef_name_to_type(
                object.attribute("clef").unwrap_or(""),
            ))),
            "keySign" => {
                let fifths = object
                    .attribute("fifths")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                result.push(Event::Key(fifths));
            }
            "timeSign" => {
                let (numerator, denominator, alla_breve) =
                    parse_time(object.attribute("time").unwrap_or("4/4"));
                result.push(Event::Time(numerator, denominator, alla_breve));
            }
            "barline" => {
                let kind = barline_type(object.attribute("type").unwrap_or("single"));
                result.push(Event::Bar(parse_barline(kind), result.tick));
            }
            "chord" => {
                let event = read_duration(object, true);
                result.events.push(Event::Dur(event.clone(), result.tick));
                result.tick += event.played;
            }
            "rest" => {
                let event = read_duration(object, false);
                result.events.push(Event::Dur(event.clone(), result.tick));
                result.tick += event.played;
            }
            _ => {}
        }
    }
    result
}

fn parse_barline(kind: &str) -> BarLineType {
    match kind {
        "double" => BarLineType::Double,
        "end" => BarLineType::End,
        "repEnd" => BarLineType::EndRepeat,
        "repBegin" => BarLineType::StartRepeat,
        "repEndBegin" => BarLineType::EndStartRepeat,
        "dashed" => BarLineType::Dashed,
        _ => BarLineType::Normal,
    }
}

/// `BasicDurationalObj::readCapx` (`capxml.cpp:139-183`) : `base` est une
/// fraction pour les notes et un entier pour les silences multi-mesures.
fn read_duration(object: &Element, is_chord: bool) -> DurEvent {
    let mut result = DurEvent {
        is_chord,
        duration: Duration::new(scoretk_core::model::DurationType::Quarter),
        played: Fraction::ZERO,
        grace: false,
        no_duration: false,
        post_grace: false,
        tremolo_bars: 0,
        invisible: false,
        full_measures: 0,
        heads: Vec::new(),
        verses: Vec::new(),
        articulation: 0,
        stem: None,
        tuplet: None,
        draw: Vec::new(),
        tuplet_id: None,
    };
    for child in &object.children {
        match child.name.as_str() {
            "duration" => {
                let base = child.attribute("base").unwrap_or("1/4");
                let dots = child
                    .attribute("dots")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                result.no_duration = child.attribute("noDuration") == Some("true");
                if let Some(kind) = base_to_duration(base) {
                    result.duration = Duration::with_dots(kind, dots);
                    result.played = result.duration.ticks();
                } else if let Ok(count) = base.parse::<u32>() {
                    result.full_measures = count;
                    result.played = Fraction::from_integer(i64::from(count));
                }
                if let Some(tuplet) = child.child("tuplet") {
                    let count = tuplet
                        .attribute("count")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0);
                    if count >= 2 {
                        result.tuplet = Some(crate::model::TupletSpec {
                            count,
                            tripartite: tuplet.attribute("tripartite") == Some("true"),
                            prolong: tuplet.attribute("prolong") == Some("true"),
                            bracket: None,
                        });
                    }
                    result.played =
                        tuplet_played(result.duration.ticks(), count, result.tuplet.unwrap());
                }
            }
            "display" => {
                result.invisible |= child.attribute("invisible") == Some("true");
                result.post_grace = child.attribute("postGrace") == Some("true");
                if result.post_grace && result.played.is_zero() {
                    result.grace = true;
                }
            }
            "stem" => {
                result.stem = Some(child.attribute("dir").unwrap_or("none").to_owned());
                result.tremolo_bars = child
                    .attribute("tremoloBars")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
            }
            "articulation" => {
                result.articulation = articulation_code(child.attribute("type").unwrap_or(""))
            }
            "lyric" => {
                for verse in child.children_named("verse") {
                    result.verses.push(crate::model::Verse {
                        index: verse
                            .attribute("i")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0),
                        text: verse.text_trimmed().to_owned(),
                        hyphen: verse.attribute("hyphen") == Some("true"),
                        label: verse.attribute("verseNumber").map(str::to_owned),
                    });
                }
            }
            "heads" => {
                for head in child.children_named("head") {
                    let mut note = Head {
                        pitch: head.attribute("pitch").unwrap_or("C5").to_owned(),
                        alter: 0,
                        alter_display: String::new(),
                        tie_begin: false,
                        cross_head: head.attribute("shape") == Some("none"),
                        silent: head.attribute("silent") == Some("true"),
                    };
                    if let Some(alter) = head.child("alter") {
                        note.alter = alter
                            .attribute("step")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0);
                        note.alter_display =
                            alter.attribute("display").unwrap_or("auto").to_owned();
                    }
                    for tie in head.children_named("tie") {
                        note.tie_begin |= tie.attribute("begin") == Some("true");
                    }
                    result.heads.push(note);
                }
            }
            "drawObjects" => {
                for draw_obj in child.children_named("drawObj") {
                    result.draw.push(read_draw_object(draw_obj));
                }
            }
            _ => {}
        }
    }
    // `ChordObj::readCapxNotes` (`capxml.cpp:530-547`) : le `<bracket>` qui
    // suit la première note donne le nombre de notes suivantes du n-olet.
    let bracket = result.draw.iter().find_map(|object| match object {
        DrawObject::TupletBracket { note_range } => Some(*note_range),
        _ => None,
    });
    if let (Some(spec), Some(note_range)) = (result.tuplet.as_mut(), bracket) {
        spec.bracket = Some(note_range);
    }

    // `noDuration` + visible = accord d'agrément ; invisible = placeholder.
    if result.no_duration {
        result.played = Fraction::ZERO;
    }
    if (result.no_duration || result.played.is_zero()) && is_chord && !result.invisible {
        result.grace = true;
    }
    if result.played.is_zero() && !is_chord && !result.invisible && result.full_measures == 0 {
        result.played = Fraction::new(1, 4);
    }
    result
}

/// `TupletFractionCap` (`capella.cpp:382-405`) : le dénominateur est la plus
/// grande puissance de deux (ou de trois fois une puissance de deux) strictement
/// inférieure à `count`, augmentée d'une octave si `prolong` est posé.
pub(crate) fn tuplet_ratio(count: u32, tripartite: bool, prolong: bool) -> Fraction {
    let denominator = tuplet_normal_denominator(count, tripartite);
    let denominator = if prolong {
        denominator * 2
    } else {
        denominator
    };
    Fraction::new(i64::from(count), i64::from(denominator))
}

fn tuplet_played(ticks: Fraction, count: u32, spec: crate::model::TupletSpec) -> Fraction {
    ticks / tuplet_ratio(count, spec.tripartite, spec.prolong)
}

/// `SimpleTextObj::readCapx` (`capxml.cpp:595-624`) : police, alignement
/// (`capxml.cpp:600-606`) et contenu d'un `<text>`.
fn read_text(element: &Element) -> TextData {
    let font = element.child("font");
    TextData {
        content: element.child_text("content").unwrap_or_default().to_owned(),
        face: font
            .and_then(|font| font.attribute("face"))
            .unwrap_or("")
            .to_owned(),
        height: font
            .and_then(|font| attribute_f64(font, "height"))
            .unwrap_or(11.0),
        italic: font.is_some_and(|font| attribute_bool(font, "italic")),
        bold: font
            .and_then(|font| font.attribute("weight"))
            .and_then(|weight| weight.parse::<i32>().ok())
            .is_some_and(|weight| weight >= 600),
        align: element.attribute("align").unwrap_or("left").to_owned(),
        x: attribute_f64(element, "x").unwrap_or(0.0),
        y: attribute_f64(element, "y").unwrap_or(0.0),
    }
}

/// `readCapxDrawObjectArray` (`capxml.cpp:729-818`). Le `<basic>` suit
/// l'objet auquel il s'applique et porte `noteRange` (nombre de notes
/// **suivantes** dans la portée).
fn read_draw_object(draw_obj: &Element) -> DrawObject {
    let mut note_range = 0;
    let mut result: Option<DrawObject> = None;
    for child in &draw_obj.children {
        match child.name.as_str() {
            "basic" => {
                note_range = child
                    .attribute("noteRange")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
            }
            "text" => result = Some(DrawObject::Text(read_text(child))),
            // `capxml.cpp:764-765` : richText est ignoré par le lecteur de
            // référence ; le schéma n'embarque pas son contenu (fichier RTF).
            "richText" => result = Some(DrawObject::RichText { note_range }),
            "slur" => result = Some(DrawObject::Slur { note_range }),
            "wedge" => {
                result = Some(DrawObject::Wedge {
                    decrescendo: child.attribute("decrescendo") == Some("true"),
                    note_range,
                });
            }
            "volta" => {
                result = Some(DrawObject::Volta {
                    first: child
                        .attribute("firstNumber")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0),
                    last: child
                        .attribute("lastNumber")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0),
                    note_range,
                });
            }
            "trill" => {
                result = Some(DrawObject::Trill {
                    trill_sign: child.attribute("tr") != Some("false"),
                    note_range,
                });
            }
            // `OctaveClef` du schéma : ligne d'octave (8va/8vb/15ma/15mb).
            "octaveClef" => {
                result = Some(DrawObject::OctaveClef {
                    octave: child
                        .attribute("octave")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(1),
                    note_range,
                })
            }
            "bracket" => result = Some(DrawObject::TupletBracket { note_range }),
            other => result = Some(DrawObject::Skipped(other.to_owned())),
        }
    }
    match result {
        Some(DrawObject::Slur { .. }) => DrawObject::Slur { note_range },
        Some(DrawObject::RichText { .. }) => DrawObject::RichText { note_range },
        Some(DrawObject::OctaveClef { octave, .. }) => {
            DrawObject::OctaveClef { octave, note_range }
        }
        Some(DrawObject::Wedge { decrescendo, .. }) => DrawObject::Wedge {
            decrescendo,
            note_range,
        },
        Some(DrawObject::Volta { first, last, .. }) => DrawObject::Volta {
            first,
            last,
            note_range,
        },
        Some(DrawObject::Trill { trill_sign, .. }) => DrawObject::Trill {
            trill_sign,
            note_range,
        },
        // Le `<basic>` suit toujours l'objet : sa portée doit être relue ici,
        // y compris pour le `<bracket>` d'un n-olet.
        Some(DrawObject::TupletBracket { .. }) => DrawObject::TupletBracket { note_range },
        Some(other) => other,
        None => DrawObject::Skipped("vide".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::DurationType;

    #[test]
    fn tuplet_ratio_matches_capella() {
        assert_eq!(tuplet_ratio(3, false, false), Fraction::new(3, 2));
        assert_eq!(tuplet_ratio(5, false, false), Fraction::new(5, 4));
        assert_eq!(tuplet_ratio(11, true, false), Fraction::new(11, 6));
        assert_eq!(tuplet_ratio(11, false, true), Fraction::new(11, 16));
        assert_eq!(tuplet_ratio(3, true, false), Fraction::new(3, 3));
    }

    #[test]
    fn full_measure_rest_base_is_an_integer() {
        let object = scoretk_xml_common::parse(br#"<rest><duration base="3"/></rest>"#).unwrap();
        let rest = read_duration(&object, false);
        assert_eq!(rest.full_measures, 3);
        assert_eq!(rest.played, Fraction::from_integer(3));
        assert_eq!(rest.duration.kind, DurationType::Quarter);
    }
}
