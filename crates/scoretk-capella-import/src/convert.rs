// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `convertCapella` (`src/importexport/capella/internal/capella.cpp`
// de MuseScore Studio 4.7.4), Copyright (C) MuseScore Limited and others,
// modifié (réécrit en Rust) en 2026.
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

//! Modèle intermédiaire CapXML → modèle pivot (L0–L5).
//!
//! `convertCapella` (`capella.cpp:520-2850`) travaille en deux passes : la
//! première pose les événements et les mesures, la seconde les objets de
//! dessin (slurs, textes, voltas). Cette conversion garde le même découpage.

use std::collections::BTreeSet;
use std::ops::Bound;

use scoretk_capella_common::{
    articulation_code_to_type, glyph_dynamic, pitch_str_to_midi, step_alter_to_tpc, step_index,
    tuplet_normal_denominator, Layers,
};
use scoretk_core::model::{
    Accidental, AccidentalType, Annotation, Articulation, BarLineType, BeamMode, ChordRest, Clef,
    ClefType, Credit, CreditJustify, CreditStyle, Dynamic, Fermata, FermataType, Fraction,
    GraceChord, GraceType, HairpinType, Key, KeySig, Lyrics, LyricsSyllabic, Measure, Note,
    NoteHeadGroup, NoteId, OttavaType, Part, PartId, Placement, RichText, Score, Segment,
    SegmentItem, SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, StaffBracket, StaffId,
    StaffText, StemDirection, TextFormat, TimeSig, TimeSigType, Track, Tuplet, TupletId, VoltaInfo,
};

use crate::model::{Bracket, Capella, DrawObject, DurEvent, Event, Head, TupletSpec};

use crate::parse::tuplet_ratio;

/// Voix aplatie d'une portée : tous les systèmes sont concaténés dans l'ordre
/// chronologique, comme les `CapVoice` successifs de `convertCapella`.
struct Stream {
    /// Index du layout, donc de la portée dans `Score::staves`.
    layout: usize,
    /// Numéro de voix dans la portée.
    voice: u8,
    /// Événements complets, avec leurs ticks absolus.
    events: Vec<Event>,
    /// Fin de la voix.
    end: Fraction,
}

type TimeChange = (Fraction, Fraction, i64);

