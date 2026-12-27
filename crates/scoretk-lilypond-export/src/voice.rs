// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/segment.h`, `engraving/dom/measure.h` et
// `engraving/dom/chordrest.h` de MuseScore Studio, Copyright (C) MuseScore
// Limited and others, modifié (réécrit en Rust) en 2026 : parcours d'une voix
// mesure par mesure et rattachement des annotations à la note la plus proche.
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

//! Écriture d'une voix.
//!
//! Une voix LilyPond est une suite linéaire. Le modèle, lui, range les objets
//! en segments verticaux : accords et silences d'un côté, annotations de
//! l'autre, spanners dans une arène à part. Cette module fait la jonction :
//!
//! 1. les accords et silences deviennent la trame de la voix ;
//! 2. les changements de contexte (clé, armure, mesure, levée) sont posés au
//!    début de la mesure concernée ;
//! 3. les annotations et les spanners sont rattachés à la note la plus proche :
//!    la dernière note au tick de fin pour une fermeture (`)`, `\!`), la
//!    première note au tick de début pour une ouverture (`(`, `\<`).
//!
//! Les silences de remplissage sont ajoutés pour que chaque voix couvre
//! exactement la mesure, même quand un fichier ne note pas les silences de ses
//! voix secondaires.

use std::collections::BTreeMap;

use scoretk_core::model::{
    Annotation, BarLineType, BreathType, ChordRest, Fraction, JumpType, MarkerType, Measure,
    RepeatMark, Score, SegmentItem, SegmentType, SpannerType, StaffId, Tick, Track, TupletId,
    VOICES,
};

use crate::chord;
use crate::duration::{length_token, measure_rest_token};
use crate::event::{before, Event};
use crate::structure::{self, StructToken, Structure};
use crate::text;

/// Un accord ou un silence de la trame d'une voix.
struct Item<'a> {
    /// Mesure d'appartenance.
    measure: usize,
    /// Tick de début.
    tick: Tick,
    /// Tick de fin (durée réelle, mesure comprise).
    end_tick: Tick,
    /// Accord ou silence.
    chord_rest: &'a ChordRest,
}

