// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original. La correspondance EnigmaXML → modèle suit les
// tables publiées par musxdom (MIT, Copyright (C) Robert Patterson,
// <https://rpatters1.github.io/musxdom>) et la conversion de denigma (MIT,
// Copyright (C) 2024 Robert Patterson), réécrites en Rust en 2026.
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

//! Lecture EnigmaXML vers le modèle pivot.
//!
//! Les nœuds `others/partDef`, `others/measSpec`, `details/gfhold`,
//! `others/frameSpec` et `entries/entry` portent la structure musicale. Les
//! clefs sont indexées par `clefID` dans `options/clefOptions`, les paroles
//! par `details/lyrDataVerse` et `texts/verse`.

use std::collections::{BTreeMap, BTreeSet};

use scoretk_core::model::{
    Accidental, AccidentalType, Annotation, BarLineType, ChordRest, ChordRestKind, Clef, ClefType,
    Duration, Dynamic, Fraction, Instrument, Key, KeySig, Lyrics, LyricsSyllabic, Measure, Note,
    NoteId, Part, PartId, Score, Segment, SegmentItem, SegmentType, SpannerAnchor, Staff, StaffId,
    StaffText, TimeSig, Track, Tuplet, TupletId,
};
use scoretk_xml_common::Element;

use crate::container::read_enigma_xml;
use crate::document::Document;
use crate::tables::{
    accidental_from_finale, barline_from_finale, duration_from_edu, fraction_from_edu,
    pitch_from_finale, plain_text, time_signature, EDU_PER_QUARTER,
};
use crate::{Error, Result};

/// Lit un `.musx` en mémoire et construit une partition.
pub fn read_musx(bytes: &[u8]) -> Result<Score> {
    let xml = read_enigma_xml(bytes)?;
    let document = Document::parse(&xml)?;
    build_score(&document)
}