/// Conversion complète.
pub fn convert(cap: &Capella) -> Result<Score, crate::Error> {
    let mut score = Score::new();
    score.metadata.composer.clone_from(&cap.info.author);
    score.metadata.work_title.clone_from(&cap.info.keywords);
    score.metadata.lyricist.clone_from(&cap.info.comment);
    score
        .metadata
        .msc_version
        .clone_from(&cap.info.encoding_software);
    apply_layout(&mut score, cap);
    let mut streams = collect_streams(cap);
    let layout_to_staff = build_parts(cap, &mut score);
    let (boundaries, changes) = measure_boundaries(cap, &streams);
    build_measures(cap, &mut score, &boundaries, &changes);
    apply_system_breaks(&mut score, cap, &boundaries);
    for page_text in &cap.page_texts {
        if let crate::model::PageText::Text(text) = page_text {
            score.engraving.credits.push(page_credit(text));
        } else {
            score.report.record(
                Layers::TEXT,
                "richText ancré à la page : contenu dans un fichier RTF/HTML externe absent de l'archive",
                None,
                None,
            );
        }
    }

    // Les n-olets n'ont pas de conteneur dans CapXML : ils sont reconstruits
    // par comptage, comme `readCapxVoice` (`capxml.cpp:833-933`).
    let mut tuplets: Vec<Tuplet> = Vec::new();
    for stream in &mut streams {
        reconstruct_tuplets(stream, &mut tuplets);
    }
    for tuplet in tuplets {
        score.add_tuplet(tuplet);
    }

    let mut ties: Vec<(NoteId, Fraction, Track, u8, bool)> = Vec::new();
    let mut pending_grace: Vec<(Track, Vec<GraceChord>)> = Vec::new();
    let mut spanned: Vec<(DrawObject, Fraction, Fraction, Track)> = Vec::new();

    for stream in &streams {
        let staff_index = layout_to_staff[stream.layout];
        let track = Track::new(StaffId::from_index(staff_index), stream.voice);
        for (position, event) in stream.events.iter().enumerate() {
            let tick = event_tick(event, &stream.events, position);
            let measure_index = measure_at(&boundaries, tick);
            match event {
                Event::Clef(clef) => {
                    let kind = if tick == boundaries[measure_index] {
                        SegmentType::HeaderClef
                    } else {
                        SegmentType::Clef
                    };
                    ensure_segment(
                        &mut score,
                        measure_index,
                        kind,
                        tick,
                        staff_index,
                        |segment| {
                            segment.set_element(track, SegmentItem::Clef(Clef::new(*clef)));
                        },
                    );
                }
                Event::Key(fifths) => {
                    let key = Key::new((*fifths).clamp(-7, 7));
                    ensure_segment(
                        &mut score,
                        measure_index,
                        SegmentType::KeySig,
                        tick,
                        staff_index,
                        |segment| {
                            segment.set_element(track, SegmentItem::KeySig(KeySig::new(key)));
                        },
                    );
                }
                Event::Time(numerator, denominator, alla_breve) => {
                    let mut sig = TimeSig::new(*numerator, *denominator);
                    sig.kind = if *alla_breve {
                        TimeSigType::AllaBreve
                    } else if *numerator == 4 && *denominator == 4 {
                        TimeSigType::FourFour
                    } else {
                        TimeSigType::Normal
                    };
                    ensure_segment(
                        &mut score,
                        measure_index,
                        SegmentType::TimeSig,
                        tick,
                        staff_index,
                        |segment| {
                            segment.set_element(track, SegmentItem::TimeSig(sig.clone()));
                        },
                    );
                }
                Event::Bar(kind, _) => apply_barline(&mut score, &boundaries, tick, *kind),
                Event::Dur(dur, dur_tick) => {
                    if dur.invisible && dur.played.is_zero() && dur.full_measures == 0 {
                        // `capella.cpp:565-568,652-655` : placeholder supprimé.
                        continue;
                    }
                    if dur.grace {
                        let grace = build_grace(dur, &mut score);
                        if let Some(entry) = pending_grace.iter_mut().find(|(t, _)| *t == track) {
                            entry.1.push(grace);
                        } else {
                            pending_grace.push((track, vec![grace]));
                        }
                        continue;
                    }
                    let grace_notes = pending_grace
                        .iter()
                        .position(|(t, _)| *t == track)
                        .map(|index| pending_grace.remove(index).1)
                        .unwrap_or_default();
                    if dur.full_measures > 0 && !dur.is_chord {
                        // `capella.cpp:592-605` : le compte est étalé sur
                        // autant de silences de mesure entière.
                        if measure_index < score.measures.len() {
                            score.measures[measure_index].multi_measure_rest =
                                Some(dur.full_measures.min(u16::MAX as u32) as u16);
                        }
                        for offset in 0..dur.full_measures as usize {
                            let index = measure_index + offset;
                            if index >= boundaries.len() - 1 {
                                break;
                            }
                            let at = boundaries[index];
                            ensure_segment(
                                &mut score,
                                index,
                                SegmentType::ChordRest,
                                at,
                                staff_index,
                                |segment| {
                                    segment.set_element(
                                        track,
                                        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
                                    );
                                },
                            );
                        }
                        continue;
                    }
                    let tuplet = dur.tuplet_id.map(TupletId::from_index);
                    let (chord_rest, notes) = build_duration(dur, &mut score, tuplet, grace_notes);
                    ensure_segment(
                        &mut score,
                        measure_index,
                        SegmentType::ChordRest,
                        *dur_tick,
                        staff_index,
                        |segment| {
                            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
                        },
                    );
                    for (id, pitch, begins) in notes {
                        ties.push((id, *dur_tick, track, pitch, begins));
                    }
                    for draw in &dur.draw {
                        match draw {
                            DrawObject::Text(text) => {
                                let annotation = glyph_annotation(&mut score, text);
                                add_annotation(
                                    &mut score,
                                    measure_index,
                                    *dur_tick,
                                    track,
                                    annotation,
                                );
                                if text.align != "left" {
                                    score.report.record(
                                        Layers::ENGRAVING,
                                        format!(
                                            "alignement « {} » du texte CapXML non conservé",
                                            text.align
                                        ),
                                        Some(*dur_tick),
                                        Some(track),
                                    );
                                }
                                score.report.record(
                                    Layers::ENGRAVING,
                                    format!(
                                        "position de texte CapXML ({}, {}) non conservée",
                                        text.x, text.y
                                    ),
                                    Some(*dur_tick),
                                    Some(track),
                                );
                            }
                            DrawObject::RichText { .. } => score.report.record(
                                Layers::TEXT,
                                "richText CapXML : contenu dans un fichier RTF/HTML externe absent de l'archive",
                                Some(*dur_tick),
                                Some(track),
                            ),
                            DrawObject::Skipped(kind) => score.report.record(
                                Layers::ENGRAVING,
                                format!("objet graphique {kind} ignoré"),
                                Some(*dur_tick),
                                Some(track),
                            ),
                            _ => {
                                let end = span_end(&stream.events, position, draw);
                                spanned.push((draw.clone(), *dur_tick, end, track));
                            }
                        }
                    }
                }
            }
        }
    }
    link_ties(&mut score, &ties);
    build_spanners(&mut score, &spanned);
    let system_tempos: Vec<&str> = cap
        .systems
        .iter()
        .filter_map(|system| system.tempo.as_deref())
        .collect();
    if !system_tempos.is_empty() && !score.measures.is_empty() && !score.staves.is_empty() {
        // Le schéma autorise une liste de BPM, un par passage de reprise.
        // La chaîne exacte est conservée dans `Tempo::text` pour un aller-retour
        // sans ambiguïté ; la première valeur donne `beats_per_second`.
        let text = system_tempos.join(" ");
        let first = system_tempos[0]
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<f64>().ok());
        let mut tempo = scoretk_core::model::Tempo::new(&text);
        tempo.beats_per_second = first.map(|bpm| bpm / 60.0);
        add_annotation(
            &mut score,
            0,
            Fraction::ZERO,
            Track::new(StaffId::from_index(0), 0),
            Annotation::Tempo(tempo),
        );
    }
    Ok(score)
}