// Nombre de mesures consécutives, à partir de `debut`, qui ne contiennent que
// des silences dans cette voix. Le modèle est la seule source de vérité : le
// champ `multi_measure_rest` peut annoncer plus de mesures que la musique n'en
// contient réellement (MuseScore 4.7.4 tronque certains multi-silences dans son
// propre export MusicXML, confirmé par la référence MIDI). Écrire le chiffre du
// champ décalerait toutes les notes suivantes de la différence.
fn silences_present(
    items: &[Item<'_>],
    debut_item: usize,
    debut_measure: usize,
    total: usize,
) -> usize {
    let mut index = debut_item;
    let mut presents = 0usize;
    for numero in debut_measure..total {
        let fin = index
            + items[index..]
                .iter()
                .take_while(|item| item.measure == numero)
                .count();
        if !items[index..fin]
            .iter()
            .all(|item| item.chord_rest.is_rest())
        {
            break;
        }
        presents += 1;
        index = fin;
    }
    presents
}

/// Écrit le corps d'une variable de voix, sans l'enveloppe `\fixed c' { … }`.
///
/// `voice_count` est le nombre de voix écrites pour la portée : au-delà d'une,
/// chaque voix reçoit `\voiceOne`, `\voiceTwo`… pour que LilyPond gère les
/// collisions et les hampes comme MuseScore.
pub(crate) fn render_body(
    score: &Score,
    structure: &Structure,
    staff: usize,
    voice: usize,
    voice_count: usize,
) -> String {
    let items = collect_items(score, staff, voice);
    let mut pre_by_measure: Vec<Vec<Event>> = vec![Vec::new(); score.measures.len()];
    let mut pre_by_item: Vec<Vec<Event>> = vec![Vec::new(); items.len()];
    let mut post_by_item: Vec<Vec<Event>> = vec![Vec::new(); items.len()];
    let has_voice = |candidate: usize| voice_has_content(score, staff, candidate);

    // Les groupes de têtes sont portés par `\tweak style #'…` dans le jeton de
    // l'accord (`chord.rs`) et les trémolos à deux notes par `\repeat tremolo`
    // (ci-dessous) : ce sont des formes LilyPond standard, relisibles par
    // n'importe quel outil. Les markups privés `scoretk-head-…` et
    // `scoretk-tremolo-…` qui les doublaient ne sont plus écrits.

    // Changements de contexte portés par les segments de la portée : ils
    // n'appartiennent qu'à la voix 0 dans les fichiers MuseScore.
    // `TimeSignature.style` en vigueur à ce point de la sortie.
    let mut numeric_time = false;
    for (measure_index, measure) in score.measures.iter().enumerate() {
        for segment in &measure.segments {
            if segment.kind.is_bar_line_type() || segment.kind == SegmentType::Invalid {
                continue;
            }
            for (element_track, item) in segment.iter_elements() {
                if element_track.staff().index() != staff || element_track.voice() as usize != voice
                {
                    continue;
                }
                let text = match item {
                    scoretk_core::model::SegmentItem::Clef(clef) => {
                        crate::pitch::clef_command(clef)
                    }
                    scoretk_core::model::SegmentItem::KeySig(key) => {
                        Some(crate::pitch::key_signature(key))
                    }
                    scoretk_core::model::SegmentItem::TimeSig(time) => {
                        // Indication locale de MuseScore : la portée affiche
                        // 3/4 mais partage une mesure de 9/8 avec les autres.
                        // `measureLength` garde la mesure réelle, sinon
                        // LilyPond signale un contrôle de mesure raté.
                        let mut command = format!("\\time {}/{}", time.numerator, time.denominator);
                        // Une première mesure raccourcie par `\partial` ne
                        // doit pas poser `measureLength` : LilyPond garderait
                        // cette longueur pour toutes les mesures qui suivent.
                        let levee_partielle = measure_index == 0
                            && measure.len.is_positive()
                            && measure.len < measure.nominal_len;
                        // Un silence multi-mesures s'écrit `R1` sous
                        // `measureLength` (Notation Reference §2.2.3) : la
                        // longueur réelle de la mesure doit être conservée.
                        if !levee_partielle
                            && time.measure_len() != measure.len
                            && measure.len.is_positive()
                        {
                            command.push_str(&format!(
                                " \\set Timing.measureLength = #{}/{}",
                                measure.len.numerator(),
                                measure.len.denominator()
                            ));
                        }
                        if let Some(style) = time_style_command(time, &mut numeric_time) {
                            command.insert_str(0, style);
                        }
                        Some(command)
                    }
                    _ => None,
                };
                if let Some(text) = text {
                    pre_by_measure[measure_index].push(Event::new(
                        segment.tick,
                        match item {
                            scoretk_core::model::SegmentItem::Clef(_) => before::CLEF,
                            scoretk_core::model::SegmentItem::KeySig(_) => before::KEY,
                            _ => before::TIME,
                        },
                        text,
                    ));
                }
            }
        }
    }

    // Clef initiale : `read4xx` ne matérialise pas de segment `HeaderClef`
    // (contrairement à `read302`), et `Staff::default_clef` porte la clef que
    // MuseScore grave au début de la première mesure. On l'émet une seule
    // fois, pour la voix 0 : la clef appartient au contexte `Staff`, partagé
    // par toutes les voix.
    if voice == 0 {
        if let Some(first) = score.measures.first() {
            if !has_initial_clef(score, staff) {
                if let Some(command) = score
                    .staves
                    .get(staff)
                    .and_then(|data| crate::pitch::clef_command(&data.default_clef))
                {
                    pre_by_measure[0].push(Event::new(first.start_tick, before::CLEF, command));
                }
            }
        }
    }

    // Transposition chromatique de l'instrument : sans cette commande LilyPond
    // jouerait la hauteur **écrite** et non la hauteur concert (une clarinette
    // en si bémol sonnerait une seconde trop haut). Les décalages d'octave pur
    // sont ramenés à zéro par `written_transposition` : on écrit alors la
    // hauteur concert, sans commande redondante. La propriété vaut pour la
    // portée entière : on la renouvelle à chaque changement d'instrument
    // (`instrument_at` est évalué au début de mesure).
    let mut derniere_transposition: Option<i32> = None;
    for (measure_index, measure) in score.measures.iter().enumerate() {
        let transposition =
            crate::pitch::written_transposition(transpose_at(score, staff, measure.start_tick));
        if derniere_transposition == Some(transposition) {
            continue;
        }
        if let Some(command) = crate::pitch::transposition_command(transposition) {
            pre_by_measure[measure_index].push(Event::new(
                measure.start_tick,
                before::TRANSPOSE,
                command,
            ));
        } else if transposition == 0 && derniere_transposition.is_some_and(|prec| prec != 0) {
            // Notation Reference §1.3.4 (Instrument transpositions) :
            // « \transposition may be changed during a piece » et
            // « \transposition c to get correct MIDI output ». La propriété
            // est portée par le contexte : sans cette remise à zéro, les notes
            // écrites après un changement vers un instrument non transpositeur
            // resteraient transposées dans le MIDI. `musicxml2ly` écrit
            // pareillement `\transposition` (musicexp.py, Transposition).
            pre_by_measure[measure_index].push(Event::new(
                measure.start_tick,
                before::TRANSPOSE,
                "\\transposition c".to_string(),
            ));
        }
        derniere_transposition = Some(transposition);
    }

    // Longueur de mesure attendue par LilyPond : le contrôle de mesure se
    // juge contre la métrique en vigueur (héritée), pas seulement contre un
    // `<TimeSig>` local. Une mesure irrégulière reçoit `measureLength` au
    // lieu d'une barre qui échouerait.
    let measure_plan = measure_length_plan(score, staff, voice);
    for (measure_index, plan) in measure_plan.iter().enumerate() {
        if plan.set {
            if let Some(measure) = score.measures.get(measure_index) {
                pre_by_measure[measure_index].push(Event::new(
                    measure.start_tick,
                    before::MEASURE_LENGTH,
                    format!(
                        "\\set Timing.measureLength = #{}/{}",
                        measure.len.numerator(),
                        measure.len.denominator()
                    ),
                ));
            }
        }
    }

    // Levée : première mesure plus courte que sa durée nominale.
    if voice == 0 {
        if let Some(first) = score.measures.first() {
            if first.len.is_positive() && first.len < first.nominal_len {
                pre_by_measure[0].push(Event::new(
                    first.start_tick,
                    before::PARTIAL,
                    format!("\\partial {}", length_token(first.len)),
                ));
            }
        }
    }

    // Sauts de section (voix 0 uniquement : le saut est global).
    if voice == 0 {
        for (measure_index, measure) in score.measures.iter().enumerate() {
            if measure.section_break_before {
                pre_by_measure[measure_index].push(Event::new(
                    measure.start_tick,
                    before::SECTION,
                    "\\section",
                ));
            }
        }
    }

    // Textes de cadre (`TBox`) : accrochés à la première voix de la première
    // portée, à la mesure qu'ils précèdent. Un `\mark` y serait rejeté quand
    // un repère de répétition tombe au même endroit : le texte passe donc par
    // un `\markup` attaché à la note.
    if staff == 0 && voice == 0 {
        for tbox in &score.engraving.tbox_texts {
            let measure_index = tbox.measure.min(score.measures.len().saturating_sub(1));
            if let Some(measure) = score.measures.get(measure_index) {
                let plain = tbox.text.plain().trim();
                if !plain.is_empty() {
                    attach_post(
                        &mut post_by_item,
                        &items,
                        Event::new(
                            measure.start_tick,
                            crate::event::after::TEXT,
                            text::attach_markup(plain, tbox.placement),
                        ),
                    );
                }
            }
        }
    }

    // Annotations de segment.
    for measure in &score.measures {
        for segment in &measure.segments {
            for annotation in &segment.annotations {
                let declared = annotation.track;
                if declared.staff().index() != staff {
                    continue;
                }
                let target = if has_voice(declared.voice() as usize) {
                    declared.voice() as usize
                } else {
                    0
                };
                if target != voice {
                    continue;
                }
                // Tempo et repères de répétition sont des événements de
                // système : seule la première voix de la portée les écrit.
                let system_level = matches!(
                    &annotation.annotation,
                    Annotation::Tempo(_) | Annotation::RehearsalMark(_)
                );
                if system_level && voice != 0 {
                    continue;
                }
                let mut events = crate::annotations::events(&annotation.annotation, segment.tick);
                if events.is_empty() {
                    continue;
                }
                let measure_index = structure::measure_at(&score.measures, segment.tick);
                for event in events.drain(..) {
                    if system_level {
                        // Posé au tick réel : deux repères d'une même mesure
                        // resteraient sinon sur le même temps, ce que
                        // LilyPond refuse.
                        let attached = if event.text.starts_with("\\mark ") {
                            // LilyPond attache `\mark` à la note suivante ;
                            // l'inventaire ancre le repère au début de sa
                            // mesure. Ranger le mark sur cette mesure garde
                            // le tick d'origine quand le segment est vide.
                            let mut anchored = event.clone();
                            anchored.tick = score.measures[measure_index].start_tick;
                            attach_mark(&mut pre_by_item, &mut post_by_item, &items, anchored)
                        } else {
                            attach_pre(&mut pre_by_item, &items, event.clone())
                        };
                        if !attached {
                            pre_by_measure[measure_index].push(event);
                        }
                    } else if event.text.starts_with("\\set Staff.midi") {
                        // Propriété de contexte (Notation §24.4.2) : elle doit
                        // précéder la note, sinon la nuance qui suit n'est plus
                        // un post-événement de cette note.
                        attach_pre(&mut pre_by_item, &items, event);
                    } else {
                        attach_post(&mut post_by_item, &items, event);
                    }
                }
            }
        }
    }

    // Marqueurs et sauts de reprise (`Measure::el()`) : MuseScore les range
    // dans la première partie, et LilyPond n'a qu'un `\mark` par instant.
    if voice == 0 {
        for measure in &score.measures {
            for mark in &measure.repeat_marks {
                let (plain, at_end) = match mark {
                    RepeatMark::Marker(marker) => (
                        if marker.text.trim().is_empty() {
                            marker_name(marker.kind).to_owned()
                        } else {
                            marker.text.trim().to_owned()
                        },
                        !marker.kind.is_start_marker(),
                    ),
                    RepeatMark::Jump(jump) => (
                        if jump.text.trim().is_empty() {
                            jump_name(jump.kind).to_owned()
                        } else {
                            jump.text.trim().to_owned()
                        },
                        true,
                    ),
                };
                if plain.trim().is_empty() {
                    continue;
                }
                let token = format!("\\mark {}", text::markup(&text::escape(&plain)));
                let _ = at_end;
                // L'inventaire ancre les marqueurs et sauts au tick de début
                // de mesure du `.mscx`. LilyPond attache `\mark` à la note
                // suivante : le poser avant la première note de cette mesure
                // garde le tick d'origine à la relecture.
                let event = Event::new(measure.start_tick, before::MARK, token);
                attach_mark(&mut pre_by_item, &mut post_by_item, &items, event);
            }
        }
    }

    // Spanners.
    for (spanner_index, spanner) in score.spanners.iter().enumerate() {
        if spanner.start.track.staff().index() != staff {
            continue;
        }
        let staff_level = crate::spanners::is_staff_level(&spanner.kind);
        let declared = spanner.start.track.voice() as usize;
        let target = if staff_level {
            0
        } else if has_voice(declared) {
            declared
        } else {
            0
        };
        if target != voice {
            continue;
        }
        // Un soufflet dont le départ et l'arrivée tombent sur le même silence
        // n'a pas de longueur : LilyPond le refuse (« crescendo non
        // terminé ») et il ne s'entend pas. On l'omet.
        if matches!(spanner.kind, SpannerType::Hairpin(_)) {
            let start = post_target(&items, spanner.start.tick);
            let end = post_target(&items, spanner.end.tick);
            if start.is_some() && start == end {
                if let Some(index) = start {
                    if items[index].chord_rest.is_rest() {
                        continue;
                    }
                }
            }
        }
        // `\ottava` est une propriété de contexte : elle doit précéder la
        // note à partir de laquelle elle s'applique, comme `\clef`/`\key`
        // (`lily/parser.yy`, `OTTAWA` / `ly/music-functions-init.ly`). Les
        // autres spanners (pédale, soufflet, liaison) s'attachent après la
        // note. Un `\ottava` placé après la note décale d'un tick la portée
        // relue et toutes les notes qu'elle couvre.
        let before = matches!(spanner.kind, SpannerType::Ottava(_));
        for event in crate::spanners::events(spanner, spanner_index + 1) {
            if before {
                attach_pre(&mut pre_by_item, &items, event);
            } else {
                attach_post(&mut post_by_item, &items, event);
            }
        }
    }

    // Tri des événements et écriture.
    for events in &mut pre_by_measure {
        events.sort_by_key(|event| (event.tick, event.order));
    }
    for events in &mut pre_by_item {
        events.sort_by_key(|event| (event.tick, event.order));
    }
    for events in &mut post_by_item {
        events.sort_by_key(|event| event.order);
    }

    let mut emitter = Emitter::new();
    if voice_count > 1 {
        emitter.line(&format!("\\voice{}", voice_name(voice)));
    }

    let mut item_index = 0usize;
    // Mesures couvertes par un `R` multi-mesures écrit plus haut : le modèle
    // les porte avec leur propre silence, mais LilyPond les jouerait deux fois.
    let mut multi_rest_left: u16 = 0;
    // Fin absolue d'un élément étiré au-delà de sa mesure : les mesures vides
    // qu'il couvre ne doivent pas être réécrites en `s` (§2.1.3, durée × N).
    let mut couvert_jusqu_a: Tick = Fraction::ZERO;
    for (measure_index, measure) in score.measures.iter().enumerate() {
        for token in structure.before_measure(measure_index) {
            emitter.structure(*token);
        }
        for event in &pre_by_measure[measure_index] {
            emitter.token(&event.text);
        }
        emitter.flush_line();

        // Un accord ou silence étiré (`ticks` > figure) couvre les mesures
        // suivantes. Le modèle les porte vides ; les réécrire en `s1` les
        // ferait jouer une seconde fois et décalerait la musique suivante.
        if multi_rest_left == 0 && measure.start_tick < couvert_jusqu_a {
            let fin = item_index
                + items[item_index..]
                    .iter()
                    .take_while(|item| item.measure == measure_index)
                    .count();
            if items[item_index..fin]
                .iter()
                .all(|item| item.chord_rest.is_rest())
            {
                item_index = fin;
                for token in structure.after_measure(measure_index) {
                    emitter.structure(*token);
                }
                continue;
            }
            couvert_jusqu_a = Fraction::ZERO;
        }

        // Le `R2.*N` précédent couvre la mesure suivante **si elle ne contient
        // que des silences** (cas du modèle MuseScore, qui porte un silence
        // de mesure sur chaque mesure couverte). Une mesure avec des notes
        // doit être écrite normalement : la source `.ly` peut placer un vrai
        // `R2*N` suivi d'une musique distincte, qu'il ne faut surtout pas
        // supprimer.
        if multi_rest_left > 0 {
            let fin = item_index
                + items[item_index..]
                    .iter()
                    .take_while(|item| item.measure == measure_index)
                    .count();
            let covered = items[item_index..fin]
                .iter()
                .all(|item| item.chord_rest.is_rest());
            // Une mesure vide pour cette voix n'a aucun silence à couvrir :
            // elle doit garder son propre `s1`, sinon le `R1*N` précédent
            // l'absorbe et la musique suivante arrive une mesure trop tôt
            // (cas `Sancta_Maria_KV_273`, §31).
            if covered && fin > item_index {
                multi_rest_left -= 1;
                item_index = fin;
                for token in structure.after_measure(measure_index) {
                    emitter.structure(*token);
                }
                continue;
            }
            // Musique réelle : le `R2.*N` ne couvre pas cette mesure.
            multi_rest_left = 0;
        }

        let bar_check = measure_plan[measure_index].bar_check;
        let mut cursor = measure.start_tick;
        let measure_items_start = item_index;
        let mut tuplets: Vec<OpenTuplet> = Vec::new();
        // `lily/timing-translator.cc:86-117` : `\partial` pose une
        // `measurePosition` négative, pas une durée à compléter. La dernière
        // mesure s'arrête donc à la dernière note écrite : ni le silence « gap
        // » que l'import MuseScore ajoute pour le curseur, ni un `s` de
        // remplissage ne doivent être gravés après elle (Notation Reference
        // §2.3.3).
        let pickup_final = measure_index + 1 == score.measures.len()
            && score
                .measures
                .first()
                .is_some_and(|first| first.len < first.nominal_len);

        // Silence multi-mesures : le marqueur est posé sur la première mesure
        // du groupe et les suivantes n'existent pas dans le modèle. On écrit
        // `R` avec le multiplicateur, à condition que la voix n'y ait que des
        // silences.
        let mut multi_rest_done = false;
        if let Some(count) = measure.multi_measure_rest.filter(|count| *count > 1) {
            let end_of_measure = item_index
                + items[item_index..]
                    .iter()
                    .take_while(|item| item.measure == measure_index)
                    .count();
            let all_rests = items[item_index..end_of_measure]
                .iter()
                .all(|item| item.chord_rest.is_rest());
            // Le champ `multi_measure_rest` est un plafond, pas une vérité :
            // quand la grille du modèle porte plusieurs mesures distinctes de
            // silence, chacune doit rester une mesure (`R1 | R1 | R1`), sinon
            // la relecture perd leurs frontières. On ne condense que le cas
            // d'une mesure réellement longue (§2.2.3).
            let presents =
                silences_present(&items, item_index, measure_index, score.measures.len());
            if all_rests && (measure.len > measure.nominal_len || presents <= 1) {
                // Le multiplicateur porte sur la mesure nominale : `R2.*30`
                // et non `R1*9/4*30` pour 30 mesures de 3/4 (comportement de
                // `musicxml2ly`).
                let len = if measure.nominal_len.is_positive() {
                    measure.nominal_len
                } else {
                    measure.len
                };
                if len.is_positive() {
                    let etendue = (measure.len / len).as_f64().round().max(1.0) as usize;
                    let reel = if presents > 1 { presents } else { etendue }.min(count as usize);
                    emitter.token(&format!("{}*{reel}", measure_rest_token(len)));
                    multi_rest_left = reel.saturating_sub(1) as u16;
                }
                item_index = end_of_measure;
                multi_rest_done = true;
            }
        }

        while item_index < items.len() && items[item_index].measure == measure_index {
            let item = &items[item_index];
            if pickup_final
                && item.chord_rest.rest_ref().is_some_and(|rest| rest.gap)
                && !items[item_index + 1..]
                    .iter()
                    .take_while(|later| later.measure == measure_index)
                    .any(|later| !later.chord_rest.rest_ref().is_some_and(|rest| rest.gap))
            {
                item_index += 1;
                continue;
            }
            let chain = match item.chord_rest.tuplet {
                Some(id) => tuplet_chain(score, id),
                None => Vec::new(),
            };
            close_tuplets_until(&chain, &mut tuplets, &mut emitter);
            if item.tick > cursor {
                emitter.token(&fill_rest(cursor, item.tick, measure));
            }
            for event in &pre_by_item[item_index] {
                emitter.token(&event.text);
            }
            open_tuplets(score, &chain, &mut tuplets, &mut emitter);

            let render_item = |index: usize, suppress_tremolo: bool, body: Option<Fraction>| {
                let entry = &items[index];
                let bare_measure_rest =
                    measure_plan[measure_index].set && entry.chord_rest.is_full_measure_rest();
                // Le `.ly` épelle la hauteur **sonnante** sous `\ottava`
                // (Notation Reference §1.3.3) : son décalage est ajouté à la
                // hauteur écrite du modèle. `pitch_name` calcule
                // `écrit = pitch − transposition`, le retrancher du paramètre
                // l'ajoute donc à l'orthographe (`chord::render`).
                let ottava = crate::ottava::shift_at(score, StaffId::from_index(staff), entry.tick);
                let transposition =
                    crate::pitch::written_transposition(transpose_at(score, staff, entry.tick))
                        - ottava;
                let mut token = if suppress_tremolo || body.is_some() || bare_measure_rest {
                    chord::render_inner(
                        score,
                        entry.chord_rest,
                        measure.len,
                        transposition,
                        suppress_tremolo,
                        body,
                        bare_measure_rest,
                    )
                } else {
                    chord::render(score, entry.chord_rest, measure.len, transposition)
                };
                for event in &post_by_item[index] {
                    if !token.is_empty() {
                        token.push(' ');
                    }
                    token.push_str(&event.text);
                }
                token
            };
            // Un trémolo à deux notes est une seule figure LilyPond
            // (`\repeat tremolo n { a b }`, Notation Reference §2.5.3) : les
            // deux accords du modèle en sont les deux voix du corps, pas deux
            // trémolos indépendants avec `:N`.
            let pair = two_note_tremolo_partner(&items, item_index);
            let line = if let Some((partner, count)) = pair {
                let repeats = tremolo_repeats(count);
                let body = (item.end_tick - item.tick) / Fraction::from_integer(i64::from(repeats));
                format!(
                    "\\repeat tremolo {repeats} {{ {} {} }}",
                    render_item(item_index, true, Some(body)),
                    render_item(partner, true, Some(body))
                )
            } else {
                render_item(item_index, false, None)
            };
            emitter.token(&line);

            // Le second accord du corps du trémolo est consommé avec le
            // premier : le curseur doit avancer jusqu'à sa fin, sinon un
            // silence de remplissage apparaîtrait entre les deux.
            cursor = pair
                .map(|(partner, _)| items[partner].end_tick)
                .unwrap_or(item.end_tick)
                .max(item.tick);
            couvert_jusqu_a = cursor;
            item_index += if pair.is_some() { 2 } else { 1 };
        }

        if multi_rest_done {
            // Rien : le silence multi-mesures couvre déjà la mesure.
        } else if item_index == measure_items_start {
            let len = if measure.len.is_positive() {
                measure.len
            } else {
                measure.nominal_len
            };
            if len.is_positive() {
                // Aucun élément dans cette voix : trou, non silence.
                emitter.token(&format!("s{}", length_token(len)));
            }
        } else if cursor < measure.end_tick() && !pickup_final {
            let end = measure.end_tick();
            if end > cursor {
                emitter.token(&fill_rest(cursor, end, measure));
            }
        }
        // Un n-olet ne franchit pas une barre de mesure dans MuseScore : tout
        // ce qui reste ouvert est fermé ici, même si le modèle lui donne un
        // tick de fin incohérent.
        close_tuplets_until(&[], &mut tuplets, &mut emitter);

        // La respiration grégorienne est un fait du modèle (`SegmentItem::
        // Breath`), pas du style de barre : une virgule peut accompagner une
        // barre `Tick` sans que toute barre `Tick` appelle une respiration.
        let chant_breath = matches!(
            &score.extensions.format,
            Some(scoretk_core::model::Extension::Gregorian(gregorian))
                if gregorian.derived_modern_view
                    && has_comma_breath(measure, staff, voice)
        );
        emitter.token(&bar_line_token(
            measure,
            measure_index + 1 == score.measures.len(),
            bar_check,
            chant_breath,
        ));
        emitter.flush_line();
        if voice == 0 && measure.line_break {
            // `\pageBreak` est la commande LilyPond pour un saut de page ;
            // `\break` ne termine que le système (`lily/parser.yy`).
            emitter.line(if measure.page_break {
                "\\pageBreak"
            } else {
                "\\break"
            });
        }
        for token in structure.after_measure(measure_index) {
            emitter.structure(*token);
        }
    }

    emitter.finish()
}

/// N-olet ouvert.
struct OpenTuplet {
    id: TupletId,
    /// Commande `\revert` à écrire à la fermeture, si le nombre est masqué ou
    /// affiché en fraction.
    revert: Option<&'static str>,
}

/// Ouvre les n-olets de la chaîne qui ne le sont pas encore.
fn open_tuplets(
    score: &Score,
    chain: &[TupletId],
    open: &mut Vec<OpenTuplet>,
    emitter: &mut Emitter,
) {
    for tuplet_id in chain {
        if open.iter().any(|entry| entry.id == *tuplet_id) {
            continue;
        }
        let tuplet = score.tuplet(*tuplet_id);
        let (actual, normal) = chord::tuplet_ratio(tuplet);
        // L'affichage du nombre n'a pas de syntaxe propre dans `\tuplet` :
        // on l'encode par les propriétés de `TupletNumber`, que la lecture
        // reconnaît (`docs/agents/lilypond.md`).
        let revert = match tuplet.number_type {
            scoretk_core::model::TupletNumberType::Number => None,
            scoretk_core::model::TupletNumberType::Ratio => {
                emitter.line("\\override TupletNumber.text = #tuplet-number::calc-fraction-text");
                Some("\\revert TupletNumber.text")
            }
            scoretk_core::model::TupletNumberType::None => {
                emitter.line("\\override TupletNumber.stencil = ##f");
                Some("\\revert TupletNumber.stencil")
            }
        };
        emitter.line(&format!("\\tuplet {actual}/{normal} {{"));
        emitter.depth += 1;
        open.push(OpenTuplet {
            id: *tuplet_id,
            revert,
        });
    }
}

/// Ferme les n-olets ouverts qui ne contiennent pas la chaîne donnée.
fn close_tuplets_until(chain: &[TupletId], open: &mut Vec<OpenTuplet>, emitter: &mut Emitter) {
    while let Some(entry) = open.last() {
        if chain.contains(&entry.id) {
            break;
        }
        let entry = open.pop().expect("n-olet ouvert");
        emitter.depth = emitter.depth.saturating_sub(1);
        emitter.line("}");
        if let Some(revert) = entry.revert {
            emitter.line(revert);
        }
    }
}

/// Chaîne des n-olets d'un accord, du plus externe au plus interne.
fn tuplet_chain(score: &Score, id: TupletId) -> Vec<TupletId> {
    let mut chain = Vec::new();
    let mut current = Some(id);
    let mut guard = 0;
    while let Some(tuplet_id) = current {
        chain.push(tuplet_id);
        current = score.tuplet(tuplet_id).parent;
        guard += 1;
        if guard > 8 {
            break;
        }
    }
    chain.reverse();
    chain
}

/// Remplit un trou par un silence invisible de la bonne longueur.
///
/// Le modèle MuseScore ne note pas toujours les silences de ses voix : le
/// trou n'est pas un silence affiché. `s` (spacer) occupe le temps sans rien
/// dessiner, et la lecture le reconnaît (`Rest::visible = false`), alors que
/// `r` créerait un silence absent du fichier d'origine.
fn fill_rest(start: Tick, end: Tick, _measure: &Measure) -> String {
    let len = end - start;
    if len <= Fraction::ZERO {
        return String::new();
    }
    format!("s{}", length_token(len))
}

/// Vrai si la mesure porte une respiration `Comma` sur la voix écrite.
fn has_comma_breath(measure: &Measure, staff: usize, voice: usize) -> bool {
    measure.segments.iter().any(|segment| {
        segment.iter_elements().any(|(track, element)| {
            track.staff().index() == staff
                && track.voice() as usize == voice
                && matches!(
                    element,
                    SegmentItem::Breath(breath) if breath.kind == BreathType::Comma
                )
        })
    })
}

/// Barre de fin de mesure.
///
/// Le contrôle de mesure (`|`) est omis quand l'indication de mesure de la
/// portée ne correspond pas à la longueur réelle de la mesure : c'est le cas
/// des indications locales de MuseScore, où une portée en 3/4 partage une
/// mesure de 9/8 avec les autres. LilyPond signalerait alors un échec de
/// contrôle à chaque barre sans que la musique soit fausse.
///
/// Notation Reference §1.2.5 "Bar lines" : les barres `Tick` et `Short` ont
/// des glyphes standard, respectivement `\bar "'"` et `\bar ","` (« Ticks
/// and short bar lines are also available »). `\defineBarLine` n'est pas
/// nécessaire, et le lecteur tiers retrouve ces deux styles.
fn bar_line_token(measure: &Measure, last: bool, bar_check: bool, breath: bool) -> String {
    let explicit = match measure.end_bar_line {
        BarLineType::End => Some("\\bar \"|.\""),
        BarLineType::Double => Some("\\bar \"||\""),
        BarLineType::Dotted | BarLineType::DoubleDotted => Some("\\bar \";\""),
        BarLineType::Tick => Some("\\bar \"'\""),
        BarLineType::Short => Some("\\bar \",\""),
        _ => None,
    };
    if let Some(token) = explicit {
        return if breath {
            format!("\\breathe {token}")
        } else {
            token.to_owned()
        };
    }
    if breath {
        // Notation Reference §3.2 : `\breathe` pose une virgule sur la
        // barre. Une divisio minima/minor grégorienne appelle une respiration
        // (`Gabc.tex:812-820`, gabctk `Barre.abc`), pas une barre métrique.
        return format!("\\breathe {}", if bar_check { "|" } else { "" })
            .trim_end()
            .to_owned();
    }
    if last {
        return "\\bar \"|.\"".to_owned();
    }
    if bar_check {
        "|".to_owned()
    } else {
        String::new()
    }
}

/// Vrai si la portée a déjà une clef au début de la première mesure.
///
/// `read302` y place un segment `HeaderClef` ; `read4xx` laisse la clef par
/// défaut dans [`scoretk_core::model::Staff::default_clef`].
fn has_initial_clef(score: &Score, staff: usize) -> bool {
    let Some(first) = score.measures.first() else {
        return false;
    };
    first.segments.iter().any(|segment| {
        segment.tick == first.start_tick
            && segment.kind.is_clef_type()
            && segment.iter_elements().any(|(track, item)| {
                track.staff().index() == staff
                    && matches!(item, scoretk_core::model::SegmentItem::Clef(_))
            })
    })
}

/// Décision de contrôle de mesure et de `Timing.measureLength`.
struct MeasurePlan {
    /// Poser `\set Timing.measureLength`.
    set: bool,
    /// Écrire la barre de contrôle `|`.
    bar_check: bool,
}

/// `\numericTimeSignature` or `\defaultTimeSignature` to write before a
/// `\time`, when the style in force would not print the model's symbol. Only
/// 4/4 and 2/2 depend on it: LilyPond's default style `C` prints them as C and
/// cut C (`scm/lily/time-signature-settings.scm`).
fn time_style_command(
    time: &scoretk_core::model::TimeSig,
    numeric: &mut bool,
) -> Option<&'static str> {
    use scoretk_core::model::TimeSigType;
    let wanted = match (time.numerator, time.denominator, time.kind) {
        (4, 4, TimeSigType::Normal) | (2, 2, TimeSigType::Normal) => true,
        (4, 4, TimeSigType::FourFour) | (2, 2, TimeSigType::AllaBreve) => false,
        _ => return None,
    };
    if *numeric == wanted {
        return None;
    }
    *numeric = wanted;
    Some(if wanted {
        "\\numericTimeSignature "
    } else {
        "\\defaultTimeSignature "
    })
}