/// Construit la partition à partir du document indexé.
pub(crate) fn build_score(document: &Document) -> Result<Score> {
    let mut score = Score::new();
    read_metadata(document, &mut score);

    let staff_specs = document.index_by("others", "staffSpec", "cmper");
    let clef_defs = clef_definitions(document);
    let articulation_defs = document.index_by("others", "articDef", "cmper");
    let parts = read_parts(document, &staff_specs, &mut score);
    if parts.is_empty() || score.staves.is_empty() {
        return Err(Error::InvalidDocument("aucune partie ou portée".to_owned()));
    }
    let measure_specs = document.index_by("others", "measSpec", "cmper");
    let mut measure_numbers: Vec<i64> = measure_specs.keys().copied().collect();
    measure_numbers.extend(
        document
            .elements("details", "gfhold")
            .iter()
            .filter_map(|element| {
                // 32767 est la portée virtuelle des vues de partie, pas une mesure.
                let staff = element
                    .attribute("cmper1")
                    .and_then(|value| value.parse::<i64>().ok())?;
                if staff >= 32767 {
                    return None;
                }
                element
                    .attribute("cmper2")
                    .and_then(|value| value.parse::<i64>().ok())
            }),
    );
    let measure_count = measure_numbers.into_iter().max().unwrap_or(0);
    if measure_count < 1 {
        return Err(Error::InvalidDocument("aucune mesure".to_owned()));
    }

    let measure_ticks = measure_layout(&measure_specs, measure_count);
    for number in 1..=measure_count {
        let spec = measure_specs.get(&number).copied();
        let start = measure_ticks[number as usize - 1];
        let len = measure_ticks[number as usize] - start;
        let mut measure = Measure::new(number as usize - 1, start, len);
        if let Some(spec) = spec {
            measure.time_sig_numerator = spec
                .child("timeSig")
                .and_then(|time| time.child_int("beats"))
                .or_else(|| spec.child_int("beats"))
                .unwrap_or(measure.time_sig_numerator);
            measure.end_bar_line =
                barline_from_finale(spec.child_text("barline").unwrap_or("normal"), false);
            measure.start_bar_line =
                barline_from_finale(spec.child_text("leftBarline").unwrap_or("default"), true);
            if let Some(count) = spec.child_int("endRepeat") {
                measure.repeat_count = count.clamp(0, 255) as u8;
            }
            if spec.has_child("finalBarline") || spec.child_text("barline") == Some("final") {
                measure.end_bar_line = BarLineType::End;
            }
        }
        score.add_measure(measure);
    }

    let staff_keys = crate::staff_attributes::staff_keys(
        document,
        &measure_specs,
        &staff_specs,
        &parts,
        measure_count,
    );
    project_signatures(
        &measure_specs,
        measure_count,
        &measure_ticks,
        &parts,
        &staff_keys,
        &mut score,
    );
    project_clefs(
        document,
        &parts,
        &clef_defs,
        measure_count,
        &measure_ticks,
        &mut score,
    );

    let mut entries = read_entries(document, &parts, measure_count);
    let has_v2 = entries.iter().any(|entry| entry.element.has_child("v2"));
    assign_voices(&mut entries, has_v2);
    let tuplets = collect_tuplets(document, &entries, &parts, &measure_ticks, &mut score);
    let lyrics = read_lyrics(document);
    let mut ties: Vec<(Track, u8, NoteId, bool, bool)> = Vec::new();

    for located in &entries {
        let Some(finale_staff) = parts.get(&located.staff) else {
            continue;
        };
        let measure_index = located.measure as usize - 1;
        let tick = measure_ticks[measure_index] + located.position;
        let track = Track::new(*finale_staff, located.voice);
        let duration = duration_from_edu(located.duration).unwrap_or(Duration::whole());
        let mut chord_rest = if located.is_note() {
            ChordRest::chord(duration)
        } else {
            ChordRest::rest(duration)
        };
        chord_rest.ticks = Some(fraction_from_edu(located.duration));
        if let ChordRestKind::Chord(ref mut chord) = chord_rest.kind {
            chord.articulations = crate::articulations::read_articulations(
                document,
                located.entnum,
                &articulation_defs,
            );
        }
        if let Some(tuplet) = tuplets.get(&(located.staff, located.layer, located.entnum)) {
            chord_rest.tuplet = Some(*tuplet);
        }

        if let Some(assignments) = lyrics.get(&located.entnum) {
            let fifths = staff_keys
                .get(&(located.staff, located.measure))
                .copied()
                .unwrap_or(0);
            for assignment in assignments {
                let Some(syllables) = read_syllables(document, assignment.lyric_number) else {
                    continue;
                };
                if assignment.syllable < 1 || assignment.syllable as usize > syllables.len() {
                    continue;
                }
                let (text, hyphen_before, hyphen_after) =
                    &syllables[assignment.syllable as usize - 1];
                let syllabic = match (*hyphen_before, *hyphen_after) {
                    (true, true) => LyricsSyllabic::Middle,
                    (true, false) => LyricsSyllabic::End,
                    (false, true) => LyricsSyllabic::Begin,
                    (false, false) => LyricsSyllabic::Single,
                };
                let verse = (assignment.lyric_number - 1).max(0) as usize;
                chord_rest
                    .lyrics
                    .push(Lyrics::new(verse, syllabic, text.clone()));
            }
            if let ChordRestKind::Chord(ref mut chord) = chord_rest.kind {
                for source in &located.notes {
                    let Some((pitch, tpc, _, alteration)) =
                        pitch_from_finale(source.harm_lev, source.harm_alt, fifths)
                    else {
                        continue;
                    };
                    let mut note = Note::new(pitch, tpc);
                    if let Some(kind) =
                        accidental_from_finale(source.harm_alt, source.show_accidental)
                    {
                        let mut accidental = Accidental::new(kind);
                        accidental.parentheses = source.parentheses;
                        note.accidental = Some(accidental);
                    } else if source.show_accidental && alteration == 0 {
                        note.accidental = Some(Accidental::new(AccidentalType::Natural));
                    }
                    note.playback.play = !source.no_playback;
                    note.small = source.small;
                    let id = score.add_note(note);
                    chord.notes.push(id);
                    ties.push((track, pitch, id, source.tie_start, source.tie_end));
                }
            }
        } else if let ChordRestKind::Chord(ref mut chord) = chord_rest.kind {
            let fifths = staff_keys
                .get(&(located.staff, located.measure))
                .copied()
                .unwrap_or(0);
            for source in &located.notes {
                let Some((pitch, tpc, _, alteration)) =
                    pitch_from_finale(source.harm_lev, source.harm_alt, fifths)
                else {
                    continue;
                };
                let mut note = Note::new(pitch, tpc);
                if let Some(kind) = accidental_from_finale(source.harm_alt, source.show_accidental)
                {
                    let mut accidental = Accidental::new(kind);
                    accidental.parentheses = source.parentheses;
                    note.accidental = Some(accidental);
                } else if source.show_accidental && alteration == 0 {
                    note.accidental = Some(Accidental::new(AccidentalType::Natural));
                }
                note.playback.play = !source.no_playback;
                note.small = source.small;
                let id = score.add_note(note);
                chord.notes.push(id);
                ties.push((track, pitch, id, source.tie_start, source.tie_end));
            }
        }

        add_chord_rest(&mut score, measure_index, tick, track, chord_rest);
    }

    // Une mesure sans entrée Finale sur une portée est une mesure vide : comme
    // musx2mxl (`add_rest_to_empty_measure`) et MuseScore, on la représente par
    // un silence de mesure entier plutôt que par rien.
    let populated: BTreeSet<(i64, i64)> = entries
        .iter()
        .map(|entry| (entry.staff, entry.measure))
        .collect();
    for (&finale_staff, &staff_id) in &parts {
        for measure in 1..=measure_count {
            if populated.contains(&(finale_staff, measure)) {
                continue;
            }
            let tick = measure_ticks[measure as usize - 1];
            let track = Track::new(staff_id, 0);
            add_to_measure(
                &mut score,
                measure as usize - 1,
                SegmentType::ChordRest,
                tick,
                |segment| {
                    segment.set_element(
                        track,
                        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
                    );
                },
            );
        }
    }

    let mut anchors = BTreeMap::new();
    for located in &entries {
        let Some(finale_staff) = parts.get(&located.staff) else {
            continue;
        };
        let measure_index = located.measure as usize - 1;
        let anchor = SpannerAnchor::new(
            measure_ticks[measure_index] + located.position,
            Track::new(*finale_staff, located.voice),
        );
        anchors.entry(located.entnum).or_insert(anchor);
    }
    // Toutes les extrémités déjà portées par un accord ou un silence servent
    // d'ancre aux liaisons attachées au temps (denigma `createFloatingSpanAnchor`).
    let mut tick_anchors: BTreeMap<(StaffId, Fraction), SpannerAnchor> = BTreeMap::new();
    for measure in &score.measures {
        for segment in &measure.segments {
            for (index, item) in segment.elements().iter().enumerate() {
                if !matches!(item, Some(SegmentItem::ChordRest(_))) {
                    continue;
                }
                let track = Track::from_raw(index as u32);
                tick_anchors
                    .entry((track.staff(), segment.tick))
                    .or_insert(SpannerAnchor::new(segment.tick, track));
            }
        }
    }
    let context = crate::slurs::SlurContext {
        parts: &parts,
        measure_ticks: &measure_ticks,
        tick_anchors: &tick_anchors,
    };
    crate::slurs::read_slurs(document, &anchors, &context, &mut score);

    link_ties(&mut score, &ties);
    read_expressions(document, &parts, &measure_ticks, &mut score);
    Ok(score)
}