/// `capLayout` / `capxLayout` (`capella.cpp:1186-1191`, `capxml.cpp:1228-1244`)
/// et `Pages` du schéma CapXML : le pivot n'a pas d'objets de mise en page,
/// mais `StyleSettings` porte la géométrie de page, le spatium, les distances
/// entre portées et l'indentation du premier système.
fn apply_layout(score: &mut Score, cap: &Capella) {
    let style = &mut score.engraving.style;
    let two_sided = cap.pages.iter().any(|page| page.even);
    style.page_two_sided = two_sided;
    for page in &cap.pages {
        if let (Some(width), Some(height)) = (page.width_mm, page.height_mm) {
            style.page_width_in = width / 25.4;
            style.page_height_in = height / 25.4;
        }
        let margins = [page.left_mm, page.top_mm, page.right_mm, page.bottom_mm];
        for (index, margin) in margins.into_iter().enumerate() {
            let Some(margin) = margin else {
                continue;
            };
            // Une page sans `@even` s'applique aux deux ; avec deux éléments
            // `<pages>`, le second ne concerne que les pages paires.
            if !page.even || !two_sided {
                set_margin(style, false, index, margin);
            }
            if page.even || !two_sided {
                set_margin(style, true, index, margin);
            }
        }
    }
    if let Some((small, normal)) = cap.staff_lines {
        if normal > 0.0 && small > 0.0 {
            style.spatium_mm = normal;
            style.small_staff_mag = small / normal;
        }
    }
    if let Some((top, between)) = cap.system_distances {
        if between > 0.0 {
            style.min_system_distance_sp = between;
        }
        if top > 0.0 {
            // `capella.cpp:1338-1348` utilise `topDist` comme hauteur d'un
            // cadre vertical ; le pivot n'a que la distance cadre→système.
            style.frame_system_distance_sp = top;
        }
    }
    let max_top = cap
        .layouts
        .iter()
        .filter_map(|layout| layout.distance_top)
        .fold(0.0, f64::max);
    let max_bottom = cap
        .layouts
        .iter()
        .filter_map(|layout| layout.distance_bottom)
        .fold(0.0, f64::max);
    if max_top > 0.0 {
        style.akkolade_distance_sp = max_top;
    }
    if max_bottom > 0.0 {
        style.staff_distance_sp = max_bottom;
    }
    if let Some(indent) = cap.systems.first().and_then(|system| system.left_indent) {
        if indent >= 0 {
            style.first_system_indentation_sp = f64::from(indent);
            style.enable_indentation_on_first_system = true;
        }
    }
}

/// Marge 0 = gauche, 1 = haut, 2 = droite, 3 = bas ; les valeurs CapXML sont
/// en millimètres, le pivot en pouces.
fn set_margin(style: &mut scoretk_core::model::StyleSettings, even: bool, index: usize, mm: f64) {
    let inches = mm / 25.4;
    match (even, index) {
        (true, 0) => style.page_even_left_margin_in = inches,
        (true, 1) => style.page_even_top_margin_in = inches,
        (true, 2) => style.page_even_right_margin_in = inches,
        (true, 3) => style.page_even_bottom_margin_in = inches,
        (false, 0) => style.page_odd_left_margin_in = inches,
        (false, 1) => style.page_odd_top_margin_in = inches,
        (false, 2) => style.page_odd_right_margin_in = inches,
        (false, 3) => style.page_odd_bottom_margin_in = inches,
        _ => {}
    }
}

/// `convertCapella` (`capella.cpp:1363-1383`) pose un `LayoutBreak::LINE` à la
/// fin de chaque système. `@pageBreak` (`xsd:253`) porte en plus un saut de
/// page, modèle par `Measure::page_break` (`LayoutBreak::isPageBreak`,
/// `engraving/dom/layoutbreak.h:66`).
fn apply_system_breaks(score: &mut Score, cap: &Capella, boundaries: &[Fraction]) {
    let mut offset = Fraction::ZERO;
    let ends: Vec<Fraction> = cap
        .systems
        .iter()
        .map(|system| {
            let end = system
                .staves
                .iter()
                .flat_map(|staff| staff.voices.iter())
                .map(|voice| voice.tick)
                .max()
                .unwrap_or_default();
            offset += end;
            offset
        })
        .collect();
    let last_system = ends.len().saturating_sub(1);
    for (index, (system, end)) in cap.systems.iter().zip(ends.iter()).enumerate() {
        if *end == Fraction::ZERO {
            continue;
        }
        let measure_index = measure_ending_at(boundaries, *end);
        if measure_index >= score.measures.len() {
            continue;
        }
        if system.page_break {
            score.measures[measure_index].set_page_break();
        } else if index < last_system {
            score.measures[measure_index].line_break = true;
        }
    }
}