/// Planifie la longueur de chaque mesure pour une voix.
///
/// LilyPond garde `Timing.measureLength` d'une mesure à l'autre ; une mesure
/// irrégulière (3/4 sous un 4/4 hérité, sans `<TimeSig>`) doit donc le poser,
/// puis une mesure régulière suivante doit le restaurer. La première levée
/// est exclue : `\partial` s'en charge pour la voix 0, et les autres voix
/// reçoivent un `measureLength` explicite si leur première mesure est plus
/// courte.
fn measure_length_plan(score: &Score, staff: usize, voice: usize) -> Vec<MeasurePlan> {
    let mut meter = Fraction::ONE;
    let mut current = Fraction::ONE;
    let mut plan = Vec::with_capacity(score.measures.len());
    for (index, measure) in score.measures.iter().enumerate() {
        let time = measure
            .segments
            .iter()
            .flat_map(|segment| segment.iter_elements())
            .filter(|(track, _)| track.staff().index() == staff)
            .filter_map(|(_, item)| match item {
                scoretk_core::model::SegmentItem::TimeSig(time) if time.is_valid() => Some(time),
                _ => None,
            })
            .last();
        // Une mesure irrégulière qui ne contient qu'un silence de mesure
        // entière est écrite `R1` sous `measureLength = #len` (§2.2.3), et non
        // `R1*N` : ce dernier étalerait le silence sur N mesures nominales et
        // ferait perdre la mesure longue du modèle à la relecture. En revanche,
        // un vrai silence condensé couvre déjà `N` mesures nominales avec
        // `R1*N` : figer `measureLength` sur `#N/1` le ferait sonner N fois
        // trop long. Les mesures successives de silence conservent leurs
        // frontières (`R1 | R1`) et ne sont pas condensées.
        let condensed_multi_rest = measure
            .multi_measure_rest
            .filter(|count| *count > 1)
            .is_some_and(|count| {
                measure.nominal_len.is_positive()
                    && measure.len == measure.nominal_len * Fraction::from_integer(i64::from(count))
            });
        let written_len = if condensed_multi_rest {
            measure.nominal_len
        } else {
            measure.len
        };
        let mut expected = current;
        if let Some(time) = time {
            meter = time.measure_len();
            expected = meter;
            // L'événement `\time` de cette mesure pose déjà `measureLength`
            // quand l'indication locale diffère de la longueur réelle.
            if time.measure_len() != written_len && written_len.is_positive() {
                expected = written_len;
            }
        }
        let partial = voice == 0
            && index == 0
            && measure.len.is_positive()
            && measure.len < measure.nominal_len;
        if partial {
            expected = written_len;
        }
        let set = written_len.is_positive() && expected != written_len;
        if set {
            expected = written_len;
        }
        let bar_check = !written_len.is_positive() || expected == written_len;
        plan.push(MeasurePlan { set, bar_check });

        current = if partial {
            // `\partial` ne vaut que pour la première mesure : LilyPond
            // restaure ensuite la longueur de la métrique.
            meter
        } else {
            expected
        };
    }
    plan
}