/// Métadonnées `texts/fileInfo`.
fn read_metadata(document: &Document, score: &mut Score) {
    score.metadata.work_title = document.file_info("title").unwrap_or_default().to_owned();
    score.metadata.movement_title = document
        .file_info("subtitle")
        .unwrap_or_default()
        .to_owned();
    score.metadata.composer = document
        .file_info("composer")
        .unwrap_or_default()
        .to_owned();
    score.metadata.lyricist = document
        .file_info("lyricist")
        .unwrap_or_default()
        .to_owned();
    score.metadata.arranger = document
        .file_info("arranger")
        .unwrap_or_default()
        .to_owned();
    score.metadata.copyright = document
        .file_info("copyright")
        .unwrap_or_default()
        .to_owned();
}

/// Définitions de clefs (`options/clefOptions`), indexées par `index`.
fn clef_definitions(document: &Document) -> BTreeMap<i64, ClefType> {
    let mut result = BTreeMap::new();
    let Some(options) = document.section("options") else {
        return result;
    };
    let Some(clef_options) = options.child("clefOptions") else {
        return result;
    };
    for def in clef_options.children_named("clefDef") {
        let Some(index) = def.attribute("index").and_then(|value| value.parse().ok()) else {
            continue;
        };
        if let Some(clef) = crate::staff_attributes::clef_from_definition(def) {
            result.insert(index, clef);
        }
    }
    result
}

/// Vrai si une portée subordonnée doit partager la partie de la portée du
/// haut d'une accolade. musxdom `dom/Document.cpp:411-425` exige le même
/// instrument (`Staff.h:192`, `Instrument.h:87`) **et** un nom masqué ou
/// vide (`Staff.h:206,298`) : deux violons nommés restent deux parties,
/// même sous la même accolade.
fn subordinate_can_join(document: &Document, leader: &Element, other: &Element) -> bool {
    let same_instrument = match (leader.child_text("instUuid"), other.child_text("instUuid")) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let unnamed = other
        .child_int("fullName")
        .and_then(|id| staff_name(document, id))
        .is_none_or(|name| name.trim().is_empty());
    same_instrument && (unnamed || other.children_named("hideStfNameInScore").next().is_some())
}

/// Nom d'une portée : `fullName`/`abbrvName` est un ID de `others/textBlock`,
/// dont `textID` indexe `texts/blockText` (musxdom `Staff.cpp:284-292`).
fn staff_name(document: &Document, id: i64) -> Option<String> {
    document
        .elements("others", "textBlock")
        .into_iter()
        .find(|block| block.attribute("cmper") == Some(id.to_string().as_str()))
        .and_then(|block| block.child_int("textID"))
        .and_then(|number| document.block_text(number))
        .map(plain_text)
        // Les fixtures synthétiques indexent directement `blockText`.
        .or_else(|| document.block_text(id).map(str::to_owned))
}

