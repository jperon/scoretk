// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/write/twrite.cpp` de MuseScore Studio, Copyright
// (C) MuseScore Limited and others, modifié (réécrit en Rust) en 2026 :
// écriture des éléments (accords, silences, notes, notations, annotations).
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

//! Écriture des objets d'un segment et de leurs notations.
//!
//! Les noms d'éléments et de propriétés sont ceux du `.mscx` lus par
//! `scoretk_musescore_import::read` : `TWrite::writeItem(BarLine*)`,
//! `TWrite::writeItem(Chord*)`, `TWrite::writeItem(Note*)`,
//! `TWrite::writeProperties` pour les annotations.

use scoretk_core::model::tpc;
use scoretk_core::model::{
    Annotation, Arpeggio, Articulation, ArticulationAnchor, BarLine, BarLineType, BeamMode, Breath,
    Chord, ChordRest, Clef, Duration, DurationType, Fermata, FiguredBass, Fingering, Fraction,
    FretOrientation, GraceChord, Hairpin, HairpinType, Harmony, Instrument, Key, KeyMode, KeySig,
    Lyrics, Note, NoteHeadGroup, NoteHeadType, Ornament, PedalInfo, Placement, RehearsalFrame,
    SegmentItem, SpannerNotation, StaffText, StemDirection, StyleSettings, SwingUnit, Tempo,
    TempoKind, TextLineInfo, TimeSig, TimeSigType, Tremolo, TremoloBar, TremoloKind,
    TrillCueNoteShow, TrillOrnament, Tuplet, TupletNumberType, VoltaInfo,
};

use crate::names;
use crate::text::{fraction, markup, number};
use crate::write::connectorinfowriter::{half_in_note, write_spanner_half};
use crate::write::context::{Half, WriteContext};
use crate::xmlwriter::XmlWriter;

use scoretk_core::model::{NoteId, Tick, Track};

/// Écrit le contenu d'un élément de segment de système.
///
/// Les accords et silences passent par [`write_chord_rest`], qui a besoin de la
/// position de leurs notes pour les liaisons.
pub(crate) fn write_item(xml: &mut XmlWriter, item: &SegmentItem, track: Track) {
    match item {
        SegmentItem::ChordRest(_) => {}
        SegmentItem::KeySig(key_sig) => write_key_sig(xml, key_sig),
        SegmentItem::TimeSig(time_sig) => write_time_sig(xml, time_sig),
        SegmentItem::Clef(clef) => write_clef(xml, clef, false),
        SegmentItem::BarLine(bar_line) => write_bar_line(xml, bar_line),
        SegmentItem::Breath(breath) => write_breath(xml, breath, track),
    }
}

/// Écrit un accord ou un silence, avec ses accords d'agrément.
///
/// Les accords d'agrément sont des enfants du même `<voice>` dans le `.mscx`
/// (`MeasureRead::readVoice` les rattache à l'accord suivant) : ils sont donc
/// écrits avant lui, sans avancer le tick.
///
/// `halves` sont les moitiés de spanners ancrées à cet accord ou à ce
/// silence : les liaisons d'expression s'écrivent à l'intérieur de
/// l'élément, après la durée et avant les notes, comme
/// `TWrite::writeProperties(const ChordRest*)`
/// (`write/twrite.cpp:1135-1155`) — MuseScore 4.7.4 perd une liaison écrite
/// au niveau de la `<voice>` — et les glissandos dans la note d'ancrage.
pub(crate) fn write_chord_rest(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    chord_rest: &ChordRest,
    tick: Tick,
    track: Track,
    halves: &[&Half<'_>],
) {
    if let Some(chord) = chord_rest.chord_ref() {
        for grace in &chord.grace_chords {
            write_grace_chord(xml, ctx, chord_rest, grace, tick, track);
        }
        xml.start_element("Chord", &[]);
        write_duration(xml, &chord_rest.duration);
        if let Some(ticks) = chord_rest.ticks {
            xml.tag("duration", &fraction(ticks));
        }
        if chord_rest.engraving.beam_mode != BeamMode::Auto {
            xml.tag("BeamMode", names::beam_mode(chord_rest.engraving.beam_mode));
        }
        if chord.engraving.stem != StemDirection::Auto {
            xml.tag("StemDirection", stem_name(chord.engraving.stem));
        }
        if chord.staff_move != 0 {
            xml.tag("staffMove", &chord.staff_move.to_string());
        }
        if chord.small {
            xml.tag("small", "1");
        }
        // Les liaisons d'expression restent dans l'accord ; les glissandos
        // vont dans la note d'ancrage (`writeProperties(const Note*)`,
        // `write/twrite.cpp:2384-2390`). Un accord sans note ne peut pas
        // ancrer un glissando : sa moitié reste dans l'accord, sans perte.
        let mut note_halves: Vec<&Half<'_>> = Vec::new();
        for half in halves.iter().copied() {
            if half_in_note(half) && !chord.notes.is_empty() {
                note_halves.push(half);
            } else {
                write_spanner_half(xml, half, ctx.score);
            }
        }
        write_chord_contents(xml, ctx, chord_rest, chord, tick, track, &note_halves);
        xml.end_element();
        return;
    }

    let rest = chord_rest.rest_ref().cloned().unwrap_or_default();
    xml.start_element("Rest", &[]);
    write_duration(xml, &chord_rest.duration);
    if let Some(ticks) = chord_rest.ticks {
        xml.tag("duration", &fraction(ticks));
    }
    if rest.gap {
        xml.tag("gap", "1");
    }
    if !rest.visible {
        xml.tag("visible", "0");
    }
    write_lyrics(xml, &chord_rest.lyrics);
    // `writeProperties(const ChordRest*)` écrit aussi les liaisons d'expression
    // d'un silence (`write/twrite.cpp:2648`, `TWrite::write(const Rest*)`),
    // après la durée et avant les `NoteDot`. Un silence ne reçoit jamais de
    // glissando : l'appelant ne l'ancre qu'à un accord pourvu de notes.
    for half in halves {
        write_spanner_half(xml, half, ctx.score);
    }
    // `TWrite::write(const Rest*)` n'écrit que les `NoteDot` qui dévient du
    // défaut ; le modèle ne garde que ceux-là, avec leur visibilité.
    for visible in &rest.note_dots {
        xml.start_element("NoteDot", &[]);
        if !visible {
            xml.tag("visible", "0");
        }
        xml.end_element();
    }
    xml.end_element();
}

/// Écrit un accord d'agrément (`<Chord><appoggiatura/>…`).
fn write_grace_chord(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    parent: &ChordRest,
    grace: &GraceChord,
    tick: Tick,
    track: Track,
) {
    xml.start_element("Chord", &[]);
    write_duration(xml, &grace.duration);
    if let Some(kind) = grace.chord.grace {
        xml.tag_empty_plain(names::grace_tag(kind));
    }
    if grace.chord.grace_slash {
        xml.tag("graceSlash", "1");
    }
    if grace.chord.small {
        xml.tag("small", "1");
    }
    if grace.chord.engraving.stem != StemDirection::Auto {
        xml.tag("StemDirection", stem_name(grace.chord.engraving.stem));
    }
    write_chord_contents(xml, ctx, parent, &grace.chord, tick, track, &[]);
    xml.end_element();
}

/// Nom MuseScore d'une direction de hampe.
fn stem_name(stem: StemDirection) -> &'static str {
    match stem {
        StemDirection::Up => "up",
        StemDirection::Down => "down",
        StemDirection::Auto => "auto",
    }
}

/// Écrit `<dots>` et `<durationType>` d'une durée.
fn write_duration(xml: &mut XmlWriter, duration: &Duration) {
    if duration.dots > 0 {
        xml.tag("dots", &duration.dots.to_string());
    }
    xml.tag("durationType", names::duration_type(duration.kind));
}