/// Durée réelle d'un accord ou silence, n-olets et durée explicite compris.
///
/// `ChordRest::ticks_in_measure` ne renvoie que la durée notée : dans un
/// n-olet, la durée consommée est divisée par le ratio du n-olet (ou des
/// n-olets imbriqués), comme `DurationElement::actualTicks()`.
fn item_ticks(score: &Score, chord_rest: &ChordRest, measure_len: Fraction) -> Fraction {
    let mut length = if chord_rest.is_full_measure_rest() {
        measure_len
    } else {
        chord_rest
            .ticks
            .unwrap_or_else(|| chord_rest.ticks_in_measure(measure_len))
    };
    if let Some(id) = chord_rest.tuplet {
        for tuplet_id in tuplet_chain(score, id) {
            let ratio = score.tuplet(tuplet_id).ratio;
            if ratio.is_positive() {
                length /= ratio;
            }
        }
    }
    length
}

/// Accords et silences d'une voix, dans l'ordre.
fn collect_items(score: &Score, staff: usize, voice: usize) -> Vec<Item<'_>> {
    let track = Track::new(StaffId::from_index(staff), voice as u8);
    let mut items = Vec::new();
    for (measure_index, measure) in score.measures.iter().enumerate() {
        let mut last_tick: Option<Tick> = None;
        for segment in &measure.segments {
            let Some(chord_rest) = segment.chord_rest(track) else {
                continue;
            };
            if last_tick == Some(segment.tick) {
                continue;
            }
            last_tick = Some(segment.tick);
            let length = item_ticks(score, chord_rest, measure.len);
            items.push(Item {
                measure: measure_index,
                tick: segment.tick,
                end_tick: segment.tick + length,
                chord_rest,
            });
        }
    }
    items
}