/// Regroupement des portées par accolade de piano (`details/staffGroup` dont
/// le `bracket/id` vaut `BracketStyle::PianoBrace`), sous les conditions de
/// musxdom (`dom/Details.h:732-743`, `dom/Document.cpp:403-433`).
fn piano_brace_leaders(
    document: &Document,
    staff_specs: &BTreeMap<i64, &Element>,
) -> BTreeMap<i64, i64> {
    let mut leaders = BTreeMap::new();
    for group in document.elements("details", "staffGroup") {
        let (Some(start), Some(end)) = (group.child_int("startInst"), group.child_int("endInst"))
        else {
            continue;
        };
        if start >= end {
            continue;
        }
        let is_piano_brace = group
            .child("bracket")
            .and_then(|bracket| bracket.child_int("id"))
            == Some(3);
        if !is_piano_brace {
            continue;
        }
        let Some(leader) = staff_specs.get(&start) else {
            continue;
        };
        for staff in start + 1..=end {
            let Some(other) = staff_specs.get(&staff) else {
                continue;
            };
            if subordinate_can_join(document, leader, other) {
                leaders.entry(staff).or_insert(start);
            }
        }
    }
    leaders
}

/// Parties Finale : une partie par instrument, les portées d'une accolade de
/// piano partageant la leur (`others/staffSpec`, `details/staffGroup`).
fn read_parts(
    document: &Document,
    staff_specs: &BTreeMap<i64, &Element>,
    score: &mut Score,
) -> BTreeMap<i64, StaffId> {
    let mut result = BTreeMap::new();
    let leaders = piano_brace_leaders(document, staff_specs);
    let mut parts: BTreeMap<i64, PartId> = BTreeMap::new();
    for &finale_staff in staff_specs.keys() {
        // `cmper=32767` décrit les vues de partie, qui dupliquent les portées.
        if finale_staff >= 32767 {
            continue;
        }
        let key = leaders.get(&finale_staff).copied().unwrap_or(finale_staff);
        let part_id = if let Some(&part_id) = parts.get(&key) {
            part_id
        } else {
            let spec = staff_specs
                .get(&key)
                .or_else(|| staff_specs.get(&finale_staff));
            let full_name = spec
                .and_then(|spec| spec.child_int("fullName"))
                .and_then(|id| staff_name(document, id))
                .unwrap_or_default();
            let short_name = spec
                .and_then(|spec| spec.child_int("abbrvName"))
                .and_then(|id| staff_name(document, id))
                .unwrap_or_default();
            let mut part = Part::new(full_name, short_name);
            part.name = format!("P{key}");
            part.instrument = Instrument::new(
                format!("P{key}"),
                part.long_name.clone(),
                part.short_name.clone(),
            );
            score.add_part(part)
        };
        parts.insert(key, part_id);
        let mut staff = Staff::new(part_id);
        if let Some(spec) = staff_specs.get(&finale_staff) {
            staff.lines = spec.child_int("staffLines").unwrap_or(5).clamp(1, 32) as u8;
        }
        let staff_id = score.add_staff_with(part_id, staff);
        result.insert(finale_staff, staff_id);
    }
    result
}

/// Longueurs cumulées des mesures, en ticks de ronde.
fn measure_layout(specs: &BTreeMap<i64, &Element>, count: i64) -> Vec<Fraction> {
    let mut ticks = vec![Fraction::ZERO; count as usize + 1];
    // `divbeat` est le nombre d'EDU par pulsation : une mesure 4/4 dure
    // 4 × 1024 EDU, soit un tick de ronde. La formule précédente divisait
    // par le dénominateur de la signature (4) et donnait une mesure d'un
    // quart de temps : les entrées débordaient et le même accord était
    // réécrit dans plusieurs mesures, dupliquant ses liaisons.
    let mut edu_per_measure = 4 * EDU_PER_QUARTER;
    for number in 1..=count {
        if let Some(spec) = specs.get(&number) {
            let beats = spec
                .child("timeSig")
                .and_then(|sig| sig.child_int("beats"))
                .or_else(|| spec.child_int("beats"));
            let divbeat = spec
                .child("timeSig")
                .and_then(|sig| sig.child_int("divbeat"))
                .or_else(|| spec.child_int("divbeat"));
            if let (Some(beats), Some(divbeat)) = (beats, divbeat) {
                if beats > 0 && divbeat > 0 && time_signature(beats, divbeat).is_some() {
                    edu_per_measure = beats * divbeat;
                }
            }
        }
        ticks[number as usize] = ticks[number as usize - 1] + fraction_from_edu(edu_per_measure);
    }
    ticks
}