/// Mesure qui se termine au tick donné, ou celle qui le contient.
fn measure_ending_at(boundaries: &[Fraction], tick: Fraction) -> usize {
    let index = boundaries
        .partition_point(|start| *start < tick)
        .saturating_sub(1);
    if index > 0 && boundaries[index] == tick {
        index - 1
    } else {
        index
    }
}

/// `<text>` ancré à la page : `textalign` 0/1/2 → parolier/titre/compositeur
/// (`capella.cpp:1293-1335`), comme un `Credit` du modèle.
fn page_credit(text: &crate::model::TextData) -> Credit {
    let (style, justify) = match text.align.as_str() {
        "center" => (CreditStyle::Title, CreditJustify::Center),
        "right" => (CreditStyle::Composer, CreditJustify::Right),
        _ => (CreditStyle::Lyricist, CreditJustify::Left),
    };
    let format = TextFormat {
        font_family: (!text.face.is_empty()).then(|| text.face.clone()),
        font_size: (text.height > 0.0).then_some(text.height),
        italic: text.italic,
        bold: text.bold,
        ..TextFormat::default()
    };
    let mut credit = Credit::new(RichText::from_markup_with(&text.content, &format), style);
    credit.justify = justify;
    if text.height > 0.0 {
        credit.font_size = Some(text.height);
    }
    credit
}

/// Toutes les voix de tous les systèmes, aplaties par layout et numéro de voix.
fn collect_streams(cap: &Capella) -> Vec<Stream> {
    let voice_count = cap
        .systems
        .iter()
        .flat_map(|system| system.staves.iter())
        .map(|staff| staff.voices.len())
        .max()
        .unwrap_or(0);
    let mut streams = Vec::new();
    for layout in 0..cap.layouts.len() {
        for voice in 0..voice_count {
            let mut events = Vec::new();
            let mut offset = Fraction::ZERO;
            for system in &cap.systems {
                if let Some(staff) = system.staves.iter().find(|staff| staff.layout == layout) {
                    if let Some(source) = staff.voices.get(voice) {
                        // Chaque système recommence à zéro dans CapXML :
                        // `convertCapella` enchaîne les `CapVoice` dans le
                        // temps, il faut donc décaler les ticks du système.
                        events.extend(source.events.iter().map(|event| shift_event(event, offset)));
                        offset += source.tick;
                    }
                }
            }
            if !events.is_empty() {
                streams.push(Stream {
                    layout,
                    voice: voice as u8,
                    events,
                    end: offset,
                });
            }
        }
    }
    streams
}

/// Une partie par accolade/crochet, sinon une partie par portée, comme
/// `needPart` (`capella.cpp:1168-1181`) qui regroupe les portées d'un même
/// instrument.
/// Décale les ticks d'un système de la durée cumulée des systèmes précédents.
fn shift_event(event: &Event, offset: Fraction) -> Event {
    match event {
        Event::Bar(kind, tick) => Event::Bar(*kind, *tick + offset),
        Event::Dur(dur, tick) => Event::Dur(dur.clone(), *tick + offset),
        other => other.clone(),
    }
}

fn build_parts(cap: &Capella, score: &mut Score) -> Vec<usize> {
    let count = cap.layouts.len();
    let mut groups: Vec<(Vec<usize>, i8)> = Vec::new();
    let mut covered = vec![false; count];
    for Bracket { from, to } in &cap.brackets {
        let members: Vec<usize> = (*from..=(*to).min(count - 1))
            .filter(|index| !covered[*index])
            .collect();
        if members.len() < 2 {
            continue;
        }
        for index in &members {
            covered[*index] = true;
        }
        // Une portée de clé de sol groupée avec une portée de clé de fa est
        // une accolade de clavier (kind 1) ; sinon crochet normal (kind 0).
        let kind = if members
            .iter()
            .any(|index| cap.layouts[*index].clef == ClefType::F)
        {
            1
        } else {
            0
        };
        groups.push((members, kind));
    }
    for (index, is_covered) in covered.iter().enumerate() {
        if !*is_covered {
            groups.push((vec![index], 0));
        }
    }
    groups.sort_by_key(|(members, _)| members[0]);

    let mut layout_to_staff = vec![0usize; count];
    for (members, kind) in groups {
        let layout = &cap.layouts[members[0]];
        let mut part = Part::new(&layout.name, &layout.abbrev);
        part.instrument.midi_program = Some(layout.program);
        part.instrument.volume = Some(layout.volume);
        part.instrument.channel_count = 1;
        let part_id: PartId = score.add_part(part);
        for &index in &members {
            let mut staff = Staff::new(part_id);
            staff.default_clef = Clef::new(cap.layouts[index].clef);
            staff.bar_line_span = cap.layouts[index].bar_line_span;
            if members.len() > 1 {
                staff.brackets.push(StaffBracket {
                    kind,
                    span: members.len(),
                    visible: true,
                });
            }
            let staff_id = score.add_staff_with(part_id, staff);
            layout_to_staff[index] = staff_id.index();
        }
    }
    layout_to_staff
}