/// Rattache un événement « après la note » à la dernière note au plus tard au
/// tick de l'événement.
/// Voisin immédiat d'un accord ouvrant un trémolo à deux notes.
///
/// MuseScore marque le premier accord `TremoloKind::Start` avec
/// `tremolo_two_chord` et synthétise le `Stop` sur l'accord suivant ; LilyPond
/// attend les deux dans le même `\repeat tremolo`.
fn two_note_tremolo_partner(items: &[Item<'_>], index: usize) -> Option<(usize, u8)> {
    use scoretk_core::model::{ChordRestKind, TremoloKind};
    let current = match &items.get(index)?.chord_rest.kind {
        // `tremolo_two_chord` est posé par MuseScore 4 sur le premier accord ;
        // notre lecteur ne le reconstruit pas, mais `Start`/`Stop` suffisent.
        ChordRestKind::Chord(chord) => chord.tremolo?,
        _ => return None,
    };
    if current.kind != TremoloKind::Start {
        return None;
    }
    let partner = items.get(index + 1)?;
    if partner.measure != items[index].measure {
        return None;
    }
    match &partner.chord_rest.kind {
        ChordRestKind::Chord(chord)
            if chord.tremolo.is_some_and(|t| t.kind == TremoloKind::Stop) =>
        {
            Some((index + 1, current.count))
        }
        _ => None,
    }
}

/// Nombre de reprises LilyPond pour `count` barres MuseScore : `c32` (3) donne
/// `\repeat tremolo 4`, dont le corps en croches doubles vaut une blanche.
fn tremolo_repeats(count: u8) -> u8 {
    1u8 << count.clamp(1, 4).saturating_sub(1)
}

fn attach_post(post_by_item: &mut [Vec<Event>], items: &[Item<'_>], event: Event) {
    if let Some(index) = post_target(items, event.tick) {
        post_by_item[index].push(event);
    }
}

/// Nom affichable d'un marqueur quand le fichier n'en donne pas.
fn marker_name(kind: MarkerType) -> &'static str {
    match kind {
        MarkerType::Segno | MarkerType::VarSegno => "Segno",
        MarkerType::Coda | MarkerType::VarCoda => "Coda",
        MarkerType::Codetta => "Codetta",
        MarkerType::Fine => "Fine",
        MarkerType::ToCoda | MarkerType::ToCodaSym => "To Coda",
        MarkerType::DaCoda => "Da Coda",
        MarkerType::DaDoubleCoda => "Da Double Coda",
        MarkerType::User => "",
    }
}

/// Nom affichable d'un saut quand le fichier n'en donne pas.
fn jump_name(kind: JumpType) -> &'static str {
    match kind {
        JumpType::Dc => "D.C.",
        JumpType::DcAlFine => "D.C. al Fine",
        JumpType::DcAlCoda => "D.C. al Coda",
        JumpType::DsAlCoda => "D.S. al Coda",
        JumpType::DsAlFine => "D.S. al Fine",
        JumpType::Ds => "D.S.",
        JumpType::DcAlDoubleCoda => "D.C. al Double Coda",
        JumpType::DsAlDoubleCoda => "D.S. al Double Coda",
        JumpType::Dss => "D.S.S.",
        JumpType::DssAlCoda => "D.S.S. al Coda",
        JumpType::DssAlDoubleCoda => "D.S.S. al Double Coda",
        JumpType::DssAlFine => "D.S.S. al Fine",
        JumpType::User => "",
    }
}