/// Projette armures et indications de mesure sur toutes les portées.
fn project_signatures(
    specs: &BTreeMap<i64, &Element>,
    count: i64,
    ticks: &[Fraction],
    parts: &BTreeMap<i64, StaffId>,
    keys: &BTreeMap<(i64, i64), i8>,
    score: &mut Score,
) {
    for number in 1..=count {
        let Some(spec) = specs.get(&number) else {
            continue;
        };
        let time = spec
            .child("timeSig")
            .and_then(|sig| Some((sig.child_int("beats")?, sig.child_int("divbeat")?)))
            .or_else(|| Some((spec.child_int("beats")?, spec.child_int("divbeat")?)))
            .and_then(|(beats, divbeat)| time_signature(beats, divbeat));
        for (&finale_staff, &staff_id) in parts {
            let track = Track::new(staff_id, 0);
            if let Some(&key) = keys.get(&(finale_staff, number)) {
                let signature = KeySig::new(Key::new(key));
                add_to_measure(
                    score,
                    number as usize - 1,
                    SegmentType::KeySig,
                    ticks[number as usize - 1],
                    |segment| {
                        segment.set_element(track, SegmentItem::KeySig(signature));
                    },
                );
            }
            if let Some((numerator, denominator)) = time {
                let signature = TimeSig::new(numerator, denominator);
                add_to_measure(
                    score,
                    number as usize - 1,
                    SegmentType::TimeSig,
                    ticks[number as usize - 1],
                    |segment| {
                        segment.set_element(track, SegmentItem::TimeSig(signature));
                    },
                );
            }
        }
    }
}

/// Projette les clefs de `details/gfhold` sur les portées.
fn project_clefs(
    document: &Document,
    parts: &BTreeMap<i64, StaffId>,
    definitions: &BTreeMap<i64, ClefType>,
    count: i64,
    ticks: &[Fraction],
    score: &mut Score,
) {
    let mut previous: BTreeMap<i64, ClefType> = BTreeMap::new();
    for holder in document.elements("details", "gfhold") {
        let Some(finale_staff) = holder
            .attribute("cmper1")
            .and_then(|v| v.parse::<i64>().ok())
        else {
            continue;
        };
        let Some(measure) = holder
            .attribute("cmper2")
            .and_then(|v| v.parse::<i64>().ok())
        else {
            continue;
        };
        let Some(staff_id) = parts.get(&finale_staff) else {
            continue;
        };
        if measure < 1 || measure > count {
            continue;
        }
        let clef_id = holder.child_int("clefID").unwrap_or(0);
        let clef_type = definitions.get(&clef_id).copied().unwrap_or(ClefType::G);
        if previous.get(&finale_staff) == Some(&clef_type) {
            continue;
        }
        previous.insert(finale_staff, clef_type);
        let clef = Clef::new(clef_type);
        score.staff_mut(*staff_id).default_clef = clef;
        let track = Track::new(*staff_id, 0);
        add_to_measure(
            score,
            measure as usize - 1,
            SegmentType::HeaderClef,
            ticks[measure as usize - 1],
            |segment| {
                segment.set_element(track, SegmentItem::Clef(clef));
            },
        );
    }
}

/// Un événement Finale localisé dans une mesure, une layer et une voix.
#[derive(Clone, Debug)]
struct LocatedEntry<'a> {
    element: &'a Element,
    entnum: i64,
    staff: i64,
    measure: i64,
    layer: usize,
    position: Fraction,
    duration: i64,
    notes: Vec<SourceNote>,
    /// Voix du pivot, attribuée par [`assign_voices`].
    voice: u8,
}

impl LocatedEntry<'_> {
    fn is_note(&self) -> bool {
        self.element.has_child("isNote")
    }
}

/// Paramètres d'une note Finale (nœud `entries/entry/note`).
#[derive(Clone, Copy, Debug, Default)]
struct SourceNote {
    harm_lev: i64,
    harm_alt: i64,
    show_accidental: bool,
    parentheses: bool,
    tie_start: bool,
    tie_end: bool,
    no_playback: bool,
    small: bool,
}