/// Écrit le contenu d'un accord : notes, notations et paroles.
///
/// `note_halves` sont les moitiés de glissando ancrées à cet accord : elles
/// s'écrivent dans la note d'ancrage.
fn write_chord_contents(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    chord_rest: &ChordRest,
    chord: &Chord,
    tick: Tick,
    track: Track,
    note_halves: &[&Half<'_>],
) {
    // La note d'ancrage d'un glissando est celle que désigne le modèle quand
    // l'accord n'en porte qu'une, sinon la plus haute de l'accord
    // (`Glissando::guessInitialNote`, `dom/glissando.cpp:263-275` : la note
    // supérieure de l'accord de l'instrument).
    let host = chord
        .notes
        .iter()
        .copied()
        .max_by_key(|note| ctx.score.note(*note).pitch);
    for note in &chord.notes {
        let halves: &[&Half<'_>] = if Some(*note) == host {
            note_halves
        } else {
            &[]
        };
        write_note(xml, ctx, ctx.score.note(*note), tick, track, halves);
    }
    if let Some(tremolo) = chord.tremolo {
        write_tremolo(xml, tremolo);
    }
    for articulation in &chord.articulations {
        write_articulation(xml, articulation);
    }
    for ornament in &chord.ornaments {
        write_ornament(xml, ornament);
    }
    if let Some(arpeggio) = &chord.arpeggio {
        write_arpeggio(xml, arpeggio);
    }
    if let Some(chord_line) = chord.chord_line {
        xml.start_element("ChordLine", &[]);
        xml.tag("subtype", names::chord_line_type(chord_line));
        xml.end_element();
    }
    write_lyrics(xml, &chord_rest.lyrics);
}

/// Écrit une note et ses notations.
///
/// `halves` sont les moitiés de glissando ancrées à cette note : elles
/// s'écrivent à l'intérieur, après les liaisons de prolongation et les
/// hauteurs, comme `TWrite::writeProperties(const Note*)`
/// (`write/twrite.cpp:2384-2390`) : d'abord celles qui partent de la note
/// (`spannerFor`), puis celles qui y arrivent (`spannerBack`).
fn write_note(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    note: &Note,
    tick: Tick,
    track: Track,
    halves: &[&Half<'_>],
) {
    xml.start_element("Note", &[]);
    if let Some(accidental) = &note.accidental {
        xml.start_element("Accidental", &[]);
        if let Some(subtype) = names::accidental_type(accidental.kind) {
            xml.tag("subtype", &subtype);
        }
        // `AccidentalBracket` (`dom/accidental.h:218-223`) is written as one
        // integer: 1 parenthesis, 2 square bracket (`rw/write/twrite.cpp:602`).
        if accidental.bracket {
            xml.tag("bracket", "2");
        } else if accidental.parentheses {
            xml.tag("bracket", "1");
        }
        if accidental.user {
            // `AccidentalRole::USER` : l'export écrit `cautionary="yes"`.
            xml.tag("role", "1");
        }
        if !accidental.visible {
            xml.tag("visible", "0");
        }
        xml.end_element();
    }
    if note.head_group != NoteHeadGroup::Normal {
        if let Some(head) = names::note_head(&note.head_group) {
            xml.tag("head", &head);
        }
    }
    if note.head != NoteHeadType::Auto {
        if let Some(head) = names::head_type(note.head) {
            xml.tag("headType", head);
        }
    }
    xml.tag("pitch", &note.pitch.to_string());
    xml.tag("tpc", &note.tpc.to_string());
    if note.tpc_transposed != note.tpc {
        xml.tag("tpc2", &note.tpc_transposed.to_string());
    }
    if !note.visible {
        xml.tag("visible", "0");
    }
    if note.parentheses {
        // Port de `TWrite::writeProperties(const Note*)`
        // (`write/twrite.cpp:690-697`) : `Pid::HAS_PARENTHESES` s'écrit
        // `<parentheses>both</parentheses>` (table `typesconv.cpp:952-958`).
        // Sans lui, l'export MusicXML de MuseScore 4.6+
        // (`importmusicxml.cpp:3883-3902`) ignore le seul
        // `<Symbol name="noteheadParenthesis">` et n'écrit pas
        // `<notehead parentheses="yes">`. Le Symbol reste pour le lecteur
        // de scoretk, qui s'en sert pour positionner `Note::parentheses`.
        xml.tag("parentheses", "both");
        xml.start_element("Symbol", &[]);
        xml.tag("name", "noteheadParenthesis");
        xml.end_element();
    }
    if note.ghost {
        // Port de `TWrite::write(const Note*)` (`write/twrite.cpp:2500-2505`) :
        // MuseScore écrit `Pid::GHOST` et `Pid::DEAD` séparément. Le modèle
        // pivot confond les deux en `Note::ghost` ; l'export MusicXML de
        // scoretk ne met pas de parenthèses sur ces têtes, alors que `ghost()`
        // (`engravingitem.cpp:1688`) en fait mettre une par MuseScore. Écrire
        // `<dead>` conserve la parité avec l'export direct.
        xml.tag("dead", "1");
    }
    if !note.playback.play {
        xml.tag("play", "0");
    }
    for fingering in &note.fingerings {
        write_fingering(xml, fingering);
    }
    if let Some(start) = note.tie_back {
        write_tie_half(
            xml,
            ctx,
            start,
            tick,
            track,
            (false, ctx.note_grace_index(start)),
            (None, true),
        );
    }
    if let Some(end) = note.tie_forward {
        write_tie_half(
            xml,
            ctx,
            end,
            tick,
            track,
            (true, ctx.note_grace_index(end)),
            (note.tie_up, note.tie_forward_visible),
        );
    }
    // `TWrite::writeProperties(const Note*)` (`write/twrite.cpp:2384-2390`) :
    // les glissandos qui partent de cette note (`spannerFor`), puis ceux qui
    // y arrivent (`spannerBack`). MuseScore 4.7.4 perd un glissando écrit au
    // niveau de la `<voice>`.
    for half in halves.iter().filter(|half| half.start) {
        write_spanner_half(xml, half, ctx.score);
    }
    for half in halves.iter().filter(|half| !half.start) {
        write_spanner_half(xml, half, ctx.score);
    }
    xml.end_element();
}

/// Écrit une moitié de liaison de prolongation (`<Spanner type="Tie">`).
///
/// La moitié de départ porte `<Tie>` (direction et visibilité) et `<next>`, la
/// moitié d'arrivée `<prev>` seulement ; les deux portent la position relative
/// de l'autre extrémité (`ConnectorInfoReader`).
fn write_tie_half(
    xml: &mut XmlWriter,
    ctx: &WriteContext<'_>,
    other: NoteId,
    tick: Tick,
    track: Track,
    end: (bool, Option<i64>),
    (tie_up, visible): (Option<bool>, bool),
) {
    let Some((other_tick, other_track)) = ctx.note_position(other) else {
        return;
    };
    xml.start_element("Spanner", &[("type", "Tie")]);
    if end.0 {
        xml.start_element("Tie", &[]);
        if let Some(up) = tie_up {
            xml.tag("up", if up { "up" } else { "down" });
        }
        if !visible {
            xml.tag("visible", "0");
        }
        xml.end_element();
    }
    write_location_element(xml, ctx.score, other_tick, tick, other_track, track, end);
    xml.end_element();
}

/// Indice de mesure et position dans la mesure d'un tick.
fn measure_location(score: &scoretk_core::model::Score, tick: Tick) -> (i64, Fraction) {
    let last = score.measures.len().saturating_sub(1);
    for (index, measure) in score.measures.iter().enumerate() {
        if tick < measure.start_tick + measure.len || index == last {
            return (index as i64, tick - measure.start_tick);
        }
    }
    (0, tick)
}

/// Écrit `<next>`/`<prev>` avec la `<location>` relative de l'autre extrémité.
pub(crate) fn write_location_element(
    xml: &mut XmlWriter,
    score: &scoretk_core::model::Score,
    other_tick: Tick,
    tick: Tick,
    other_track: Track,
    track: Track,
    end: (bool, Option<i64>),
) {
    xml.start_element(if end.0 { "next" } else { "prev" }, &[]);
    xml.start_element("location", &[]);
    // Port de `SpannerWriter::fillSpannerPosition`
    // (`write/connectorinfowriter.cpp:82-96`) et de `TWrite::write(Location*)`
    // (`write/twrite.cpp:2355-2368`) : `measures` et `fractions` sont deux
    // propriétés distinctes. Un décalage d'une mesure entière doit rester
    // `<measures>1</measures>` ; MuseScore ne peut pas le reconstituer depuis
    // `<fractions>1/1</fractions>` et raccourcit alors l'ottava d'une mesure.
    let (measure, frac) = measure_location(score, tick);
    let (other_measure, other_frac) = measure_location(score, other_tick);
    let measures = other_measure - measure;
    let delta = other_frac - frac;
    if measures != 0 {
        xml.tag("measures", &measures.to_string());
    }
    if !delta.is_zero() {
        xml.tag("fractions", &fraction(delta));
    }
    // `TWrite::write(const Location*)` (`write/twrite.cpp:2365`) écrit
    // `Pid::LOCATION_GRACE` (`<grace>`) ; sans lui, une liaison dont une
    // extrémité est une note d'agrément perd son ancre à la réouverture
    // (`ConnectorInfoReader`, `read460/connectorinforeader.cpp:346-360`).
    if let Some(grace) = end.1 {
        xml.tag("grace", &grace.to_string());
    }
    let delta_track = i64::from(other_track.raw()) - i64::from(track.raw());
    let voices = delta_track.rem_euclid(4);
    let staves = (delta_track - voices) / 4;
    if staves != 0 {
        xml.tag("staves", &staves.to_string());
    }
    if voices != 0 {
        xml.tag("voices", &voices.to_string());
    }
    xml.end_element();
    xml.end_element();
}

/// Écrit une articulation.
fn write_articulation(xml: &mut XmlWriter, articulation: &Articulation) {
    xml.start_element("Articulation", &[]);
    xml.tag(
        "subtype",
        &names::articulation(&articulation.kind, articulation.up),
    );
    let anchor = names::articulation_anchor(articulation.anchor);
    // La balise `<anchor>` est omise pour AUTO (valeur 2) ; elle est écrite
    // dans les autres cas, y compris pour la valeur 0 (TOP).
    if articulation.anchor != ArticulationAnchor::Auto {
        xml.tag("anchor", &anchor.to_string());
    }
    if !articulation.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit un ornement.
fn write_ornament(xml: &mut XmlWriter, ornament: &Ornament) {
    xml.start_element("Ornament", &[]);
    xml.tag("subtype", &names::ornament_type(&ornament.kind));
    // `TWrite::writeProperties(Ornament*)` (`write/twrite.cpp`) écrit les
    // propriétés de style, dont `INTERVAL_ABOVE`/`INTERVAL_BELOW`.
    if let Some(interval) = &ornament.interval_above {
        xml.tag("intervalAbove", interval);
    }
    if let Some(interval) = &ornament.interval_below {
        xml.tag("intervalBelow", interval);
    }
    if let Some(placement) = ornament.placement {
        xml.tag("placement", placement_name(placement));
    }
    for accidental in &ornament.accidentals {
        xml.start_element("Accidental", &[]);
        if let Some(subtype) = names::accidental_type(accidental.accidental.kind) {
            xml.tag("subtype", &subtype);
        }
        // `rw/write/twrite.cpp:602` and `rw/read410/tread.cpp:1742-1746`.
        if accidental.accidental.bracket {
            xml.tag("bracket", "2");
        } else if accidental.accidental.parentheses {
            xml.tag("bracket", "1");
        }
        xml.tag("placement", placement_name(accidental.placement));
        xml.end_element();
    }
    if !ornament.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit un trémolo.
///
/// Un trémolo à deux notes s'écrit avec le préfixe `c` (`c8`) sur ses deux
/// accords, un trémolo simple avec `r` (`r8`), exactement comme MuseScore 4.x.
fn write_tremolo(xml: &mut XmlWriter, tremolo: Tremolo) {
    let Some(figure) = names::tremolo_figure(tremolo.count) else {
        return;
    };
    let double = matches!(tremolo.kind, TremoloKind::Start | TremoloKind::Stop);
    let subtype = if double {
        format!("c{figure}")
    } else {
        format!("r{figure}")
    };
    xml.start_element("Tremolo", &[]);
    xml.tag("subtype", &subtype);
    xml.end_element();
}

/// Écrit un arpège.
fn write_arpeggio(xml: &mut XmlWriter, arpeggio: &Arpeggio) {
    xml.start_element("Arpeggio", &[]);
    xml.tag("subtype", names::arpeggio_type(arpeggio.kind));
    if !arpeggio.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit un point (`<p1>`, `<p2>`, `<offset>`) sauf s'il vaut le défaut
/// nul, comme `TWrite::writeProperty` (`rw/write/twrite.cpp:415-436`).
pub(crate) fn point_if_set(
    xml: &mut XmlWriter,
    name: &str,
    point: scoretk_core::model::UserOffset,
) {
    if point.x.abs() >= 0.0001 || point.y.abs() >= 0.0001 {
        xml.tag_empty(name, &[("x", &number(point.x)), ("y", &number(point.y))]);
    }
}

/// Écrit un doigté.
fn write_fingering(xml: &mut XmlWriter, fingering: &Fingering) {
    xml.start_element("Fingering", &[]);
    xml.tag("text", &fingering.text);
    // `TWrite::write(const Fingering*)` (`rw/write/twrite.cpp:1428-1436`)
    // delegates to `writeProperties(toTextBase)` (`:1320-1351`), which calls
    // `writeItemProperties` (`:550-576`): `Pid::AUTOPLACE` when not default
    // and `Pid::OFFSET` when set (zero offset is skipped by `writeProperty`,
    // `:415-436`).
    if !fingering.autoplace {
        xml.tag("autoplace", "0");
    }
    if let Some(offset) = fingering.offset {
        point_if_set(xml, "offset", offset);
    }
    if let Some(placement) = fingering.placement {
        xml.tag("placement", placement_name(placement));
    }
    if !fingering.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit les paroles d'un accord.
fn write_lyrics(xml: &mut XmlWriter, lyrics: &[Lyrics]) {
    for verse in lyrics {
        xml.start_element("Lyrics", &[]);
        if verse.verse != 0 {
            xml.tag("no", &verse.verse.to_string());
        }
        if let Some(syllabic) = names::syllabic(verse.syllabic) {
            xml.tag("syllabic", syllabic);
        }
        xml.tag("text", &verse.text);
        if let Some(melisma) = verse.melisma {
            xml.tag("ticks_f", &fraction(melisma));
        }
        xml.tag("placement", placement_name(verse.placement));
        xml.end_element();
    }
}

/// Écrit une armure.
fn write_key_sig(xml: &mut XmlWriter, key_sig: &KeySig) {
    xml.start_element("KeySig", &[]);
    xml.tag("accidental", &key_sig.concert_key.fifths().to_string());
    xml.tag("concertKey", &key_sig.concert_key.fifths().to_string());
    xml.tag("actualKey", &key_sig.transposed_key.fifths().to_string());
    if key_sig.mode != KeyMode::Unknown {
        xml.tag("mode", names::key_mode(key_sig.mode));
    }
    // `twrite.cpp:2176` (`Pid::SHOW_COURTESY`).
    if !key_sig.show_courtesy {
        xml.tag("showCourtesySig", "0");
    }
    if key_sig.courtesy {
        xml.tag("isCourtesy", "1");
    }
    if !key_sig.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit une indication de mesure.
fn write_time_sig(xml: &mut XmlWriter, time_sig: &TimeSig) {
    xml.start_element("TimeSig", &[]);
    if time_sig.kind != TimeSigType::Normal {
        xml.tag(
            "subtype",
            &names::time_sig_subtype(time_sig.kind).to_string(),
        );
    }
    xml.tag("sigN", &time_sig.numerator.to_string());
    xml.tag("sigD", &time_sig.denominator.to_string());
    if time_sig.stretch != Fraction::ONE {
        xml.tag("stretchN", &time_sig.stretch.numerator().to_string());
        xml.tag("stretchD", &time_sig.stretch.denominator().to_string());
    }
    // `twrite.cpp:3237` (`Pid::SHOW_COURTESY`).
    if !time_sig.show_courtesy {
        xml.tag("showCourtesySig", "0");
    }
    if time_sig.courtesy {
        xml.tag("isCourtesy", "1");
    }
    if !time_sig.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit une clef.
///
/// Port de `TWrite::write(const Clef*)` (`write/twrite.cpp:1281-1299`) : les
/// deux propriétés `CLEF_TYPE_CONCERT` et `CLEF_TYPE_TRANSPOSING` sont écrites.
/// Le lecteur (`read400/tread.cpp:2551-2553`) force la clé en G quand le type
/// transposant manque, même si la clé concert est F : l'omettre ferait rouvrir
/// une portée de basse en clé de sol. `isHeader` fixe le type de segment.
pub(crate) fn write_clef(xml: &mut XmlWriter, clef: &Clef, header: bool) {
    xml.start_element("Clef", &[]);
    if header {
        xml.tag("isHeader", "1");
    }
    xml.tag("concertClefType", names::clef_type(clef.concert));
    xml.tag("transposingClefType", names::clef_type(clef.transposed));
    // `twrite.cpp:1255-1257`.
    if !clef.show_courtesy {
        xml.tag("showCourtesyClef", "0");
    }
    xml.end_element();
}

/// Écrit une barre de mesure.
pub(crate) fn write_bar_line(xml: &mut XmlWriter, bar_line: &BarLine) {
    xml.start_element("BarLine", &[]);
    if bar_line.kind != BarLineType::Normal {
        xml.tag("subtype", names::bar_line_type(bar_line.kind));
    }
    if bar_line.span_staff {
        xml.tag("span", "1");
    }
    if bar_line.span_from != 0 {
        xml.tag("spanFromOffset", &bar_line.span_from.to_string());
    }
    if bar_line.span_to != 0 {
        xml.tag("spanToOffset", &bar_line.span_to.to_string());
    }
    xml.end_element();
}

/// Écrit une respiration (`TWrite::write(const Breath*)`,
/// `rw/write/twrite.cpp:1043-1052`).
///
/// La propriété `Pid::SYMBOL` et la propriété `Pid::PAUSE` sont écrites si
/// elles diffèrent de leur défaut ; le modèle ne porte pas la pause, qui n'a
/// aucun effet dans `engraving` (seul le module *playback*, absent du
/// snapshot, la consomme).
fn write_breath(xml: &mut XmlWriter, breath: &Breath, track: Track) {
    xml.start_element("Breath", &[]);
    if let Some(symbol) = names::breath_symbol(breath.kind) {
        xml.tag("symbol", symbol);
    }
    // `Breath::propertyDefault(Pid::PLACEMENT)` (breath.cpp:135-136) :
    // piste paire → ABOVE, piste impaire → BELOW. On n'écrit `<placement>`
    // que s'il diffère de ce défaut.
    let default_placement = if track.raw() & 1 == 1 {
        Placement::Below
    } else {
        Placement::Above
    };
    if breath.placement != default_placement {
        xml.tag("placement", placement_name(breath.placement));
    }
    xml.end_element();
}

/// Nom MuseScore d'un placement.
pub(crate) fn placement_name(placement: Placement) -> &'static str {
    match placement {
        Placement::Above => "above",
        Placement::Below => "below",
    }
}

/// Écrit une annotation de segment.
pub(crate) fn write_annotation(
    xml: &mut XmlWriter,
    annotation: &Annotation,
    track: Track,
    score: &scoretk_core::model::Score,
    tick: Tick,
) {
    match annotation {
        Annotation::Dynamic(dynamic) => {
            xml.start_element("Dynamic", &[]);
            if dynamic.custom {
                xml.tag("subtype", "other-dynamics");
                if !dynamic.text.is_empty() {
                    xml.tag("text", &dynamic.text);
                }
            } else {
                xml.tag("subtype", &dynamic.text);
            }
            if let Some(velocity) = dynamic.velocity {
                xml.tag("velocity", &velocity.to_string());
            }
            xml.tag("placement", placement_name(dynamic.placement));
            if !dynamic.visible {
                xml.tag("visible", "0");
            }
            xml.end_element();
        }
        Annotation::StaffText(text) => write_text_base(xml, "StaffText", text, false),
        Annotation::Expression(text) => write_text_base(xml, "Expression", text, true),
        Annotation::SystemText(text) => {
            xml.start_element("SystemText", &[]);
            xml.tag("placement", placement_name(text.placement));
            if !text.visible {
                xml.tag("visible", "0");
            }
            if let Some(swing) = text.swing {
                let unit = match swing.unit {
                    SwingUnit::Straight => "straight",
                    SwingUnit::Eighth => "eighth",
                    SwingUnit::Sixteenth => "16th",
                };
                xml.tag_empty(
                    "swing",
                    &[("unit", unit), ("ratio", &swing.ratio.to_string())],
                );
            }
            xml.tag_raw("text", &markup(&text.text));
            xml.end_element();
        }
        Annotation::Tempo(tempo) => write_tempo(xml, tempo),
        Annotation::RehearsalMark(mark) => {
            xml.start_element("RehearsalMark", &[]);
            let frame = match mark.frame {
                RehearsalFrame::NoFrame => 0,
                RehearsalFrame::Rectangle => 1,
                RehearsalFrame::Circle => 2,
            };
            xml.tag("frameType", &frame.to_string());
            xml.tag("placement", placement_name(mark.placement));
            if !mark.visible {
                xml.tag("visible", "0");
            }
            xml.tag_raw("text", &markup(&mark.text));
            xml.end_element();
        }
        Annotation::InstrumentChange(change) => {
            xml.start_element("InstrumentChange", &[]);
            xml.tag("placement", placement_name(change.placement));
            if !change.visible {
                xml.tag("visible", "0");
            }
            if let Some(instrument) = &change.instrument {
                write_instrument(xml, instrument);
            }
            xml.tag_raw("text", &markup(&change.text));
            xml.end_element();
        }
        Annotation::Harmony(harmony) => {
            let key = key_at(score, tick, track);
            if let Some(diagram) = &harmony.fret_diagram {
                write_fret_diagram(xml, harmony, diagram, key, &score.engraving.style);
            } else {
                write_harmony(xml, harmony, key);
            }
        }
        Annotation::Fermata(fermata) => write_fermata(xml, fermata, track),
        Annotation::FiguredBass(bass) => write_figured_bass(xml, bass),
        Annotation::TremoloBar(bar) => write_tremolo_bar(xml, bar),
        Annotation::Other { .. } => {}
    }
}

/// Écrit un texte de portée (`StaffText`, `Expression`).
fn write_text_base(xml: &mut XmlWriter, name: &str, text: &StaffText, expression: bool) {
    xml.start_element(name, &[]);
    xml.tag("placement", placement_name(text.placement));
    if !text.visible {
        xml.tag("visible", "0");
    }
    // `TWrite::write(const Expression*)` (`rw/write/twrite.cpp:1310-1319`)
    // writes the unstyled `snapToDynamics` property; an expression detached by
    // `mapPropertiesFromOldExpressions` keeps `0`.
    if expression && !text.snap_to_dynamics {
        xml.tag("snapToDynamics", "0");
    }
    xml.tag_raw("text", &markup(&text.text));
    xml.end_element();
}

/// Écrit une indication de tempo.
fn write_tempo(xml: &mut XmlWriter, tempo: &Tempo) {
    xml.start_element("Tempo", &[]);
    if let Some(beats_per_second) = tempo.beats_per_second {
        xml.tag("tempo", &number(beats_per_second));
    }
    if tempo.follow_text {
        xml.tag_empty_plain("followText");
    }
    let kind = match tempo.kind {
        TempoKind::Normal => None,
        TempoKind::ATempo => Some("aTempo"),
        TempoKind::TempoPrimo => Some("tempoPrimo"),
    };
    if let Some(kind) = kind {
        xml.tag("type", kind);
    }
    xml.tag("placement", placement_name(tempo.placement));
    if !tempo.visible {
        xml.tag("visible", "0");
    }
    xml.tag_raw("text", &markup(&tempo.text));
    xml.end_element();
}

/// Armure en vigueur pour une annotation, sur sa portée.
fn key_at(score: &scoretk_core::model::Score, tick: Tick, track: Track) -> Key {
    let mut key = Key::C;
    for measure in &score.measures {
        for segment in &measure.segments {
            if segment.tick > tick {
                return key;
            }
            if let Some(SegmentItem::KeySig(sig)) = segment.element(track) {
                key = sig.concert_key;
            }
        }
    }
    key
}

/// Racine d'un chiffrage de Nashville écrit par `<function>`.
///
/// Port de `function2Tpc` (`engraving/dom/pitchspelling.cpp:726-754`) et de
/// `tpcInterval` (`:658-669`) : `keyTpc = key + 14`, les degrés diatoniques
/// valent `0, 2, 4, -1, 1, 3, 5` et un altération vaut 7 tpcs. Le résultat est
/// ramené dans l'ambiguïté enharmonique par `clampEnharmonic` (`:929-937`).
fn root_from_function(function: &str, key: Key) -> Option<i8> {
    let chars: Vec<char> = function.chars().collect();
    let (alter, digit) = if chars.first().is_some_and(char::is_ascii_digit) {
        (0, chars[0])
    } else {
        let altered = chars.len() > 1;
        let digit = *chars.last()?;
        let prefix: String = if altered {
            chars[..chars.len() - 1].iter().collect()
        } else {
            String::new()
        };
        let alter = if prefix.starts_with("bb") {
            -2
        } else if prefix.starts_with("##") {
            2
        } else if prefix.starts_with('b') {
            -1
        } else if prefix.starts_with('#') {
            1
        } else {
            return None;
        };
        (alter, digit)
    };
    if !digit.is_ascii_digit() {
        return None;
    }
    let step = digit.to_digit(10)? as usize;
    if step == 0 {
        return None;
    }
    const INTERVALS: [i8; 7] = [0, 2, 4, -1, 1, 3, 5];
    let mut tpc = key.fifths() + 14 + INTERVALS[(step - 1) % 7] + alter * 7;
    while tpc > 27 {
        tpc -= 12;
    }
    while tpc < 1 {
        tpc += 12;
    }
    Some(tpc)
}

/// Écrit un symbole d'accord.
/// Écrit un `<FretDiagram>` (grille d'accord) et son `<Harmony>`.
///
/// `TWrite::write(const FretDiagram*)` écrit les propriétés, puis l'accord et
/// le bloc `<fretDiagram>` (`write/twrite.cpp:1438-1519`).
fn write_fret_diagram(
    xml: &mut XmlWriter,
    harmony: &Harmony,
    diagram: &scoretk_core::model::FretDiagram,
    key: Key,
    style: &StyleSettings,
) {
    xml.start_element("FretDiagram", &[]);
    // `writeProperty` (`rw/write/twrite.cpp:397-448`) compare chaque
    // propriété à sa valeur par défaut, ici celle du style écrit dans le même
    // fichier : une valeur qui égale le style est omise, mais un écart au
    // style doit être écrit même s'il vaut la constante 4, 6, 1 ou vertical.
    let style_orientation = if style.fret_orientation == 1 {
        FretOrientation::Horizontal
    } else {
        FretOrientation::Vertical
    };
    if diagram.frets != style.fret_frets {
        xml.tag("frets", &diagram.frets.to_string());
    }
    if diagram.strings != style.fret_strings {
        xml.tag("strings", &diagram.strings.to_string());
    }
    if diagram.fret_offset > 0 {
        xml.tag("fretOffset", &diagram.fret_offset.to_string());
    }
    if diagram.show_nut != style.fret_nut {
        xml.tag("showNut", if diagram.show_nut { "1" } else { "0" });
    }
    if diagram.orientation != style_orientation {
        xml.tag(
            "orientation",
            match diagram.orientation {
                FretOrientation::Horizontal => "horizontal",
                FretOrientation::Vertical => "vertical",
            },
        );
    }
    if (diagram.mag - style.fret_mag).abs() > 1e-6 {
        xml.tag("mag", &number(diagram.mag));
    }
    if diagram.show_fingering != style.fret_show_fingerings {
        xml.tag(
            "fretShowFingering",
            if diagram.show_fingering { "1" } else { "0" },
        );
    }
    if diagram.fingering.iter().any(|&finger| finger != 0) {
        let list: Vec<String> = diagram
            .fingering
            .iter()
            .map(|finger| finger.to_string())
            .collect();
        xml.tag("fretFingering", &list.join(","));
    }
    if let Some(offset) = diagram.offset {
        if offset.x != 0.0 || offset.y != 0.0 {
            xml.tag_empty(
                "offset",
                &[("x", &number(offset.x)), ("y", &number(offset.y))],
            );
        }
    }
    if !diagram.visible {
        xml.tag("visible", "0");
    }
    if harmony.has_chord() {
        write_harmony(xml, harmony, key);
    }
    xml.start_element("fretDiagram", &[]);
    let mut strings: Vec<u8> = diagram
        .dots
        .iter()
        .map(|dot| dot.string)
        .chain(diagram.markers.iter().map(|marker| marker.string))
        .collect();
    strings.sort_unstable();
    strings.dedup();
    for string in strings {
        xml.start_element("string", &[("no", &string.to_string())]);
        for dot in diagram.dots.iter().filter(|dot| dot.string == string) {
            let kind = match dot.kind {
                scoretk_core::model::FretDotType::Normal => "normal",
                scoretk_core::model::FretDotType::Cross => "cross",
                scoretk_core::model::FretDotType::Square => "square",
                scoretk_core::model::FretDotType::Triangle => "triangle",
            };
            xml.tag_with("dot", &[("fret", &dot.fret.to_string())], kind);
        }
        for marker in diagram
            .markers
            .iter()
            .filter(|marker| marker.string == string)
        {
            match marker.kind {
                scoretk_core::model::FretMarkerType::Circle => xml.tag("marker", "circle"),
                scoretk_core::model::FretMarkerType::Cross => xml.tag("marker", "cross"),
                scoretk_core::model::FretMarkerType::Other => {}
            }
        }
        xml.end_element();
    }
    for barre in &diagram.barres {
        xml.tag_with(
            "barre",
            &[
                ("start", &barre.start.to_string()),
                ("end", &barre.end.to_string()),
            ],
            &barre.fret.to_string(),
        );
    }
    xml.end_element();
    xml.end_element();
}

fn write_harmony(xml: &mut XmlWriter, harmony: &Harmony, key: Key) {
    xml.start_element("Harmony", &[]);
    // Port de `writeHarmonyInfo` (write/twrite.cpp:1786-1826) : depuis 4.6, le
    // lecteur (`read460/tread.cpp:2868-2879`) n'accepte les accords chiffrés que
    // dans un enfant `<harmonyInfo>`. Les balises directes sont conservées en
    // plus pour le lecteur de scoretk (`read4xx/mod.rs:1205`), qui n'a pas été
    // porté à `read460` : un fichier 4.70 doit rester lisible des deux côtés.
    // `writeHarmonyInfo` écrit `<root>` depuis `rootTpc`. Le pivot 3.x stocke
    // parfois seulement `<function>` (Nashville) : le lecteur de MuseScore
    // (`read410/tread.cpp:2839`) le convertit en `rootTpc` ; on fait de même
    // ici pour que le lecteur 4.6+ retrouve l'accord.
    let root = if harmony.root_tpc == tpc::INVALID {
        harmony
            .function
            .as_deref()
            .and_then(|function| root_from_function(function, key))
            .unwrap_or(tpc::INVALID)
    } else {
        harmony.root_tpc
    };
    let info: Vec<(&str, String)> = {
        let mut champs = Vec::new();
        champs.push(("name", harmony.name.clone()));
        if root != tpc::INVALID {
            champs.push(("root", root.to_string()));
        }
        if let Some(bass) = harmony.bass_tpc {
            champs.push(("bass", bass.to_string()));
        }
        champs
    };
    xml.start_element("harmonyInfo", &[]);
    for (tag, value) in &info {
        xml.tag(tag, value);
    }
    xml.end_element();
    for (tag, value) in &info {
        xml.tag(tag, value);
    }
    if harmony.kind != "normal" {
        let kind = match harmony.kind.as_str() {
            "roman" => "1",
            "nashville" => "2",
            _ => "0",
        };
        xml.tag("harmonyType", kind);
    }
    if let Some(function) = &harmony.function {
        xml.tag("function", function);
    }
    for degree in &harmony.degrees {
        xml.start_element("degree", &[]);
        xml.tag("degree-value", &degree.value.to_string());
        xml.tag("degree-alter", &degree.alter.to_string());
        xml.tag(
            "degree-type",
            match degree.kind {
                scoretk_core::model::HarmonyDegreeKind::Add => "add",
                scoretk_core::model::HarmonyDegreeKind::Alter => "alter",
                scoretk_core::model::HarmonyDegreeKind::Subtract => "subtract",
            },
        );
        xml.end_element();
    }
    xml.tag("placement", placement_name(harmony.placement));
    if !harmony.text.is_empty() {
        xml.tag("text", &harmony.text);
    }
    xml.end_element();
}

/// Écrit un point d'orgue.
fn write_fermata(xml: &mut XmlWriter, fermata: &Fermata, track: Track) {
    xml.start_element("Fermata", &[]);
    // Le nom porte le côté effectif (`Fermata::setProperty(Pid::PLACEMENT)`
    // bascule le suffixe, `dom/fermata.cpp:158-172`) : MuseScore exige un nom
    // de la table `s_symNames`, `fermata` nu y est pas.
    xml.tag(
        "subtype",
        &names::fermata_type(fermata.kind, fermata.placement == Placement::Below),
    );
    // `Fermata::propertyDefault(Pid::PLACEMENT)` (fermata.cpp:187-190) :
    // piste paire → ABOVE, piste impaire → BELOW. On n'écrit `<placement>`
    // que s'il diffère de ce défaut.
    let default_placement = if track.raw() & 1 == 1 {
        Placement::Below
    } else {
        Placement::Above
    };
    if fermata.placement != default_placement {
        xml.tag("placement", placement_name(fermata.placement));
    }
    if !fermata.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit un chiffrage figuré.
fn write_figured_bass(xml: &mut XmlWriter, bass: &FiguredBass) {
    xml.start_element("FiguredBass", &[]);
    xml.tag("ticks", &fraction(bass.ticks));
    for item in &bass.items {
        xml.start_element("FiguredBassItem", &[]);
        // `TWrite::write(const FiguredBassItem*)` (`write/twrite.cpp:1428-1437`) :
        // les cinq encadrements sont toujours écrits.
        let brackets: Vec<(&str, String)> = ["b0", "b1", "b2", "b3", "b4"]
            .iter()
            .enumerate()
            .map(|(slot, name)| (*name, item.brackets[slot].to_string()))
            .collect();
        let brackets: Vec<(&str, &str)> = brackets
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        xml.tag_empty("brackets", &brackets);
        if let Some(prefix) = item.prefix {
            xml.tag("prefix", &names::figured_bass_modifier(prefix).to_string());
        }
        if let Some(digit) = item.digit {
            xml.tag("digit", &digit.to_string());
        }
        if let Some(suffix) = item.suffix {
            xml.tag("suffix", &names::figured_bass_modifier(suffix).to_string());
        }
        xml.tag(
            "continuationLine",
            &names::figured_bass_cont_line(item.cont_line).to_string(),
        );
        xml.end_element();
    }
    if bass.place_above {
        xml.tag("placement", "above");
    }
    if bass.parentheses {
        xml.tag("parentheses", "1");
    }
    if !bass.visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit une barre de vibrato.
fn write_tremolo_bar(xml: &mut XmlWriter, bar: &TremoloBar) {
    xml.start_element("TremoloBar", &[]);
    let kind = names::tremolo_bar_type(bar.kind);
    if kind != 0 {
        xml.tag("type", &kind.to_string());
    }
    for point in &bar.points {
        xml.tag_empty(
            "point",
            &[
                ("time", &point.time.to_string()),
                ("pitch", &point.pitch.to_string()),
            ],
        );
    }
    xml.end_element();
}

/// Écrit un instrument (`TWrite::writeProperties(Instrument*)`).
/// Vrai si l'instrument du modèle n'a aucune propriété à écrire.
fn instrument_est_vide(instrument: &Instrument) -> bool {
    instrument.id.is_empty()
        && instrument.long_name.is_empty()
        && instrument.short_name.is_empty()
        && instrument.track_name.is_empty()
        && instrument.transpose.is_none()
        && instrument.midi_program.is_none()
        && instrument.midi_channel.is_none()
        && instrument.midi_port.is_none()
        && instrument.volume.is_none()
        && instrument.pan.is_none()
        && instrument.midi_articulations.is_empty()
}

pub(crate) fn write_instrument(xml: &mut XmlWriter, instrument: &Instrument) {
    // Aucune norme écrite (`docs/agents/format-ref/musescore.md`) : le
    // comportement de MuseScore 4.7.4 fait foi. Son écrivain
    // (`TWrite::write(const Instrument*)`, write/twrite.cpp:1947) produit
    // toujours un instrument valide ; un `<Instrument/>` vide est refusé au
    // chargement (code 1, sans message). Les sources LilyPond/ABC ne fixent pas
    // d'instrument dans le modèle pivot : on écrit le canal minimal par défaut.
    let repli = Instrument {
        midi_program: Some(0),
        ..Instrument::new("", "", "")
    };
    let instrument = if instrument_est_vide(instrument) {
        &repli
    } else {
        instrument
    };
    // `TWrite::write(const Instrument*)` (`write/twrite.cpp:1911`) writes the
    // `id` attribute from `item->id()`, the MuseScore template id (our
    // `musescore_id`), and `<instrumentId>` from `item->musicXmlId()`
    // (`write/twrite.cpp:1940`). Without a template id, the MusicXML id is
    // kept as the attribute, as before.
    let attribute_id = instrument
        .musescore_id
        .as_deref()
        .unwrap_or(instrument.id.as_str());
    let attrs: Vec<(&str, &str)> = if attribute_id.is_empty() {
        Vec::new()
    } else {
        vec![("id", attribute_id)]
    };
    xml.start_element("Instrument", &attrs);
    if !instrument.id.is_empty() {
        xml.tag("instrumentId", &instrument.id);
    }
    if !instrument.long_name.is_empty() {
        xml.tag("longName", &instrument.long_name);
    }
    if !instrument.short_name.is_empty() {
        xml.tag("shortName", &instrument.short_name);
    }
    if !instrument.track_name.is_empty() {
        xml.tag("trackName", &instrument.track_name);
    }
    if let Some(transpose) = instrument.transpose {
        xml.tag("transposeDiatonic", &transpose.diatonic.to_string());
        xml.tag("transposeChromatic", &transpose.chromatic.to_string());
    }
    // Port de `TWrite::write(const InstrChannel*)` (`write/twrite.cpp:2067-2122`)
    // et de `TWrite::write(const Instrument*)` (`write/twrite.cpp:1947`) : un
    // instrument MuseScore possède toujours au moins un canal, sinon
    // `PlaybackSetupDataResolver` échoue et MuseScore 4.7.4 plante à
    // l'ouverture d'une partition issue de LilyPond/ABC. Quand le modèle
    // porte la table des canaux, on réécrit **chaque** canal avec son nom,
    // son programme, sa banque et son attribution MIDI : c'est ce qui permet
    // au round trip `.mscx` → modèle → `.mscx` de conserver la structure
    // complète (`rebuildMidiMapping`, `midimapping.cpp:259-340`). Sans table
    // (formats sans canaux explicites), on synthétise les canaux comme avant.
    if instrument.channels.is_empty() {
        for index in 0..instrument.channel_count.max(1) {
            let name = (index > 0).then(|| format!("channel-{index}"));
            let attributes: Vec<(&str, &str)> = name
                .as_deref()
                .map(|name| vec![("name", name)])
                .unwrap_or_default();
            xml.start_element("Channel", &attributes);
            if let Some(program) = instrument.midi_program {
                xml.tag_empty("program", &[("value", &program.to_string())]);
            }
            if index == 0 {
                if let Some(port) = instrument.midi_port {
                    xml.tag("midiPort", &port.to_string());
                }
                if let Some(channel) = instrument.midi_channel {
                    xml.tag("midiChannel", &channel.to_string());
                }
                if let Some(volume) = instrument.volume {
                    xml.tag_empty(
                        "controller",
                        &[("ctrl", "7"), ("value", &volume.to_string())],
                    );
                }
                if let Some(pan) = instrument.pan {
                    xml.tag_empty("controller", &[("ctrl", "10"), ("value", &pan.to_string())]);
                }
            }
            xml.end_element();
        }
    } else {
        for (index, channel) in instrument.channels.iter().enumerate() {
            // `twrite.cpp:2069-2073` : le nom par défaut est omis.
            let name = (!channel.name.is_empty() && channel.name != "normal")
                .then_some(channel.name.as_str());
            let attributes: Vec<(&str, &str)> =
                name.map(|name| vec![("name", name)]).unwrap_or_default();
            xml.start_element("Channel", &attributes);
            // Le programme du premier canal peut être inféré de
            // l'instrument par le lecteur 3.x (`read302/part.rs`) quand le
            // fichier n'écrit pas de `<program>` : le conserver évite de
            // perdre `<midi-program>` à l'export MusicXML.
            let program = if index == 0 {
                instrument.midi_program.or(channel.program)
            } else {
                channel.program
            };
            if let Some(program) = program {
                xml.tag_empty("program", &[("value", &program.to_string())]);
            }
            if let Some(bank) = channel.bank {
                // `tread.cpp:953-961` : HBANK = banque >> 7, LBANK = banque & 0x7f.
                let high = bank >> 7;
                let low = bank & 0x7f;
                xml.tag_empty("controller", &[("ctrl", "0"), ("value", &high.to_string())]);
                xml.tag_empty("controller", &[("ctrl", "32"), ("value", &low.to_string())]);
            }
            if index == 0 {
                if let Some(volume) = instrument.volume {
                    xml.tag_empty(
                        "controller",
                        &[("ctrl", "7"), ("value", &volume.to_string())],
                    );
                }
                if let Some(pan) = instrument.pan {
                    xml.tag_empty("controller", &[("ctrl", "10"), ("value", &pan.to_string())]);
                }
            }
            // `twrite.cpp:2111-2114` : port et canal sont écrits ensemble.
            // Les champs historiques de `Instrument` font foi pour le
            // premier canal : ils sont renseignés par le lecteur et peuvent
            // être modifiés par l'appelant (y compris remis à `None`).
            let port = if index == 0 {
                instrument.midi_port
            } else {
                channel.midi_port
            };
            if let Some(port) = port {
                xml.tag("midiPort", &port.to_string());
            }
            let midi_channel = if index == 0 {
                instrument.midi_channel
            } else {
                channel.midi_channel
            };
            if let Some(midi_channel) = midi_channel {
                xml.tag("midiChannel", &midi_channel.to_string());
            }
            if let Some(mute) = channel.mute {
                xml.tag("mute", &mute.to_string());
            }
            if let Some(solo) = channel.solo {
                xml.tag("solo", &solo.to_string());
            }
            xml.end_element();
        }
    }
    for articulation in &instrument.midi_articulations {
        let attrs: Vec<(&str, &str)> = if articulation.name.is_empty() {
            Vec::new()
        } else {
            vec![("name", articulation.name.as_str())]
        };
        xml.start_element("Articulation", &attrs);
        xml.tag("velocity", &articulation.velocity.to_string());
        xml.tag("gateTime", &articulation.gate_time.to_string());
        xml.end_element();
    }
    xml.end_element();
}

/// Écrit un n-olet (`TWrite::writeItem(Tuplet*)`).
pub(crate) fn write_tuplet(xml: &mut XmlWriter, tuplet: &Tuplet) {
    xml.start_element("Tuplet", &[]);
    // `writeItemProperties` (`rw/write/twrite.cpp:557-560`) writes
    // `Pid::AUTOPLACE` only when it differs from the default `true`.
    if !tuplet.autoplace {
        xml.tag("autoplace", "0");
    }
    xml.tag("normalNotes", &tuplet.normal_notes.to_string());
    xml.tag("actualNotes", &tuplet.actual_notes.to_string());
    // `TWrite::write(const Tuplet*)` (`rw/write/twrite.cpp:3328-3329`)
    // writes `Pid::P1`/`Pid::P2` before the base duration; `writeProperty`
    // (`:391-446`) skips a point equal to the default (zero, fuzzy 1e-4).
    point_if_set(xml, "p1", tuplet.user_p1);
    point_if_set(xml, "p2", tuplet.user_p2);
    let (kind, dots) = duration_of_fraction(tuplet.base_len);
    if let Some(kind) = kind {
        xml.tag("baseNote", names::duration_type(kind));
        if dots > 0 {
            xml.tag("baseDots", &dots.to_string());
        }
    }
    if let Some(placement) = tuplet.placement {
        xml.tag(
            "direction",
            match placement {
                Placement::Above => "up",
                Placement::Below => "down",
            },
        );
    }
    match tuplet.number_type {
        TupletNumberType::Number => {}
        TupletNumberType::Ratio => {
            xml.start_element("Number", &[]);
            xml.tag(
                "text",
                &format!(
                    "{}:{}",
                    tuplet.normal_notes.max(1),
                    tuplet.ratio.numerator().max(1)
                ),
            );
            xml.end_element();
        }
        TupletNumberType::None => {
            xml.start_element("Number", &[]);
            xml.tag("text", "");
            xml.end_element();
        }
    }
    // `TWrite::write(const Tuplet*)` (`write/twrite.cpp:3500-3525`) appelle
    // `writeStyledProperties` (`:644-647`) : `Pid::NUMBER_TYPE` est une
    // propriété de style (`dom/tuplet.cpp:50`) nommée `numberType`
    // (`dom/property.cpp:119`), 1 = SHOW_RELATION et 2 = NO_TEXT
    // (`dom/types.h:1600`). Le lecteur 4.6+ (`read460/tread.cpp:1530`) ne lit
    // que cette propriété ; sans elle il retombe sur SHOW_NUMBER et l'export
    // MusicXML de MuseScore perd `show-number="none"`/`"both"`.
    match tuplet.number_type {
        TupletNumberType::Number => {}
        TupletNumberType::Ratio => xml.tag("numberType", "1"),
        TupletNumberType::None => xml.tag("numberType", "2"),
    }
    // `TWrite::write(const Tuplet*)` (`engraving/rw/write/twrite.cpp:3321-3345`,
    // tag v4.7.4) appelle `writeStyledProperties(item, xml)` ; `BRACKET_TYPE`
    // est une propriété de style (`engraving/dom/tuplet.cpp:48-60`) et
    // `SHOW_BRACKET = 1`, `SHOW_NO_BRACKET = 2` (`dom/types.h:1604-1607`).
    // MuseScore ne l'écrit que lorsqu'elle diffère de `AUTO_BRACKET` ; sinon
    // `Tuplet::calcHasBracket()` (`dom/tuplet.cpp:206-231`) recalcule le
    // crochet à la lecture. Le lecteur 4.7.4 de scoretk approxime ce calcul :
    // sans parent, le crochet est positif ; imbriqué et de base ≤ une croche
    // avec un ratio non trivial, il est négatif. Quand le modèle porte une
    // décision contraire (typiquement un fichier 3.x lu avec la règle 3.x),
    // laisser la propriété implicite perd cette décision à l'aller-retour :
    // 262 n-olets du corpus. On explicite alors uniquement la valeur qui
    // préserve la décision ; les cas où l'inférence 4.x concorde restent
    // implicites et laissent MuseScore recalculer (mscz-18).
    let short_base = tuplet.base_len < Fraction::new(1, 8)
        || (tuplet.base_len == Fraction::new(1, 8) && tuplet.ratio != Fraction::ONE);
    let inferred = tuplet.parent.is_none() || !short_base;
    // Un n-olet long (base ≥ noire) n'est pas groupé par une ligature : on ne
    // fige pas sa décision, sinon on empêcherait MuseScore de retrouver le
    // crochet positif de `testTuplets8`. Seuls les n-olets courts, dont la
    // base tient dans une croche avec un ratio non trivial, sont concernés.
    let beamed_short = short_base && !tuplet.bracket && inferred;
    if tuplet.bracket_explicit || (tuplet.bracket && !inferred) || beamed_short {
        xml.tag("bracket", if tuplet.bracket { "1" } else { "0" });
        xml.tag("bracketType", if tuplet.bracket { "1" } else { "2" });
    }
    xml.end_element();
}

/// Retrouve une figure (et ses points) à partir d'une durée en fractions.
pub(crate) fn duration_of_fraction(value: Fraction) -> (Option<DurationType>, u8) {
    const BASE: [DurationType; 13] = [
        DurationType::Long,
        DurationType::Breve,
        DurationType::Whole,
        DurationType::Half,
        DurationType::Quarter,
        DurationType::Eighth,
        DurationType::Sixteenth,
        DurationType::ThirtySecond,
        DurationType::SixtyFourth,
        DurationType::OneHundredTwentyEighth,
        DurationType::TwoHundredFiftySixth,
        DurationType::FiveHundredTwelfth,
        DurationType::OneThousandTwentyFourth,
    ];
    for kind in BASE {
        if kind.ticks() == value {
            return (Some(kind), 0);
        }
        let mut total = kind.ticks();
        let mut increment = kind.ticks() * Fraction::HALF;
        for dots in 1..=4u8 {
            total += increment;
            increment *= Fraction::HALF;
            if total == value {
                return (Some(kind), dots);
            }
        }
    }
    (None, 0)
}

/// Écrit la charge d'une ligne de texte (`TextLineBase`).
pub(crate) fn write_text_line(xml: &mut XmlWriter, info: &TextLineInfo) {
    let attrs: Vec<(&str, &str)> = if info.system {
        vec![("system", "1")]
    } else {
        Vec::new()
    };
    xml.start_element("TextLine", &attrs);
    xml.tag("lineVisible", if info.line_visible { "1" } else { "0" });
    xml.tag(
        "lineStyle",
        &names::text_line_style(info.line_style).to_string(),
    );
    xml.tag(
        "beginHookType",
        &names::hook_type(info.begin_hook).to_string(),
    );
    xml.tag("endHookType", &names::hook_type(info.end_hook).to_string());
    xml.tag("beginHookHeight", &number(info.begin_hook_height));
    xml.tag("endHookHeight", &number(info.end_hook_height));
    if let Some(text) = &info.begin_text {
        xml.tag_raw("beginText", &markup(text));
    }
    if info.begin_text_align != scoretk_core::model::TextAlign::LEFT_VCENTER {
        xml.tag("beginTextAlign", &text_align_name(info.begin_text_align));
    }
    if let Some(text) = &info.end_text {
        xml.tag_raw("endText", &markup(text));
    }
    if info.end_text_align != scoretk_core::model::TextAlign::LEFT_VCENTER {
        xml.tag("endTextAlign", &text_align_name(info.end_text_align));
    }
    xml.tag("beginFontFace", &info.begin_font.family);
    xml.tag("beginFontSize", &number(info.begin_font.size));
    xml.tag("beginFontStyle", &font_style(&info.begin_font).to_string());
    xml.tag("endFontFace", &info.end_font.family);
    xml.tag("endFontSize", &number(info.end_font.size));
    xml.tag("endFontStyle", &font_style(&info.end_font).to_string());
    xml.tag("placement", placement_name(info.placement));
    if let Some(segment) = info.segment_offsets {
        // `TWrite::writeProperties(const SLine*)` (`rw/write/twrite.cpp:1628-1639`).
        xml.start_element("Segment", &[]);
        xml.tag("subtype", "0");
        let (ox, oy) = segment.offset;
        xml.tag_empty("offset", &[("x", &number(ox)), ("y", &number(oy))]);
        let (fx, fy) = segment.off2;
        xml.tag_empty("off2", &[("x", &number(fx)), ("y", &number(fy))]);
        xml.end_element();
    }
    xml.end_element();
}

/// `TConv::toXml(Align)` (`types/typesconv.cpp:695-701`).
fn text_align_name(align: scoretk_core::model::TextAlign) -> String {
    let horizontal = match align.horizontal {
        scoretk_core::model::AlignH::Left => "left",
        scoretk_core::model::AlignH::Right => "right",
        scoretk_core::model::AlignH::HCenter => "center",
        scoretk_core::model::AlignH::Justify => "justify",
    };
    let vertical = match align.vertical {
        scoretk_core::model::AlignV::Top => "top",
        scoretk_core::model::AlignV::VCenter => "center",
        scoretk_core::model::AlignV::Bottom => "bottom",
        scoretk_core::model::AlignV::Baseline => "baseline",
    };
    format!("{horizontal},{vertical}")
}

/// Bits d'un `FontStyle` MuseScore (`Bold` 1, `Italic` 2, `Underline` 4,
/// `Strike` 8).
fn font_style(font: &scoretk_core::model::LineFont) -> i32 {
    i32::from(font.bold)
        + 2 * i32::from(font.italic)
        + 4 * i32::from(font.underline)
        + 8 * i32::from(font.strike)
}

/// Écrit la charge d'un soufflet (`TWrite::writeProperties(Hairpin*)`).
pub(crate) fn write_hairpin(
    xml: &mut XmlWriter,
    kind: HairpinType,
    hairpin: &Hairpin,
    visible: bool,
) {
    xml.start_element("HairPin", &[]);
    xml.tag(
        "subtype",
        &names::hairpin_subtype(kind, hairpin.line).to_string(),
    );
    if hairpin.niente {
        xml.tag("hairpinCircledTip", "1");
    }
    // Without the tag the side stays automatic.
    match hairpin.placement {
        Placement::Above => xml.tag("direction", "up"),
        Placement::Below if hairpin.explicit_placement => xml.tag("direction", "down"),
        Placement::Below => {}
    }
    // Only a text differing from the style default is written; a line without
    // text says so, or it would read back with the default.
    let default = hairpin.line.then(|| Hairpin::line_text(kind, false));
    if default.map_or(!hairpin.begin_text.is_empty(), |d| hairpin.begin_text != d) {
        xml.tag("beginText", &hairpin.begin_text);
    }
    if !hairpin.end_text.is_empty() {
        xml.tag("endText", &hairpin.end_text);
    }
    xml.tag("beginFontFace", &hairpin.begin_font.family);
    xml.tag("beginFontSize", &number(hairpin.begin_font.size));
    xml.tag(
        "beginFontStyle",
        word_font_style(hairpin.begin_font.bold, hairpin.begin_font.italic),
    );
    xml.tag("endFontFace", &hairpin.end_font.family);
    xml.tag("endFontSize", &number(hairpin.end_font.size));
    xml.tag(
        "endFontStyle",
        word_font_style(hairpin.end_font.bold, hairpin.end_font.italic),
    );
    if !visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Style de police tel que `TRead::read(Hairpin*)` le relit : le lecteur teste
/// la présence des mots `italic` et `bold` dans le texte.
fn word_font_style(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (true, true) => "bold italic",
        (true, false) => "bold",
        (false, true) => "italic",
        (false, false) => "regular",
    }
}

/// Écrit la charge d'une pédale.
pub(crate) fn write_pedal(xml: &mut XmlWriter, pedal: &PedalInfo, visible: bool) {
    xml.start_element("Pedal", &[]);
    // Ordre de `TWrite::write(const Pedal*)` : les crochets et le trait
    // avant les textes, sinon un crochet de début efface le texte relu.
    xml.tag("endHookType", &names::hook_type(pedal.end_hook).to_string());
    xml.tag("lineVisible", if pedal.line_visible { "1" } else { "0" });
    xml.tag(
        "beginHookType",
        &names::hook_type(pedal.begin_hook).to_string(),
    );
    // Seul un texte différent du défaut du style est écrit, même vide.
    if pedal.begin_text != PedalInfo::default_begin_text(pedal.begin_hook) {
        xml.tag("beginText", &pedal.begin_text);
    }
    if pedal.end_text != PedalInfo::default_end_text(pedal.line_visible) {
        xml.tag("endText", &pedal.end_text);
    }
    xml.tag("direction", placement_name(pedal.placement));
    if !visible {
        xml.tag("visible", "0");
    }
    xml.end_element();
}

/// Écrit la charge d'une volta.
pub(crate) fn write_volta(xml: &mut XmlWriter, volta: &VoltaInfo, text: Option<&str>) {
    xml.start_element("Volta", &[]);
    let endings = volta
        .endings
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    xml.tag("endings", &endings);
    xml.tag("endHookType", if volta.closed { "1" } else { "0" });
    if let Some(text) = text {
        xml.tag("beginText", text);
    }
    xml.end_element();
}

/// Écrit l'`<Ornament>` d'un `<Trill>` (`TWrite::write(const Ornament*)`,
/// `rw/write/twrite.cpp:725-748`) : accord auxiliaire, intervalle supérieur,
/// mode d'affichage de la note auxiliaire, puis sous-type.
fn write_trill_ornament(xml: &mut XmlWriter, ornament: &TrillOrnament) {
    xml.start_element("Ornament", &[]);
    if let Some(cue) = &ornament.cue_note {
        xml.start_element("Chord", &[]);
        // `Ornament::updateCueNote` (`dom/ornament.cpp:414-424`): the cue
        // chord is small (`smallNoteMag` 0.7).
        xml.tag("small", "1");
        xml.start_element("Note", &[]);
        if let Some(accidental) = &cue.accidental {
            xml.start_element("Accidental", &[]);
            if let Some(subtype) = names::accidental_type(accidental.kind) {
                xml.tag("subtype", &subtype);
            }
            // `AccidentalBracket` (`dom/accidental.h:218-223`, written as one
            // integer by `rw/write/twrite.cpp:602`).
            if accidental.bracket {
                xml.tag("bracket", "2");
            } else if accidental.parentheses {
                xml.tag("bracket", "1");
            }
            if accidental.user {
                xml.tag("role", "1");
            }
            if accidental.small {
                xml.tag("small", "1");
            }
            if !accidental.visible {
                xml.tag("visible", "0");
            }
            xml.end_element();
        }
        if cue.parentheses {
            // `doMigrateNoteParens` (`rw/read460/tread.cpp:1931-1934`): two
            // `<Symbol>` elements were migrated to `Note::parentheses`.
            for name in ["noteheadParenthesisLeft", "noteheadParenthesisRight"] {
                xml.start_element("Symbol", &[]);
                xml.tag("name", name);
                xml.end_element();
            }
        }
        xml.tag("pitch", &cue.pitch.to_string());
        xml.tag("tpc", &cue.tpc.to_string());
        if cue.head != NoteHeadType::Auto {
            if let Some(head) = names::head_type(cue.head) {
                xml.tag("headType", head);
            }
        }
        xml.end_element();
        xml.end_element();
    }
    if let Some(interval) = &ornament.interval_above {
        xml.tag("intervalAbove", interval);
    }
    match ornament.show_cue_note {
        TrillCueNoteShow::Auto => {}
        TrillCueNoteShow::On => xml.tag("ornamentShowCueNote", "on"),
        TrillCueNoteShow::Off => xml.tag("ornamentShowCueNote", "off"),
    }
    // `TWrite::writeProperties(Articulation*)` (`rw/write/twrite.cpp:707`)
    // writes the ornament's symbol name.
    xml.tag("subtype", "ornamentTrill");
    xml.end_element();
}

/// Écrit la charge d'une liaison d'expression, d'un trille ou d'un glissando.
pub(crate) fn write_notation(xml: &mut XmlWriter, notation: &SpannerNotation) {
    match notation {
        SpannerNotation::Slur(slur) => {
            xml.start_element("Slur", &[]);
            if let Some(placement) = slur.placement {
                xml.tag(
                    "up",
                    match placement {
                        Placement::Above => "up",
                        Placement::Below => "down",
                    },
                );
            }
            if !slur.visible {
                xml.tag("visible", "0");
            }
            xml.end_element();
        }
        SpannerNotation::Trill(trill) => {
            xml.start_element("Trill", &[]);
            xml.tag("subtype", names::trill_type(trill.kind));
            if let Some(accidental) = trill.accidental {
                xml.start_element("Accidental", &[]);
                if let Some(subtype) = names::accidental_type(accidental.kind) {
                    xml.tag("subtype", &subtype);
                }
                xml.end_element();
            }
            if let Some(ornament) = &trill.ornament {
                write_trill_ornament(xml, ornament);
            }
            xml.end_element();
        }
        SpannerNotation::Glissando(glissando) => {
            xml.start_element("Glissando", &[]);
            xml.tag("subtype", names::glissando_type(glissando.kind));
            let style = match glissando.kind {
                scoretk_core::model::GlissandoType::Straight(style) => style,
                scoretk_core::model::GlissandoType::Wavy => scoretk_core::model::LineStyle::Solid,
            };
            xml.tag("lineStyle", names::line_style(style));
            xml.tag("text", &glissando.text);
            if !glissando.show_text {
                xml.tag("showText", "0");
            }
            if !glissando.visible {
                xml.tag("visible", "0");
            }
            xml.end_element();
        }
    }
}

/// Nom MuseScore du type de spanner (`<Spanner type="…">`).
pub(crate) fn spanner_type_name(spanner: &scoretk_core::model::Spanner) -> Option<&'static str> {
    use scoretk_core::model::SpannerType;
    Some(match &spanner.kind {
        SpannerType::Slur => "Slur",
        SpannerType::Hairpin(_) => "HairPin",
        SpannerType::Ottava(_) => "Ottava",
        SpannerType::Pedal => "Pedal",
        SpannerType::Volta => "Volta",
        SpannerType::TextLine => "TextLine",
        SpannerType::Trill => "Trill",
        SpannerType::Glissando => "Glissando",
        SpannerType::Other(_) => return None,
    })
}