/// Rattache un repère de répétition (`\mark`).
///
/// LilyPond n'accepte qu'un seul repère par instant : un repère identique est
/// ignoré, un repère différent au même endroit devient un `\markup` au-dessus
/// de la note.
fn attach_mark(
    pre_by_item: &mut [Vec<Event>],
    post_by_item: &mut [Vec<Event>],
    items: &[Item<'_>],
    event: Event,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let index = items
        .partition_point(|item| item.tick < event.tick)
        .min(items.len() - 1);
    if let Some(existing) = pre_by_item[index]
        .iter()
        .find(|existing| existing.order == before::MARK)
    {
        if existing.text == event.text {
            return true;
        }
        let markup = event.text.trim_start_matches("\\mark ").to_owned();
        post_by_item[index].push(Event::new(
            event.tick,
            crate::event::after::TEXT,
            format!("^{markup}"),
        ));
        return true;
    }
    pre_by_item[index].push(event);
    true
}

/// Rattache un événement « avant la note » à la première note au tick de
/// l'événement ou, à défaut, à la suivante. Renvoie faux s'il n'y a aucune
/// note.
fn attach_pre(pre_by_item: &mut [Vec<Event>], items: &[Item<'_>], event: Event) -> bool {
    let position = items.partition_point(|item| item.tick < event.tick);
    let Some(index) = items.get(position).map(|_| position).or_else(|| {
        if items.is_empty() {
            None
        } else {
            Some(items.len() - 1)
        }
    }) else {
        return false;
    };
    pre_by_item[index].push(event);
    true
}

/// Indice de la note à laquelle s'attache un événement au tick donné : la
/// dernière note au plus tard à ce tick.
fn post_target(items: &[Item<'_>], tick: Tick) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    Some(
        items
            .partition_point(|item| item.tick <= tick)
            .saturating_sub(1),
    )
}

/// Transposition de l'instrument en vigueur à un tick.
pub(crate) fn transpose_at(score: &Score, staff: usize, tick: Tick) -> i32 {
    let Some(staff_data) = score.staves.get(staff) else {
        return 0;
    };
    let part = score.part(staff_data.part);
    part.instrument_at(tick)
        .transpose
        .map_or(0, |transpose| transpose.chromatic)
}

/// Vrai si une voix contient au moins un accord ou un silence.
pub(crate) fn voice_has_content(score: &Score, staff: usize, voice: usize) -> bool {
    let track = Track::new(StaffId::from_index(staff), voice as u8);
    score.measures.iter().any(|measure| {
        measure
            .segments
            .iter()
            .any(|segment| segment.chord_rest(track).is_some())
    })
}

/// Construit le texte d'une variable de voix, avec indentation.
///
/// Les jetons d'une mesure s'accumulent sur une ligne, coupée à 78 colonnes ;
/// les commandes de structure (`\repeat`, `\alternative`) et les n-olets
/// forcent une ligne à eux.
struct Emitter {
    out: String,
    depth: usize,
    line: String,
}

/// Largeur visée pour les lignes de musique.
const LINE_WIDTH: usize = 78;

impl Emitter {
    fn new() -> Self {
        Self {
            out: String::new(),
            depth: 0,
            line: String::new(),
        }
    }

    /// Indentation d'une ligne au niveau courant.
    fn indent(&self) -> String {
        "  ".repeat(self.depth + 1)
    }

    /// Ajoute un jeton à la ligne courante, en coupant si elle devient trop
    /// longue.
    fn token(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let width = self.indent().len() + self.line.len() + 1 + text.len();
        if !self.line.is_empty() && width > LINE_WIDTH {
            self.flush_line();
        }
        if !self.line.is_empty() {
            self.line.push(' ');
        }
        self.line.push_str(text);
    }

    /// Termine la ligne courante.
    fn flush_line(&mut self) {
        if self.line.is_empty() {
            return;
        }
        for _ in 0..self.depth + 1 {
            self.out.push_str("  ");
        }
        self.out.push_str(&self.line);
        self.out.push('\n');
        self.line.clear();
    }

    /// Écrit une ligne complète, après avoir terminé la ligne courante.
    fn line(&mut self, text: &str) {
        self.flush_line();
        if text.is_empty() {
            return;
        }
        for _ in 0..=self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// Écrit un jeton de structure et ajuste l'indentation.
    fn structure(&mut self, token: StructToken) {
        match token {
            StructToken::OpenRepeat(plays) => {
                self.line(&format!("\\repeat volta {plays} {{"));
                self.depth += 1;
            }
            StructToken::CloseRepeatBody | StructToken::CloseEnding => {
                self.depth = self.depth.saturating_sub(1);
                self.line("}");
            }
            StructToken::OpenAlternative => {
                self.line("\\alternative {");
                self.depth += 1;
            }
            StructToken::OpenEnding => {
                self.line("{");
                self.depth += 1;
            }
            StructToken::CloseAlternative => {
                self.depth = self.depth.saturating_sub(1);
                self.line("}");
            }
        }
    }

    fn finish(mut self) -> String {
        self.flush_line();
        self.out
    }
}

/// Étiquette à imprimer devant un couplet (`\set stanza`).
///
/// Le rang du couplet ne donne qu'un numéro par défaut : le modèle porte dans
/// `Lyrics::stanza` le libellé réel de la source (`"1."`, `"R."`), qui doit
/// être réécrit tel quel sous peine de transformer un refrain en numéro.
pub(crate) fn verse_stanza(
    score: &Score,
    staff: usize,
    voice: usize,
    verse: usize,
) -> Option<String> {
    collect_items(score, staff, voice)
        .into_iter()
        .flat_map(|item| item.chord_rest.lyrics.iter())
        .find(|lyrics| lyrics.verse == verse)
        .and_then(|lyrics| lyrics.stanza.clone())
}

/// Paroles d'une voix, par couplet.
///
/// Renvoie une entrée `(couplet, syllabes)` par couplet, dans l'ordre des
/// numéros. Chaque accord sans syllabe pour un couplet donne `\skip 1`, pour
/// que `\lyricsto` reste aligné ; les silences sont ignorés, LilyPond les
/// saute de lui-même.
pub(crate) fn lyrics_verses(
    score: &Score,
    staff: usize,
    voice: usize,
) -> BTreeMap<usize, Vec<String>> {
    let items = collect_items(score, staff, voice);
    let mut verses: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for item in &items {
        for lyrics in &item.chord_rest.lyrics {
            verses.entry(lyrics.verse).or_default();
        }
    }
    if verses.is_empty() {
        return verses;
    }
    let chords: Vec<&Item<'_>> = items
        .iter()
        .filter(|item| item.chord_rest.is_chord())
        // `\lyricsto` ne place pas de syllabe sur la continuation d'une
        // liaison : un jeton de plus décalerait toute la suite et ferait
        // signaler des traits d'union sans suite.
        .filter(|item| !is_tied_continuation(score, item.chord_rest))
        .collect();
    for (verse, syllables) in &mut verses {
        // Un même `\lyricsto` peut contenir plusieurs `\set stanza` (par
        // exemple un refrain « R. » après un couplet « 1. ») : la première
        // étiquette ouvre la ligne, les suivantes changent le numéro imprimé
        // en cours de ligne (`lily/stanza-number-engraver.cc`).
        let mut current = verse_stanza(score, staff, voice, *verse);
        let entries: Vec<Option<&scoretk_core::model::Lyrics>> = chords
            .iter()
            .map(|item| {
                item.chord_rest
                    .lyrics
                    .iter()
                    .find(|lyrics| lyrics.verse == *verse)
            })
            .collect();
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                Some(lyrics) => {
                    if let Some(label) = lyrics.stanza.as_deref() {
                        if Some(label) != current.as_deref() {
                            syllables.push(format!("\\set stanza = \"{}\"", text::escape(label)));
                            current = Some(label.to_owned());
                        }
                    }
                    // Le trait d'union LilyPond porte la syllabicité : `\mot --`
                    // est `Begin`/`Middle`, et le syllabe qui suit (même après
                    // des `\skip`) devient `Middle`/`End`. La prochaine syllabe
                    // peut être à plusieurs accords d'ici quand le chant étend
                    // une syllabe sur un mélisme : chercher plus loin que
                    // l'accord immédiatement suivant perdait le `--` et la
                    // relecture renvoyait `Single` (Notation Reference
                    // §2.1.2 "Lyrics hyphens").
                    let has_next = entries[index + 1..].iter().any(Option::is_some);
                    syllables.push(syllable(lyrics, has_next));
                }
                None => syllables.push("\\skip 1".to_owned()),
            }
        }
    }
    verses
}

/// Vrai si toutes les notes de l'accord prolongent une liaison venue d'avant.
fn is_tied_continuation(score: &Score, chord_rest: &ChordRest) -> bool {
    let Some(chord) = chord_rest.chord_ref() else {
        return false;
    };
    !chord.notes.is_empty()
        && chord
            .notes
            .iter()
            .all(|note| score.note(*note).tie_back.is_some())
}

/// Syllabe LilyPond d'une entrée de paroles.
fn syllable(lyrics: &scoretk_core::model::Lyrics, has_next: bool) -> String {
    let escaped = text::escape(&lyrics.text);
    // Un mot de paroles ne contient ni blanc ni chiffre : les deux classes du
    // lexer (`lily/lexer.ll`, état `<lyrics>`, première règle du mot) excluent
    // `0-9`, et Notation Reference §9.1.2 précise qu'un chiffre termine un mot.
    // Une syllabe qui en porte un (« Ah ! » après lecture de `Ah_!`, ou « 7 »)
    // s'écrit entre guillemets : sinon la relecture la couperait en plusieurs
    // syllabes, ou LilyPond prendrait le chiffre pour une durée et refuserait
    // le fichier.
    let mut caracteres = lyrics.text.chars();
    let mot_nu = caracteres.next().is_some_and(|c| {
        !c.is_whitespace()
            && !c.is_ascii_digit()
            && !matches!(
                c,
                '|' | '*' | '.' | '=' | '$' | '#' | '{' | '}' | '"' | '\\'
            )
    }) && caracteres.all(|c| {
        !c.is_whitespace()
            && !c.is_ascii_digit()
            && !matches!(c, '$' | '#' | '{' | '}' | '"' | '\\')
    });
    let mut text_value = if !mot_nu {
        format!("\"{escaped}\"")
    } else {
        escaped
    };
    match lyrics.syllabic {
        scoretk_core::model::LyricsSyllabic::Begin
        | scoretk_core::model::LyricsSyllabic::Middle
            if has_next =>
        {
            text_value.push_str(" --");
        }
        scoretk_core::model::LyricsSyllabic::Single
        | scoretk_core::model::LyricsSyllabic::End
        | scoretk_core::model::LyricsSyllabic::Begin
        | scoretk_core::model::LyricsSyllabic::Middle => {}
    }
    if lyrics.melisma.is_some() {
        text_value.push_str(" __");
    }
    text_value
}

/// Nom de voix LilyPond (`One`, `Two`…).
pub(crate) fn voice_name(voice: usize) -> &'static str {
    match voice {
        0 => "One",
        1 => "Two",
        2 => "Three",
        _ => "Four",
    }
}