/// Limites de mesures : barres explicites et dépassements de la durée
/// nominale, comme `Score::getCreateMeasure` guidé par le `SigMap`.
fn measure_boundaries(cap: &Capella, streams: &[Stream]) -> (Vec<Fraction>, Vec<TimeChange>) {
    let default_time = cap
        .systems
        .first()
        .and_then(|system| system.staves.first())
        .map(|staff| staff.default_time)
        .unwrap_or((4, 4, false));
    let mut changes: Vec<TimeChange> = Vec::new();
    let mut bars = BTreeSet::new();
    let mut maximum = Fraction::ZERO;
    for stream in streams {
        for (position, event) in stream.events.iter().enumerate() {
            match event {
                Event::Time(numerator, denominator, _) => {
                    if *denominator > 0 {
                        changes.push((
                            event_tick(event, &stream.events, position),
                            Fraction::new(i64::from(*numerator), i64::from(*denominator)),
                            i64::from(*numerator),
                        ));
                    }
                }
                Event::Bar(_, tick) if *tick > Fraction::ZERO => {
                    bars.insert(*tick);
                }
                Event::Bar(..) => {}
                _ => {}
            }
        }
        maximum = maximum.max(stream.end);
    }
    changes.sort_by_key(|(tick, _, _)| *tick);
    let mut boundaries = vec![Fraction::ZERO];
    while *boundaries.last().unwrap() < maximum {
        let start = *boundaries.last().unwrap();
        let nominal = time_at(&changes, start)
            .unwrap_or_else(|| Fraction::new(i64::from(default_time.0), i64::from(default_time.1)));
        if nominal <= Fraction::ZERO {
            break;
        }
        let next_nominal = start + nominal;
        let next_bar = bars
            .range((
                Bound::Excluded(start + Fraction::new(1, 1_000_000)),
                Bound::Included(next_nominal),
            ))
            .next()
            .copied();
        let next = next_bar.unwrap_or(next_nominal);
        if next <= start {
            break;
        }
        boundaries.push(next);
    }
    (boundaries, changes)
}

fn time_at(changes: &[TimeChange], tick: Fraction) -> Option<Fraction> {
    changes
        .iter()
        .rev()
        .find(|(at, _, _)| *at <= tick)
        .map(|(_, length, _)| *length)
}

fn build_measures(
    cap: &Capella,
    score: &mut Score,
    boundaries: &[Fraction],
    changes: &[TimeChange],
) {
    let default_time = cap
        .systems
        .first()
        .and_then(|system| system.staves.first())
        .map(|staff| staff.default_time)
        .unwrap_or((4, 4, false));
    for index in 0..boundaries.len() - 1 {
        let start = boundaries[index];
        let end = boundaries[index + 1];
        let nominal = time_at(changes, start)
            .unwrap_or_else(|| Fraction::new(i64::from(default_time.0), i64::from(default_time.1)));
        let numerator = changes
            .iter()
            .rev()
            .find(|(at, _, _)| *at <= start)
            .map(|(_, _, numerator)| *numerator)
            .unwrap_or(i64::from(default_time.0));
        score.add_measure(
            Measure::new(index, start, nominal)
                .with_len(end - start)
                .with_raw_timesig(numerator),
        );
    }
}

fn measure_at(boundaries: &[Fraction], tick: Fraction) -> usize {
    boundaries
        .partition_point(|start| *start <= tick)
        .saturating_sub(1)
}

fn event_tick(event: &Event, events: &[Event], position: usize) -> Fraction {
    match event {
        Event::Bar(_, tick) | Event::Dur(_, tick) => *tick,
        Event::Clef(_) | Event::Key(_) | Event::Time(..) => current_tick(events, position),
    }
}

fn current_tick(events: &[Event], position: usize) -> Fraction {
    for event in events.iter().take(position).rev() {
        if let Event::Dur(dur, tick) = event {
            return *tick + dur.played;
        }
    }
    Fraction::ZERO
}

/// `applyBarline` (`capella.cpp:933-999`) : une barre délimite la mesure et
/// pose les reprises sur la mesure précédente ou suivante.
fn apply_barline(score: &mut Score, boundaries: &[Fraction], tick: Fraction, kind: BarLineType) {
    let index = measure_at(boundaries, tick);
    let end_index = if tick == boundaries[index] && index > 0 {
        index - 1
    } else {
        index
    };
    if end_index >= score.measures.len() {
        return;
    }
    match kind {
        BarLineType::Normal => {}
        BarLineType::StartRepeat => {
            if index < score.measures.len() {
                score.measures[index].start_bar_line = BarLineType::StartRepeat;
            }
        }
        BarLineType::EndRepeat | BarLineType::EndStartRepeat => {
            score.measures[end_index].end_bar_line = BarLineType::EndRepeat;
            if kind == BarLineType::EndStartRepeat && index < score.measures.len() {
                score.measures[index].start_bar_line = BarLineType::StartRepeat;
            }
        }
        other => score.measures[end_index].end_bar_line = other,
    }
}