/// Parcourt les `gfhold` et les `frameSpec` pour localiser chaque entrée.
fn read_entries<'a>(
    document: &'a Document,
    parts: &BTreeMap<i64, StaffId>,
    measure_count: i64,
) -> Vec<LocatedEntry<'a>> {
    let entries = document.index_by("entries", "entry", "entnum");
    let mut frames: BTreeMap<i64, &Element> = BTreeMap::new();
    for frame in document.elements("others", "frameSpec") {
        if let Some(cmper) = frame
            .attribute("cmper")
            .and_then(|value| value.parse().ok())
        {
            frames.entry(cmper).or_insert(frame);
        }
    }
    let mut result = Vec::new();
    for holder in document.elements("details", "gfhold") {
        let Some(finale_staff) = holder
            .attribute("cmper1")
            .and_then(|v| v.parse::<i64>().ok())
        else {
            continue;
        };
        let Some(measure) = holder
            .attribute("cmper2")
            .and_then(|v| v.parse::<i64>().ok())
        else {
            continue;
        };
        if !parts.contains_key(&finale_staff) || measure < 1 || measure > measure_count {
            continue;
        }
        // `layer` est le numéro réel de la couche Finale (0-based), pas le
        // rang parmi les frames présentes : une portée n'ayant que les
        // couches 1, 3 et 4 doit garder les voix 0/1, 4/5 et 6/7 de denigma.
        for (layer, frame_id) in (1..=4).filter_map(|index| {
            holder
                .child_int(&format!("frame{index}"))
                .map(|id| (index - 1, id))
        }) {
            let Some(frame) = frames.get(&frame_id) else {
                continue;
            };
            let start = frame.child_int("startEntry").unwrap_or(0);
            let end = frame.child_int("endEntry").unwrap_or(0);
            let mut current = start;
            let mut position = Fraction::ZERO;
            let mut seen = BTreeSet::new();
            while current > 0 && !seen.contains(&current) {
                seen.insert(current);
                let Some(entry) = entries.get(&current).copied() else {
                    break;
                };
                let duration = entry.child_int("dura").unwrap_or(0);
                let next = entry
                    .attribute("next")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                if duration > 0 {
                    let notes = entry
                        .children_named("note")
                        .map(|note| SourceNote {
                            harm_lev: note.child_int("harmLev").unwrap_or(0),
                            harm_alt: note.child_int("harmAlt").unwrap_or(0),
                            show_accidental: note.has_child("showAcci"),
                            parentheses: note.has_child("parenAcci"),
                            tie_start: note.has_child("tieStart"),
                            tie_end: note.has_child("tieEnd"),
                            no_playback: note.has_child("noPlayback"),
                            small: note.has_child("small"),
                        })
                        .collect();
                    result.push(LocatedEntry {
                        element: entry,
                        entnum: current,
                        staff: finale_staff,
                        measure,
                        layer,
                        position,
                        duration,
                        notes,
                        voice: 0,
                    });
                    position += fraction_from_edu(duration);
                }
                if current == end {
                    break;
                }
                current = next;
            }
        }
    }
    result.sort_by_key(|entry| (entry.staff, entry.measure, entry.layer, entry.position));
    result
}