/// Nombre de voix écrites pour une portée.
pub(crate) fn written_voices(score: &Score, staff: usize) -> usize {
    let mut count = 1;
    for voice in 1..VOICES {
        if voice_has_content(score, staff, voice) {
            count = voice + 1;
        }
    }
    count
}

/// Numéral anglais utilisé dans les noms de variables (`One`, `Two`…).
///
/// Un identifiant LilyPond ne peut pas contenir de chiffre : au-delà de dix,
/// on épelle chaque chiffre du numéro (`staffOneZero` pour la onzième portée)
/// au lieu de retomber sur `staff11`, que le parseur lit comme `staff` suivi
/// d'un entier (erreur de syntaxe, toute la partition est perdue).
fn number_word(index: usize) -> String {
    const WORDS: [&str; 10] = [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
    ];
    if let Some(word) = WORDS.get(index) {
        return (*word).to_owned();
    }
    const DIGITS: [&str; 10] = [
        "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
    ];
    (index + 1)
        .to_string()
        .bytes()
        .map(|digit| DIGITS[(digit - b'0') as usize])
        .collect()
}

/// Nom de variable d'une portée (`staffOne`, `staffTwo`…).
pub(crate) fn staff_variable(staff: usize) -> String {
    format!("staff{}", number_word(staff))
}