/// Reconstructs tuplets from the per-note `count` plus the `<bracket noteRange>`
/// of the first note (`readCapxVoice`, `capxml.cpp:833-933`).
fn reconstruct_tuplets(stream: &mut Stream, tuplets: &mut Vec<Tuplet>) {
    let mut counter = 0usize;
    let mut current: Option<(usize, TupletSpec, Fraction)> = None;
    for event in &mut stream.events {
        let Event::Dur(dur, tick) = event else {
            continue;
        };
        if dur.grace {
            continue;
        }
        let Some(spec) = dur.tuplet else {
            continue;
        };
        if counter == 0 {
            let count = usize::try_from(spec.count).unwrap_or(2);
            let notes = spec.bracket.map_or(count, |range| range + 1);
            let ratio = tuplet_ratio(spec.count, spec.tripartite, spec.prolong);
            let id = tuplets.len();
            let mut tuplet = Tuplet::new(
                ratio,
                dur.duration.ticks(),
                *tick,
                dur.duration.ticks() / ratio,
            );
            tuplet.bracket = spec.bracket.is_some();
            tuplet.bracket_explicit = spec.bracket.is_some();
            tuplet.actual_notes = i64::from(spec.count);
            // Le dénominateur non réduit garde `prolong` sans ambiguïté :
            // 4/4 prolongé reste (4, 4), alors que le ratio réduit vaut 1/1.
            let normal = tuplet_normal_denominator(spec.count, spec.tripartite);
            tuplet.normal_notes = i64::from(if spec.prolong { normal * 2 } else { normal });
            tuplets.push(tuplet);
            dur.tuplet_id = Some(id);
            counter = notes.saturating_sub(1);
            current = Some((id, spec, dur.duration.ticks() / ratio));
        } else if let Some((id, spec, total)) = current.as_mut() {
            dur.tuplet_id = Some(*id);
            *total += dur.played;
            counter -= 1;
            if counter == 0 {
                tuplets[*id].len = *total / tuplet_ratio(spec.count, spec.tripartite, spec.prolong);
                current = None;
            }
        }
    }
}

/// Construit un accord ou un silence, en y attachant ses agréments et paroles.
fn build_duration(
    dur: &DurEvent,
    score: &mut Score,
    tuplet: Option<TupletId>,
    grace: Vec<GraceChord>,
) -> (ChordRest, Vec<(NoteId, u8, bool)>) {
    let mut result = if dur.is_chord {
        ChordRest::chord(dur.duration)
    } else {
        ChordRest::rest(dur.duration)
    };
    result.tuplet = tuplet;
    result.engraving.beam_mode = BeamMode::Auto;
    let mut notes = Vec::new();
    if dur.is_chord {
        let chord = result.chord_mut().expect("accord");
        chord.grace_chords = grace;
        chord.engraving.stem = match dur.stem.as_deref() {
            Some("up") => StemDirection::Up,
            Some("down") => StemDirection::Down,
            _ => StemDirection::Auto,
        };
        if let Some(kind) = articulation_code_to_type(dur.articulation) {
            chord.articulations.push(Articulation::new(kind));
        }
        for head in &dur.heads {
            let note = build_note(head);
            let pitch = note.pitch;
            let id = score.add_note(note);
            chord.notes.push(id);
            notes.push((id, pitch, head.tie_begin));
        }
    }
    for verse in &dur.verses {
        let mut lyric = Lyrics::new(
            verse.index,
            if verse.hyphen {
                LyricsSyllabic::Begin
            } else {
                LyricsSyllabic::Single
            },
            &verse.text,
        );
        if let Some(label) = &verse.label {
            lyric = lyric.with_stanza(label);
        }
        result.lyrics.push(lyric);
    }
    (result, notes)
}