/// Attribution des voix, tick par tick.
///
/// denigma numérote huit flux par portée (`musicXmlVoiceNumber`,
/// `src/formats/musicxml/musicxml.h:84-90`) ; le pivot n'en a que quatre.
/// Quand la voix d'un flux est libre, elle lui est réservée ; sinon une autre
/// voix libre est choisie ; quand les quatre voix sont prises, deux flux
/// partagent la même voix et [`add_chord_rest`] fusionne leurs notes dans un
/// accord (aucune note perdue).
fn assign_voices(entries: &mut [LocatedEntry<'_>], has_v2: bool) {
    // (voix du pivot, couche Finale, flux V2) par `(portée, mesure, tick)`.
    type OccupiedStream = (u8, usize, bool);
    let mut occupied: BTreeMap<(i64, i64, Fraction), Vec<OccupiedStream>> = BTreeMap::new();
    for entry in entries.iter_mut() {
        let stream = (entry.layer, entry.element.has_child("v2"));
        let preferred = crate::voices::finale_voice(entry.layer, stream.1, has_v2);
        let slot = occupied
            .entry((entry.staff, entry.measure, entry.position))
            .or_default();
        if let Some((voice, _, _)) = slot
            .iter()
            .find(|(_, layer, v2)| *layer == stream.0 && *v2 == stream.1)
        {
            entry.voice = *voice;
            continue;
        }
        let taken = slot.iter().map(|(voice, _, _)| *voice).collect();
        let voice = crate::voices::allocate_voice(preferred, &taken);
        slot.push((voice, stream.0, stream.1));
        entry.voice = voice;
    }
}

/// Ajoute un accord ou un silence, en fusionnant les notes d'un flux
/// surnuméraire dans l'accord déjà présent sur la même piste.
fn add_chord_rest(
    score: &mut Score,
    measure_index: usize,
    tick: Fraction,
    track: Track,
    chord_rest: ChordRest,
) {
    add_to_measure(
        score,
        measure_index,
        SegmentType::ChordRest,
        tick,
        |segment| match segment.element_mut(track) {
            Some(SegmentItem::ChordRest(existing)) => {
                if let (ChordRestKind::Chord(existing), ChordRestKind::Chord(incoming)) =
                    (&mut existing.kind, &chord_rest.kind)
                {
                    existing.notes.extend(incoming.notes.iter().copied());
                    existing
                        .articulations
                        .extend(incoming.articulations.iter().cloned());
                } else if matches!(existing.kind, ChordRestKind::Rest(_))
                    && matches!(chord_rest.kind, ChordRestKind::Chord(_))
                {
                    existing.kind = chord_rest.kind.clone();
                }
                existing.lyrics.extend(chord_rest.lyrics.iter().cloned());
                if let (Some(current), Some(incoming)) = (existing.ticks, chord_rest.ticks) {
                    if incoming > current {
                        existing.ticks = Some(incoming);
                    }
                }
            }
            _ => {
                segment.set_element(track, SegmentItem::ChordRest(chord_rest));
            }
        },
    );
}

/// N-olets : `details/tupletDef` attachés aux entrées `tupletStart`.
///
/// Renvoie la table `(portée, layer, entrée) → identifiant` en allouant les
/// n-olets dans l'arène de la partition.
fn collect_tuplets(
    document: &Document,
    entries: &[LocatedEntry<'_>],
    parts: &BTreeMap<i64, StaffId>,
    ticks: &[Fraction],
    score: &mut Score,
) -> BTreeMap<(i64, usize, i64), TupletId> {
    let mut result = BTreeMap::new();
    let defs = document.index_by_pair("details", "tupletDef", "entnum", "inci");
    for ((entnum, inci), instances) in defs {
        if inci != 0 {
            continue;
        }
        let Some(definition) = instances.first() else {
            continue;
        };
        let (Some(symbolic_num), Some(symbolic_dur)) = (
            definition.child_int("symbolicNum"),
            definition.child_int("symbolicDur"),
        ) else {
            continue;
        };
        if symbolic_num <= 0 || symbolic_dur <= 0 {
            continue;
        }
        let ref_num = definition.child_int("refNum").unwrap_or(symbolic_num);
        let ref_dur = definition.child_int("refDur").unwrap_or(symbolic_dur);
        let Some(start) = entries.iter().find(|entry| entry.entnum == entnum) else {
            continue;
        };
        let ratio = Fraction::new(symbolic_num * ref_dur, ref_num * symbolic_dur);
        let base_len = fraction_from_edu(symbolic_dur);
        let total = fraction_from_edu(symbolic_num * symbolic_dur);
        let tick = ticks[start.measure as usize - 1] + start.position;
        let tuplet = Tuplet::new(ratio, base_len, tick, total);
        let id = score.add_tuplet(tuplet);
        let mut consumed = 0i64;
        for entry in entries.iter().filter(|entry| {
            entry.staff == start.staff && entry.layer == start.layer && entry.entnum >= entnum
        }) {
            consumed += entry.duration;
            result.insert((entry.staff, entry.layer, entry.entnum), id);
            if consumed >= symbolic_num * symbolic_dur {
                break;
            }
        }
    }
    let _ = parts;
    result
}

/// Paroles : `details/lyrDataVerse` indexées par numéro d'entrée.
#[derive(Clone, Copy, Debug)]
struct LyricAssignment {
    lyric_number: i64,
    syllable: i64,
}

fn read_lyrics(document: &Document) -> BTreeMap<i64, Vec<LyricAssignment>> {
    let mut result: BTreeMap<i64, Vec<LyricAssignment>> = BTreeMap::new();
    for tag in ["lyrDataVerse", "lyrDataChorus", "lyrDataSection"] {
        for element in document.elements("details", tag) {
            if element.attribute("shared") == Some("true") {
                continue;
            }
            let Some(entnum) = element.attribute("entnum").and_then(|v| v.parse().ok()) else {
                continue;
            };
            let lyric_number = element.child_int("lyricNumber").unwrap_or(1);
            let syllable = element.child_int("syll").unwrap_or(0);
            result.entry(entnum).or_default().push(LyricAssignment {
                lyric_number,
                syllable,
            });
        }
    }
    for assignments in result.values_mut() {
        assignments.sort_by_key(|assignment| assignment.lyric_number);
        assignments.dedup_by_key(|assignment| assignment.lyric_number);
    }
    result
}

/// Découpe un texte de paroles en syllabes `(texte, tiret avant, tiret après)`.
fn read_syllables(document: &Document, lyric_number: i64) -> Option<Vec<(String, bool, bool)>> {
    let raw = document
        .elements("texts", "verse")
        .into_iter()
        .find(|element| element.attribute("number") == Some(lyric_number.to_string().as_str()))?;
    let text = plain_text(&raw.text);
    let mut result = Vec::new();
    let mut current = String::new();
    let mut separator_hyphen = false;
    let mut hyphen_before = false;
    for character in text.chars() {
        let separator = character == '-'
            || character == '_'
            || character == '\u{a0}'
            || character.is_whitespace()
            || character == '\u{1}'
            || character == '\u{6}';
        if separator {
            if character == '-' && !current.is_empty() {
                separator_hyphen = true;
            }
            if !current.is_empty() {
                result.push((
                    std::mem::take(&mut current),
                    hyphen_before,
                    separator_hyphen,
                ));
                hyphen_before = separator_hyphen;
                separator_hyphen = false;
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        result.push((current, hyphen_before, false));
    }
    Some(result)
}

/// Relie les liaisons de prolongation dans l'ordre de lecture.
fn link_ties(score: &mut Score, records: &[(Track, u8, NoteId, bool, bool)]) {
    for index in 0..records.len() {
        if !records[index].3 {
            continue;
        }
        let (track, pitch, id, _, _) = records[index];
        for candidate in records.iter().skip(index + 1) {
            if candidate.0 == track && candidate.1 == pitch && candidate.4 {
                score.note_mut(id).tie_forward = Some(candidate.2);
                score.note_mut(candidate.2).tie_back = Some(id);
                break;
            }
        }
    }
}

/// Nuances et textes : `others/measExprAssign` → `textExprDef` → `texts/expression`.
fn read_expressions(
    document: &Document,
    parts: &BTreeMap<i64, StaffId>,
    ticks: &[Fraction],
    score: &mut Score,
) {
    let definitions = document.index_by("others", "textExprDef", "cmper");
    let expressions = document.index_by("texts", "expression", "number");
    for element in document.elements("others", "measExprAssign") {
        let Some(measure) = element
            .attribute("cmper")
            .and_then(|v| v.parse::<i64>().ok())
        else {
            continue;
        };
        if measure < 1 || measure as usize >= ticks.len() {
            continue;
        }
        let Some(definition_id) = element.child_int("textExprID") else {
            continue;
        };
        let Some(definition) = definitions.get(&definition_id) else {
            continue;
        };
        let Some(text_id) = definition.child_int("textIDKey") else {
            continue;
        };
        let Some(expression) = expressions.get(&text_id) else {
            continue;
        };
        let text = plain_text(&expression.text);
        if text.is_empty() {
            continue;
        }
        let velocity = definition
            .child_int("value")
            .and_then(|value| u8::try_from(value).ok());
        let annotation = if let Some(dynamic_text) = dynamic_text(&text) {
            let mut dynamic = Dynamic::new(dynamic_text.clone());
            dynamic.velocity = velocity.or_else(|| Dynamic::default_velocity(&dynamic_text));
            Annotation::Dynamic(dynamic)
        } else {
            Annotation::StaffText(StaffText::new(text.clone()))
        };
        let mut staff_ids: Vec<i64> = element
            .child_text("staffList")
            .unwrap_or_default()
            .split([',', ' '])
            .filter_map(|value| value.trim().parse().ok())
            .collect();
        if staff_ids.is_empty() {
            staff_ids = parts.keys().copied().collect();
        }
        for finale_staff in staff_ids {
            let Some(staff_id) = parts.get(&finale_staff) else {
                continue;
            };
            let track = Track::new(*staff_id, 0);
            let annotation = annotation.clone();
            add_to_measure(
                score,
                measure as usize - 1,
                SegmentType::TimeTick,
                ticks[measure as usize - 1],
                |segment| {
                    segment.add_annotation(track, annotation);
                },
            );
        }
    }
}

/// Texte de nuance reconnu (lettres et termes), sinon `None`.
fn dynamic_text(text: &str) -> Option<String> {
    let lower = text.trim().to_lowercase();
    const SIMPLE: &[&str] = &[
        "pppppp", "ppppp", "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "sfz",
        "sf", "rfz", "rf", "fp", "n",
    ];
    if SIMPLE.contains(&lower.as_str()) {
        return Some(lower);
    }
    match lower.as_str() {
        "piano" => Some("p".to_owned()),
        "forte" => Some("f".to_owned()),
        "mezzo piano" | "mezzopiano" => Some("mp".to_owned()),
        "mezzo forte" | "mezzoforte" => Some("mf".to_owned()),
        "fortissimo" => Some("ff".to_owned()),
        "sforzando" => Some("sfz".to_owned()),
        _ => None,
    }
}

/// Obtient ou crée un segment du type voulu à un tick donné.
fn add_to_measure<F>(score: &mut Score, index: usize, kind: SegmentType, tick: Fraction, fill: F)
where
    F: FnOnce(&mut Segment),
{
    let staff_count = score.staves.len();
    let Some(measure) = score.measures.get_mut(index) else {
        return;
    };
    let found = measure
        .segments
        .iter()
        .position(|segment| segment.kind == kind && segment.tick == tick);
    let position = match found {
        Some(position) => position,
        None => {
            // `add_segment` trie par `(tick, type)` : le nouveau segment
            // n'est donc pas nécessairement en fin de vecteur.
            measure.add_segment(Segment::new(kind, tick, staff_count));
            measure
                .segments
                .iter()
                .position(|segment| segment.kind == kind && segment.tick == tick)
                .unwrap_or(measure.segments.len() - 1)
        }
    };
    fill(&mut measure.segments[position]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_and_hyphens() {
        let xml = br#"<?xml version="1.0"?><finale><texts>
            <verse number="1">^size(12)Kyrie elei-son Gloria</verse>
            </texts></finale>"#;
        let document = Document::parse(xml).unwrap();
        let syllables = read_syllables(&document, 1).unwrap();
        assert_eq!(syllables[0].0, "Kyrie");
        assert_eq!(syllables[1].0, "elei");
        assert!(syllables[1].2);
        assert!(syllables[2].1);
        assert_eq!(syllables[3].0, "Gloria");
    }

    #[test]
    fn dynamics_recognition() {
        assert_eq!(dynamic_text("mf"), Some("mf".to_owned()));
        assert_eq!(dynamic_text("forte"), Some("f".to_owned()));
        assert_eq!(dynamic_text("Allegro"), None);
    }
}