/// Nom de variable d'une voix (`staffOneVoiceTwo`…).
///
/// La même chaîne sert de `\new Voice = "…"` et de cible à `\lyricsto`.
pub(crate) fn voice_variable(staff: usize, voice: usize) -> String {
    format!("staff{}Voice{}", number_word(staff), number_word(voice))
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::{
        Chord, ChordRest, ChordRestKind, Duration, Lyrics, LyricsSyllabic, Measure, Note, Part,
        Segment, SegmentItem, SegmentType, TimeSig, Track, Tuplet,
    };

    fn score_avec_deux_voix() -> Score {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff(part);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::new(staff, 0),
            SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
        );
        segment.set_element(
            Track::new(staff, 1),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        score.add_measure(measure);
        score
    }

    #[test]
    fn voix_ecrites() {
        let score = score_avec_deux_voix();
        // La voix 1 porte un silence de mesure entière : c'est un contenu
        // explicite, donc une voix écrite.
        assert_eq!(written_voices(&score, 0), 2);
    }

    #[test]
    fn noms_de_voix() {
        assert_eq!(voice_name(0), "One");
        assert_eq!(voice_name(1), "Two");
        assert_eq!(voice_name(3), "Four");
    }

    #[test]
    fn remplissage_des_mesures() {
        let measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
        assert_eq!(fill_rest(Fraction::ZERO, Fraction::ONE, &measure), "s1");
        assert_eq!(fill_rest(Fraction::ZERO, Fraction::QUARTER, &measure), "s4");
        assert_eq!(fill_rest(Fraction::ONE, Fraction::ONE, &measure), "");
    }

    #[test]
    fn duree_reelle_dun_n_olet() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff(part);
        let tuplet = score.add_tuplet(Tuplet::new(
            Fraction::new(3, 2),
            Fraction::QUARTER,
            Fraction::ZERO,
            Fraction::new(1, 2),
        ));
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
        for index in 0..3 {
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index, 6), 1);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            chord_rest.tuplet = Some(tuplet);
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);

        let items = collect_items(&score, 0, 0);
        assert_eq!(items.len(), 3);
        // Les trois noires du triolet durent 1/6 chacune, pas 1/4.
        assert_eq!(items[2].end_tick, Fraction::new(1, 2));
    }

    /// Une première mesure raccourcie par `\partial` ne doit pas poser
    /// `Timing.measureLength` sur le `\\time` : LilyPond garderait cette
    /// longueur pour toutes les mesures suivantes.
    #[test]
    fn mesure_partielle_ne_fixe_pas_measure_length() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Choeur", "Ch."));
        score.add_staff(part);
        let mut first = Measure::new(0, Fraction::ZERO, Fraction::new(3, 2));
        first.nominal_len = Fraction::new(3, 2);
        first.len = Fraction::new(1, 8);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::TimeSig(scoretk_core::model::TimeSig::new(6, 4)),
        );
        first.add_segment(segment);
        score.add_measure(first);
        let mut second = Measure::new(1, Fraction::new(3, 2), Fraction::new(3, 2));
        second.nominal_len = Fraction::new(3, 2);
        score.add_measure(second);
        let structure = crate::structure::Structure {
            before: vec![Vec::new(); 2],
            after: vec![Vec::new(); 2],
        };
        let body = render_body(&score, &structure, 0, 0, 1);
        assert!(
            !body.contains("measureLength"),
            "la mesure partielle ne doit pas figer measureLength : {}",
            body
        );
    }

    /// Avec une levée, la dernière mesure reste incomplète dans le `.ly`
    /// source : LilyPond n'ajoute aucun silence après la dernière note
    /// (Notation Reference §2.3.3). Le remplissage de trou ne doit donc pas
    /// écrire un `r4` synthétique en fin de partition.
    #[test]
    fn derniere_mesure_incomplete_sans_silence_invente() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Choeur", "Ch."));
        let staff = score.add_staff(part);
        let mut first = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
        first.nominal_len = Fraction::new(3, 4);
        let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
        time.set_element(
            Track::new(staff, 0),
            SegmentItem::TimeSig(TimeSig::new(3, 4)),
        );
        first.add_segment(time);
        let note = score.add_note(Note::new(72, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut pickup = ChordRest::chord(Duration::quarter());
        pickup.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(pickup));
        first.add_segment(segment);
        score.add_measure(first);

        let mut last = Measure::new(1, Fraction::new(1, 4), Fraction::new(3, 4));
        last.nominal_len = Fraction::new(3, 4);
        let note = score.add_note(Note::new(76, 18));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut half = ChordRest::chord(Duration::half());
        half.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(half));
        last.add_segment(segment);
        // `scoretk-core::gap_rests::fill` (appelé par l'import MuseScore) pose
        // un silence « gap » pour porter le curseur d'export jusqu'à la fin de
        // la mesure : c'est ce silence que le writer réécrit en `r4`.
        let mut gap = ChordRest::rest(Duration::quarter());
        gap.kind = ChordRestKind::Rest(scoretk_core::model::Rest {
            gap: true,
            ..scoretk_core::model::Rest::default()
        });
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 2), 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(gap));
        last.add_segment(segment);
        score.add_measure(last);

        let structure = crate::structure::Structure {
            before: vec![Vec::new(); 2],
            after: vec![Vec::new(); 2],
        };
        let body = render_body(&score, &structure, 0, 0, 1);
        assert!(body.contains("\\partial 4"), "{body}");
        assert!(body.contains("e'2"), "{body}");
        assert!(
            !body.contains("r4"),
            "la dernière mesure incomplète ne doit pas être comblée : {body}"
        );
    }

    /// Un silence multi-mesures condense `N` mesures nominales dans
    /// `measure.len`. Le multiplicateur `R1*N` porte sur la mesure nominale
    /// (`voice.rs`, écriture du silence) : poser
    /// `Timing.measureLength = #N/1` ferait sonner chaque `R1` N fois plus
    /// long. Référence : Notation Reference §2.2.3, `R1` suit la mesure
    /// courante.
    #[test]
    fn silence_multi_mesures_ne_fixe_pas_measure_length() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Voix", "Vx."));
        score.add_staff(part);
        let nominal = Fraction::ONE; // 4/4
        let mut measure = Measure::new(0, Fraction::ZERO, nominal * Fraction::from_integer(2));
        measure.nominal_len = nominal;
        measure.multi_measure_rest = Some(2);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            Track::from_raw(0),
            SegmentItem::ChordRest(ChordRest::full_measure_rest()),
        );
        measure.add_segment(segment);
        score.add_measure(measure);

        let plan = measure_length_plan(&score, 0, 0);
        assert!(
            !plan[0].set,
            "R1*2 sous 4/4 ne doit pas figer measureLength sur #2/1"
        );
        assert!(plan[0].bar_check);
        let structure = crate::structure::Structure {
            before: vec![Vec::new(); 1],
            after: vec![Vec::new(); 1],
        };
        let body = render_body(&score, &structure, 0, 0, 1);
        assert!(!body.contains("measureLength"), "{body}");
        assert!(body.contains("R1*2"), "{body}");
    }

    #[test]
    fn mesures_irregulieres_avec_measure_length() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        score.add_staff(part);
        for (index, len) in [Fraction::ONE, Fraction::new(3, 4), Fraction::ONE]
            .into_iter()
            .enumerate()
        {
            score.add_measure(Measure::new(index, Fraction::ZERO, len));
        }

        let plan = measure_length_plan(&score, 0, 0);
        assert!(!plan[0].set);
        assert!(plan[1].set);
        // La mesure régulière suivante restaure la métrique héritée.
        assert!(plan[2].set);
        assert!(plan.iter().all(|measure| measure.bar_check));
    }

    /// Notation Reference §9.1.2 (Entering lyrics) : « A word or syllable of
    /// lyrics begins with an alphabetic character » (plus `_ ? ! : '` et les
    /// caractères > 127). `lily/lexer.ll`, état `<lyrics>`, place les règles
    /// `FRACTION`/`UNSIGNED` avant celle du mot (et les deux classes du mot
    /// excluent `0-9`) : un chiffre, même en fin de syllabe, est lu comme une
    /// durée et LilyPond refuse le fichier (« this is not a duration »). Les
    /// guillemets en font une chaîne, comme pour un mot contenant un blanc.
    #[test]
    fn syllabe_commencant_par_un_chiffre_entre_guillemets() {
        let numerique = Lyrics::new(0, LyricsSyllabic::Single, "7");
        assert_eq!(syllable(&numerique, false), "\"7\"");
        let fraction = Lyrics::new(0, LyricsSyllabic::Single, "1/2");
        assert_eq!(syllable(&fraction, false), "\"1/2\"");
        // Cas non concerné : un mot ordinaire reste nu.
        let mot = Lyrics::new(0, LyricsSyllabic::Single, "m");
        assert_eq!(syllable(&mot, false), "m");
        // Un chiffre terminant un mot est aussi lu comme une durée.
        let melange = Lyrics::new(0, LyricsSyllabic::Single, "a7");
        assert_eq!(syllable(&melange, false), "\"a7\"");
        // Cas non concerné : la ponctuation reste un mot nu (§9.1.2), y
        // compris un point final, admis après la première lettre par le lexer.
        let ponctuation = Lyrics::new(0, LyricsSyllabic::Single, "l'ami!");
        assert_eq!(syllable(&ponctuation, false), "l'ami!");
        let point = Lyrics::new(0, LyricsSyllabic::Single, "ta.");
        assert_eq!(syllable(&point, false), "ta.");
    }

    #[test]
    fn trait_dunion_seulement_avec_une_suite() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Chœur", "Ch."));
        let staff = score.add_staff(part);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
        for index in 0..2 {
            let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(index, 4), 1);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            if index == 0 {
                chord_rest
                    .lyrics
                    .push(Lyrics::new(0, LyricsSyllabic::Begin, "de"));
            }
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);

        let verses = lyrics_verses(&score, 0, 0);
        assert_eq!(verses[&0], vec!["de".to_owned(), "\\skip 1".to_owned()]);
    }

    /// Notation Reference §2.1.2 : le `--` porte la syllabicité même quand la
    /// syllabe suivante est séparée par un `\skip` (une syllabe chantée sur un
    /// mélisme couvre plusieurs accords).
    #[test]
    fn trait_dunion_a_travers_un_skip() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Chœur", "Ch."));
        let staff = score.add_staff(part);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(3, 4));
        let texts = [
            Some((LyricsSyllabic::Begin, "de")),
            None,
            Some((LyricsSyllabic::End, "nus")),
        ];
        for (index, text) in texts.into_iter().enumerate() {
            let mut segment =
                Segment::new(SegmentType::ChordRest, Fraction::new(index as i64, 4), 1);
            let mut chord_rest = ChordRest::chord(Duration::quarter());
            if let Some((syllabic, value)) = text {
                chord_rest.lyrics.push(Lyrics::new(0, syllabic, value));
            }
            segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
        let verses = lyrics_verses(&score, 0, 0);
        assert_eq!(
            verses[&0],
            vec!["de --".to_owned(), "\\skip 1".to_owned(), "nus".to_owned()]
        );
    }

    #[test]
    fn barres_tick_et_short_sont_des_glyphes_standard() {
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
        measure.end_bar_line = BarLineType::Tick;
        assert_eq!(bar_line_token(&measure, false, true, false), "\\bar \"'\"");
        assert_eq!(
            bar_line_token(&measure, false, true, true),
            "\\breathe \\bar \"'\""
        );
        measure.end_bar_line = BarLineType::Short;
        assert_eq!(bar_line_token(&measure, false, true, false), "\\bar \",\"");
        measure.end_bar_line = BarLineType::End;
        assert_eq!(bar_line_token(&measure, true, false, false), "\\bar \"|.\"");
    }
}

#[cfg(test)]
mod ottava_roundtrip_tests {
    use super::*;
    use scoretk_core::model::{
        ChordRest, Duration, Measure, OttavaType, Part, Segment, SegmentItem, SegmentType, Spanner,
        SpannerAnchor, SpannerType,
    };

    #[test]
    fn ottava_commence_avant_la_note_du_tick_de_depart() {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno."));
        let staff = score.add_staff(part);
        for index in 0..2 {
            let mut measure = Measure::new(index, Fraction::new(index as i64, 1), Fraction::ONE);
            for beat in 0..4 {
                let tick = Fraction::new(index as i64, 1) + Fraction::new(beat as i64, 4);
                let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
                segment.set_element(
                    Track::new(staff, 0),
                    SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
                );
                measure.add_segment(segment);
            }
            score.add_measure(measure);
        }
        score.add_spanner(Spanner::new(
            SpannerType::Ottava(OttavaType::OctaveUp),
            SpannerAnchor::new(Fraction::new(1, 4), Track::new(staff, 0)),
            SpannerAnchor::new(Fraction::new(6, 4), Track::new(staff, 0)),
        ));
        let structure = crate::structure::Structure {
            before: vec![Vec::new(); 2],
            after: vec![Vec::new(); 2],
        };
        let body = render_body(&score, &structure, 0, 0, 1);
        let position = body.find("\\ottava 1").expect("commande ottava");
        let before = &body[..position];
        let notes_before = before.matches("r4").count();
        assert_eq!(
            notes_before, 1,
            "\\ottava 1 doit précéder la note au tick 1/4 : {}",
            body
        );
    }
}