fn build_note(head: &Head) -> Note {
    let base = pitch_str_to_midi(&head.pitch).unwrap_or(60);
    let pitch = base
        .saturating_add_signed(head.alter.clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8)
        .min(127);
    let step = head.pitch.as_bytes().first().copied().unwrap_or(b'C') as char;
    let index = step_index(step).unwrap_or(0);
    let tpc = step_alter_to_tpc(index, head.alter);
    let mut note = Note::new(pitch, tpc);
    note.head_group = if head.cross_head {
        NoteHeadGroup::Cross
    } else {
        NoteHeadGroup::Normal
    };
    note.visible = !head.silent;
    // CapXML `@display` de `<alter>` : force / suppress / parenth sont des
    // altérations explicites ; le pivot les porte dans `Note::accidental`.
    let mut accidental = Accidental::new(match head.alter {
        -2 => AccidentalType::DoubleFlat,
        -1 => AccidentalType::Flat,
        0 => AccidentalType::Natural,
        1 => AccidentalType::Sharp,
        2 => AccidentalType::DoubleSharp,
        other => AccidentalType::Other(i16::try_from(other).unwrap_or(0)),
    });
    match head.alter_display.as_str() {
        "force" => accidental.user = true,
        "suppress" => accidental.visible = false,
        "parenth" => accidental.parentheses = true,
        _ => note.accidental = None,
    }
    if !head.alter_display.is_empty() && head.alter_display != "auto" {
        note.accidental = Some(accidental);
    }
    note
}

/// Accords d'agrément : `SetCapGraceDuration` (`capella.cpp:119-155`).
fn build_grace(dur: &DurEvent, score: &mut Score) -> GraceChord {
    let duration = if dur.duration.ticks() > Fraction::ZERO {
        dur.duration
    } else {
        scoretk_core::model::Duration::eighth()
    };
    // `SetCapGraceDuration` (`capella.cpp:119-155`) : les barres de trémolo
    // distinguent l'acciaccature, `postGrace` place l'ornement après, et la
    // figure donne les variantes courtes.
    use scoretk_core::model::DurationType;
    let kind = if dur.tremolo_bars > 0 {
        GraceType::Acciaccatura
    } else if dur.post_grace {
        match duration.kind {
            DurationType::Sixteenth => GraceType::Grace16After,
            DurationType::ThirtySecond => GraceType::Grace32After,
            _ => GraceType::Grace8After,
        }
    } else {
        match duration.kind {
            DurationType::Quarter => GraceType::Grace4,
            DurationType::Sixteenth => GraceType::Grace16,
            DurationType::ThirtySecond => GraceType::Grace32,
            _ => GraceType::Appoggiatura,
        }
    };
    let mut grace = GraceChord::new(kind, duration);
    for head in &dur.heads {
        let note = build_note(head);
        let id = score.add_note(note);
        grace.chord_mut().notes.push(id);
    }
    grace
}

/// `note->setTieFor` (`capella.cpp:803-808`) : chaque tête marquée ouvre une
/// liaison vers la prochaine note de même hauteur sur la même piste.
fn link_ties(score: &mut Score, candidates: &[(NoteId, Fraction, Track, u8, bool)]) {
    for (id, tick, track, pitch, begins) in candidates {
        if !begins {
            continue;
        }
        let target = candidates
            .iter()
            .filter(|(other_id, other_tick, other_track, other_pitch, _)| {
                other_tick > tick
                    && other_track == track
                    && other_pitch == pitch
                    && *other_id != *id
            })
            .min_by_key(|(_, other_tick, _, _, _)| *other_tick)
            .map(|(other_id, _, _, _, _)| *other_id);
        if let Some(target) = target {
            score.note_mut(*id).tie_forward = Some(target);
            score.note_mut(target).tie_back = Some(*id);
        }
    }
}

/// Fin d'un objet de dessin : `noteRange` compte les notes **suivantes**.
fn span_end(events: &[Event], position: usize, draw: &DrawObject) -> Fraction {
    let range = match draw {
        DrawObject::Slur { note_range }
        | DrawObject::Wedge { note_range, .. }
        | DrawObject::Volta { note_range, .. }
        | DrawObject::Trill { note_range, .. }
        | DrawObject::OctaveClef { note_range, .. }
        | DrawObject::RichText { note_range } => *note_range,
        _ => 0,
    };
    let mut remaining = range;
    let mut end = current_tick(events, position + 1);
    for event in events.iter().skip(position + 1) {
        if let Event::Dur(dur, tick) = event {
            if dur.grace {
                continue;
            }
            end = *tick + dur.played;
            if remaining == 0 {
                break;
            }
            remaining -= 1;
        }
    }
    end
}

fn add_annotation(
    score: &mut Score,
    measure_index: usize,
    tick: Fraction,
    track: Track,
    annotation: Annotation,
) {
    if measure_index >= score.measures.len() {
        return;
    }
    let staff_count = score.staves.len();
    let measure = &mut score.measures[measure_index];
    if !measure
        .segments
        .iter()
        .any(|segment| segment.tick == tick && segment.kind == SegmentType::TimeTick)
    {
        measure.add_segment(Segment::new(SegmentType::TimeTick, tick, staff_count));
    }
    if let Some(segment) = measure
        .segments
        .iter_mut()
        .rev()
        .find(|segment| segment.tick == tick && segment.kind == SegmentType::TimeTick)
    {
        segment.add_annotation(track, annotation);
    }
}

/// Textes `capella3` : nuances, points d'orgue et arpèges, pas du texte
/// (`format-ref/capella.md` §7). Les autres polices donnent du texte de portée.
fn glyph_annotation(score: &mut Score, text: &crate::model::TextData) -> Annotation {
    if text.face == "capella3" {
        if let Some(glyph) = text.content.chars().next() {
            if let Some(dynamic) = glyph_dynamic(glyph) {
                let mut result = Dynamic::new(dynamic);
                result.placement = Placement::Below;
                return Annotation::Dynamic(result);
            }
            if glyph == 'u' || glyph == 'k' {
                return Annotation::Fermata(Fermata::new(FermataType::Normal));
            }
        }
        score.report.record(
            Layers::TEXT,
            format!("glyphe capella3 « {} » non converti", text.content),
            None,
            None,
        );
    }
    let format = TextFormat {
        font_family: (!text.face.is_empty()).then(|| text.face.clone()),
        font_size: (text.height > 0.0).then_some(text.height),
        italic: text.italic,
        bold: text.bold,
        ..TextFormat::default()
    };
    let mut staff_text = StaffText::new(text.content.clone());
    staff_text.text = RichText::from_markup_with(&text.content, &format);
    Annotation::StaffText(staff_text)
}

fn build_spanners(score: &mut Score, spanned: &[(DrawObject, Fraction, Fraction, Track)]) {
    for (draw, start, end, track) in spanned {
        let anchor_start = SpannerAnchor::new(*start, *track);
        let anchor_end = SpannerAnchor::new(*end, *track);
        match draw {
            DrawObject::Slur { .. } => {
                score.add_spanner(Spanner::new(SpannerType::Slur, anchor_start, anchor_end));
            }
            DrawObject::Wedge { decrescendo, .. } => {
                let kind = if *decrescendo {
                    HairpinType::Diminuendo
                } else {
                    HairpinType::Crescendo
                };
                score.add_spanner(Spanner::new(
                    SpannerType::Hairpin(kind),
                    anchor_start,
                    anchor_end,
                ));
            }
            DrawObject::Volta { first, last, .. } => {
                let first = if *first == 0 { 1 } else { *first as u8 };
                let last = if *last == 0 {
                    first
                } else {
                    (*last).min(255) as u8
                };
                let mut spanner = Spanner::new(SpannerType::Volta, anchor_start, anchor_end);
                spanner.text = Some(if first == last {
                    format!("{first}.")
                } else {
                    format!("{first}.–{last}.")
                });
                spanner.volta = Some(VoltaInfo {
                    endings: (first..=last).collect(),
                    closed: true,
                });
                score.add_spanner(spanner);
            }
            DrawObject::Trill { trill_sign, .. } => {
                let mut spanner = Spanner::new(SpannerType::Trill, anchor_start, anchor_end);
                spanner.text = if *trill_sign {
                    Some("tr".to_owned())
                } else {
                    None
                };
                score.add_spanner(spanner);
            }
            // `OctaveClef` du schéma CapXML : la ligne d'octave a son
            // équivalent direct dans le pivot.
            DrawObject::OctaveClef { octave, .. } => {
                let kind = match octave {
                    -2 => OttavaType::FifteenthDown,
                    -1 => OttavaType::OctaveDown,
                    2 => OttavaType::FifteenthUp,
                    _ => OttavaType::OctaveUp,
                };
                score.add_spanner(Spanner::new(
                    SpannerType::Ottava(kind),
                    anchor_start,
                    anchor_end,
                ));
            }
            _ => {}
        }
    }
}

/// Insère un segment s'il n'existe pas déjà à ce tick et l'initialise.
fn ensure_segment<F>(
    score: &mut Score,
    measure_index: usize,
    kind: SegmentType,
    tick: Fraction,
    staff_count: usize,
    initialize: F,
) where
    F: FnOnce(&mut Segment),
{
    if measure_index >= score.measures.len() {
        return;
    }
    let measure = &mut score.measures[measure_index];
    if !measure
        .segments
        .iter()
        .any(|segment| segment.tick == tick && segment.kind == kind)
    {
        measure.add_segment(Segment::new(kind, tick, staff_count));
    }
    if let Some(segment) = measure
        .segments
        .iter_mut()
        .find(|segment| segment.tick == tick && segment.kind == kind)
    {
        initialize(segment);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::read;
    use std::io::Cursor;
    use zip::{write::SimpleFileOptions, ZipWriter};

    #[test]
    fn converts_a_single_voice_score() {
        let mut bytes = Vec::new();
        {
            let mut zip = ZipWriter::new(Cursor::new(&mut bytes));
            zip.start_file("score.xml", SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(
                &mut zip,
                include_str!("../tests/data/minimal.score.xml").as_bytes(),
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let cap = read(&bytes).expect("CapXML valide");
        let score = convert(&cap).expect("conversion");
        assert_eq!(score.notes.len(), 4);
        assert_eq!(score.parts.len(), 1);
        assert_eq!(score.measures.len(), 2);
        assert!(score
            .measures
            .iter()
            .any(|measure| measure.first_segment_of_type(SegmentType::KeySig).is_some()));
    }
}
