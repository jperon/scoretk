// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `importexport/mei/internal/meiimporter.cpp` de MuseScore Studio
// 4.7.4 (`readControlEvents`, `addAnnotation`, `addSpanner`, `findStart`,
// `findEnd`, `readVerses`, `readSyl`, `addSpannerEnds`), Copyright (C)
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

//! Control events (slurs, ties, dynamics, directions, …) and lyrics.

use scoretk_core::model::{
    Annotation, Arpeggio, ArpeggioType, Articulation, ArticulationType, Breath, BreathType,
    ChordLineType, ChordRestKind, Dynamic, Fermata, FermataType, FiguredBass, FiguredBassContLine,
    FiguredBassItem, FiguredBassModifier, Fingering, Fraction, HairpinType, Harmony, Layers,
    Lyrics, LyricsSyllabic, Marker, MarkerType, Ornament, OrnamentType, Placement, RehearsalMark,
    Segment, SegmentItem, SegmentType, Slur, Spanner, SpannerAnchor, SpannerNotation, SpannerType,
    StaffId, StaffText, SystemText, Tempo, Track, TremoloBar, TremoloBarPoint, TremoloBarType,
};
use scoretk_mei_common::convert;
use scoretk_xml_common::Element;

use crate::reader::{PendingSpanner, Reader};

/// `@artic` token → pivot articulation (`Convert::articFromMEI`,
/// meiconverter.cpp:438), with the unknown values preserved verbatim.
pub(crate) fn articulation_kind(name: &str) -> ArticulationType {
    match name {
        "stacc" => ArticulationType::Staccato,
        "stacciss" | "spicc" => ArticulationType::Spiccato,
        "accent" | "acc" => ArticulationType::Accent,
        "marc" => ArticulationType::Marcato,
        "ten" => ArticulationType::Tenuto,
        "port" => ArticulationType::Portato,
        "stress" => ArticulationType::Stress,
        "unstress" => ArticulationType::Unstress,
        "upbow" => ArticulationType::UpBow,
        "dnbow" => ArticulationType::DownBow,
        "harm" => ArticulationType::Harmonic,
        "open" => ArticulationType::Open,
        "stop" => ArticulationType::Stopped,
        "snap" => ArticulationType::SnapPizzicato,
        _ => ArticulationType::Other(name.to_owned()),
    }
}

/// `att.articulation/@artic` on a `<note>`/`<chord>` (MEI 5.1 `data.ARTICULATION`)
/// is an alternative to child `<artic>` elements in external encodings.
pub(crate) fn articulations_of(node: &Element) -> Vec<Articulation> {
    node.attribute("artic")
        .unwrap_or_default()
        .split_whitespace()
        .map(|name| Articulation {
            kind: articulation_kind(name),
            ..Articulation::new(ArticulationType::Staccato)
        })
        .collect()
}

/// Decode the lossless `<f>` token used by the additive writer (the inverse of
/// `scoretk_mei_export::writer::encode_figured_bass`).
fn decode_figured_bass(text: &str) -> Vec<FiguredBassItem> {
    fn modifier(token: &str) -> Option<FiguredBassModifier> {
        match token {
            "-" | "" => None,
            "bb" => Some(FiguredBassModifier::DoubleFlat),
            "b" => Some(FiguredBassModifier::Flat),
            "n" => Some(FiguredBassModifier::Natural),
            "#" => Some(FiguredBassModifier::Sharp),
            "##" => Some(FiguredBassModifier::DoubleSharp),
            "x" => Some(FiguredBassModifier::Cross),
            "\\" => Some(FiguredBassModifier::Backslash),
            "/" => Some(FiguredBassModifier::Slash),
            _ => None,
        }
    }
    if text.is_empty() {
        return Vec::new();
    }
    text.split(';')
        .filter_map(|item| {
            let fields: Vec<&str> = item.split('/').collect();
            if fields.len() != 5 {
                return None;
            }
            let brackets = fields[4]
                .bytes()
                .take(5)
                .map(|value| value.saturating_sub(b'0'))
                .chain(std::iter::repeat(0))
                .take(5)
                .collect::<Vec<u8>>();
            Some(FiguredBassItem {
                prefix: modifier(fields[0]),
                digit: if fields[1] == "-" {
                    None
                } else {
                    fields[1].parse().ok()
                },
                suffix: modifier(fields[2]),
                cont_line: match fields[3] {
                    "1" => FiguredBassContLine::Simple,
                    "2" => FiguredBassContLine::Extended,
                    _ => FiguredBassContLine::None,
                },
                brackets: brackets.try_into().ok()?,
            })
        })
        .collect()
}

/// Control events with no pivot representation are counted as losses.
const IGNORED_CONTROLS: [&str; 8] = [
    "annot",
    "harpPedal",
    "lv",
    "copyof",
    "sameas",
    "facs",
    "timeline",
    "expansion",
];

impl<'a> Reader<'a> {
    /// `MeiImporter::readControlEvents` (`meiimporter.cpp:2358`).
    pub(crate) fn read_control_events(&mut self, parent: &Element, measure: usize) {
        for node in &parent.children {
            self.read_control_event(node, parent, measure);
        }
    }

    /// A single control event, whether it sits after the `<staff>`s of a
    /// measure or directly inside a `<layer>` (MEI `model.controlEventLike`).
    /// `parent` is the event that owns a child `<artic>`/`<verse>`.
    pub(crate) fn read_control_event(&mut self, node: &Element, parent: &Element, measure: usize) {
        if IGNORED_CONTROLS.contains(&node.name.as_str()) {
            self.score
                .report
                .record(Layers::EXTENSIONS, "control-event", None, None);
            return;
        }
        {
            match node.name.as_str() {
                "tie" => self.read_tie(node, measure),
                "slur" | "phrase" => self.read_slur(node, measure, false),
                "trill" => {
                    self.read_slur(node, measure, true);
                    self.add_ornament(node, measure, OrnamentType::TrillMark);
                }
                "dynam" => self.add_dynamic(node, measure),
                "dir" => self.add_direction(node, measure),
                "tempo" => self.add_tempo(node, measure),
                "reh" => self.add_rehearsal(node, measure),
                "hairpin" => self.add_hairpin(node, measure),
                "pedal" => self.add_span(node, measure, SpannerType::Pedal),
                "octave" => self.add_octave(node, measure),
                "fermata" => self.add_fermata(node, measure),
                "artic" => self.add_articulation(node, parent, measure),
                "arpeg" => self.add_arpeggio(node, measure),
                "fing" => self.add_fingering(node, measure),
                "harm" => self.add_harmony(node, measure),
                "fb" => self.add_figured_bass(node, measure),
                "breath" | "caesura" => self.add_breath(node, measure),
                "trill-spanner" => self.read_slur(node, measure, true),
                "mordent" => {
                    let kind = if node.attribute("form") == Some("lower") {
                        OrnamentType::InvertedMordent
                    } else {
                        OrnamentType::Mordent
                    };
                    self.add_ornament(node, measure, kind);
                }
                "turn" => {
                    let kind = if node.attribute("form") == Some("lower") {
                        OrnamentType::InvertedTurn
                    } else {
                        OrnamentType::Turn
                    };
                    self.add_ornament(node, measure, kind);
                }
                "ornam" => self.add_ornament(node, measure, OrnamentType::Other(String::new())),
                "gliss" => self.add_span(node, measure, SpannerType::Glissando),
                "repeatMark" => self.add_repeat_mark(node, measure),
                // `<verse>` est lu par `reader.rs::read_note`/`read_chord`,
                // avec la vraie piste. Le relire ici avec la piste 0 doublait
                // chaque syllabe (et les déplaçait sur la première portée).
                "verse" => {}
                _ => {}
            }
        }
    }

    /// Convertit `@tstamp` en tick absolu.
    ///
    /// MEI 5.1 (*Guidelines* §4.2.6, `att.timestamp/@tstamp`, RNG
    /// `mei_att.timestamp.log.attributes`) compte les positions métriques
    /// écrites : dans `2/4`, `tstamp="2"` est le deuxième temps (`1/4` de
    /// ronde), et la valeur doit rester dans `[0, numérateur + 1]`. Le
    /// porteur MuseScore 4.7.4 utilise le dénominateur réduit du modèle
    /// (`Convert::tstampToFraction`) ; quand cette lecture place l'événement
    /// hors de la mesure alors que le dénominateur écrit le remet dedans, le
    /// dénominateur MEI reprend la main. Les deux conventions coïncident pour
    /// les fichiers de référence (où les événements sont ancrés par `@startid`)
    /// et pour les mesures dont le numérateur réduit est déjà le numérateur
    /// écrit.
    fn tstamp_tick(&self, measure: usize, stamp: f64) -> Fraction {
        let mei_measure = &self.score.measures[measure];
        let reduced = convert::tstamp_denominator(mei_measure);
        let tick = mei_measure.start_tick + convert::tstamp_to_fraction(stamp, reduced);
        let written = self
            .beat_denominators
            .get(measure)
            .copied()
            .unwrap_or(reduced);
        let nominal_end = mei_measure.start_tick + mei_measure.nominal_len;
        // Le dénominateur réduit vaut 1 pour 4/4, où MuseScore 4.7.4 place
        // volontairement `tstamp="2"` à la fin de mesure (test
        // `mei_conformity::tstamp_uses_the_reduced_numerator`). Le repli ne
        // s'applique donc qu'aux mesures dont le dénominateur réduit est déjà
        // supérieur à 1 (2/4, 6/8, …). Les tampons des mesures 4/4 restent
        // dans la convention 4.7.4, y compris pour les événements hors mesure :
        // `mei_conformity` les compare aux références 4.7.4.
        if written != reduced && reduced > 1 && tick >= nominal_end {
            let alternative = mei_measure.start_tick + convert::tstamp_to_fraction(stamp, written);
            if alternative < nominal_end {
                return alternative;
            }
        }
        tick
    }

    /// Resolve `@startid` / `@tstamp` (`MeiImporter::findStart`, `:620`).
    pub(crate) fn anchor(&self, node: &Element, measure: usize) -> (Fraction, Track) {
        if let Some(id) = node.attribute("startid").or_else(|| node.attribute("id")) {
            let id = id.trim_start_matches('#');
            if let Some((_, track, tick)) = self.id_events.get(id) {
                return (*tick, *track);
            }
        }
        if let Some(stamp) = node
            .attribute("tstamp")
            .and_then(|value| value.parse::<f64>().ok())
        {
            let tick = self.tstamp_tick(measure, stamp);
            let staff = node
                .attribute("staff")
                .and_then(|value| value.parse::<u8>().ok())
                .unwrap_or(1);
            let track = Track::new(StaffId::from_index(staff.saturating_sub(1) as usize), 0);
            return (tick, track);
        }
        // `findStart`: first event at or after the current position.
        for segment in &self.score.measures[measure].segments {
            for (track, item) in segment.iter_elements() {
                if item.as_chord_rest().is_some() {
                    return (segment.tick, track);
                }
            }
        }
        (self.score.measures[measure].start_tick, Track::from_raw(0))
    }

    /// `MeiImporter::findEnd` (`meiimporter.cpp:672`).
    fn end_anchor(&self, node: &Element, measure: usize) -> Option<(Fraction, Track)> {
        if let Some(id) = node.attribute("endid") {
            let id = id.trim_start_matches('#');
            if let Some((_, track, tick)) = self.id_events.get(id) {
                return Some((*tick, *track));
            }
        }
        if let Some(stamp) = node
            .attribute("tstamp2")
            .and_then(|value| value.parse::<f64>().ok())
        {
            return Some((
                self.tstamp_tick(measure, stamp),
                self.anchor(node, measure).1,
            ));
        }
        None
    }

    /// Attach an annotation to a segment, creating it if needed.
    fn add_annotation(
        &mut self,
        measure: usize,
        tick: Fraction,
        track: Track,
        annotation: Annotation,
    ) {
        let measure = self
            .score
            .measures
            .iter()
            .position(|measure| tick >= measure.start_tick && tick < measure.end_tick())
            .unwrap_or_else(|| measure.min(self.score.measures.len().saturating_sub(1)));
        let staff_count = self.score.staves.len().max(1);
        let position = self.score.measures[measure]
            .segments
            .iter()
            .position(|segment| segment.tick == tick && segment.kind == SegmentType::ChordRest);
        if let Some(position) = position {
            self.score.measures[measure].segments[position].add_annotation(track, annotation);
        } else {
            let mut segment = Segment::new(SegmentType::ChordRest, tick, staff_count);
            segment.add_annotation(track, annotation);
            self.score.measures[measure].add_segment(segment);
        }
    }

    /// `MeiImporter::readTie` (`meiimporter.cpp:3111`).
    fn read_tie(&mut self, node: &Element, _measure: usize) {
        let start = node
            .attribute("startid")
            .unwrap_or_default()
            .trim_start_matches('#')
            .to_owned();
        let end = node
            .attribute("endid")
            .unwrap_or_default()
            .trim_start_matches('#')
            .to_owned();
        // `Convert::curvedirFromMEI` (meiconverter.cpp:1112) : `@curvedir`
        // porte la direction explicite de la liaison (`Note::tie_up`).
        let up = match node.attribute("curvedir") {
            Some("above") => Some(true),
            Some("below") => Some(false),
            _ => None,
        };
        if !start.is_empty() && !end.is_empty() {
            self.pending_ties.push((start, end, up));
        }
    }

    /// `MeiImporter::readSlur` (`meiimporter.cpp:3058`).
    fn read_slur(&mut self, node: &Element, measure: usize, is_trill: bool) {
        let start = self.anchor(node, measure);
        let kind = if is_trill {
            SpannerType::Trill
        } else {
            SpannerType::Slur
        };
        let end_id = node.attribute("endid").map(str::to_owned);
        let end_tstamp = node
            .attribute("tstamp2")
            .and_then(|value| value.parse::<f64>().ok());
        let end = self.end_anchor(node, measure);
        let number = node
            .attribute("n")
            .and_then(|value| value.parse::<u8>().ok())
            .unwrap_or(0);
        let placement = convert::curvedir_from_mei(node.attribute("curvedir"));
        let notation = placement.map(|placement| {
            SpannerNotation::Slur(Slur {
                placement: Some(placement),
                visible: true,
            })
        });
        if let (Some((tick, track)), None, None) = (end, end_id.as_ref(), end_tstamp) {
            let mut spanner = Spanner::new(
                kind,
                SpannerAnchor::new(start.0, start.1),
                SpannerAnchor::new(tick, track),
            );
            spanner.number = number;
            spanner.notation = notation;
            self.score.add_spanner(spanner);
        } else {
            self.pending.push(PendingSpanner {
                kind,
                number,
                start,
                end_id,
                end_tstamp,
                measure,
                placement,
            });
        }
    }

    /// `MeiImporter::addSpanner` (`meiimporter.cpp:516`) for span-based events.
    fn add_span(&mut self, node: &Element, measure: usize, kind: SpannerType) {
        let start = self.anchor(node, measure);
        let end = self.end_anchor(node, measure);
        match end {
            Some((tick, track)) => {
                self.score.add_spanner(Spanner::new(
                    kind,
                    SpannerAnchor::new(start.0, start.1),
                    SpannerAnchor::new(tick, track),
                ));
            }
            None => self.pending.push(PendingSpanner {
                kind,
                number: 0,
                start,
                end_id: node.attribute("endid").map(str::to_owned),
                end_tstamp: node
                    .attribute("tstamp2")
                    .and_then(|value| value.parse::<f64>().ok()),
                measure,
                placement: None,
            }),
        }
    }

    /// `MeiImporter::readHairpin` (`meiimporter.cpp:2769`).
    fn add_hairpin(&mut self, node: &Element, measure: usize) {
        let form = node.attribute("form").unwrap_or("cres");
        let kind = SpannerType::Hairpin(if form == "dim" {
            HairpinType::Diminuendo
        } else {
            HairpinType::Crescendo
        });
        self.add_span(node, measure, kind);
    }

    /// `MeiImporter::readOctave` (`meiimporter.cpp:2922`).
    fn add_octave(&mut self, node: &Element, measure: usize) {
        let dis = node
            .attribute("dis")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(8);
        let below = node.attribute("dis.place") == Some("below");
        let kind = match (dis, below) {
            (8, false) => scoretk_core::model::OttavaType::OctaveUp,
            (8, true) => scoretk_core::model::OttavaType::OctaveDown,
            (15, false) => scoretk_core::model::OttavaType::FifteenthUp,
            _ => scoretk_core::model::OttavaType::FifteenthDown,
        };
        self.add_span(node, measure, SpannerType::Ottava(kind));
    }

    /// `MeiImporter::readDynam` (`meiimporter.cpp:2548`).
    fn add_dynamic(&mut self, node: &Element, measure: usize) {
        let text = node
            .attribute("label")
            .map(str::to_owned)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| crate::lines_of(node));
        // Une nuance « blanche » (texte vide, simple changement de
        // vitesse) est un objet du modèle : `@val` suffit à la porter.
        let velocity = node
            .attribute("val")
            .and_then(|value| value.parse::<u8>().ok());
        if text.is_empty() && velocity.is_none() {
            return;
        }
        let (tick, track) = self.anchor(node, measure);
        let mut dynamic = Dynamic::new(text);
        dynamic.placement = convert::place_from_mei(node.attribute("place"));
        // `att.midiValue/@val` (MEI 5.1 `att.dynam.ges`) : les Guidelines
        // donnent `<dynam val="84">f</dynam>` comme vitesse MIDI de la
        // nuance. MuseScore 4.7.4 n'écrit pas l'attribut ; le lecture le
        // consomme quand un encodeur externe le fournit.
        dynamic.velocity = velocity;
        self.add_annotation(measure, tick, track, Annotation::Dynamic(dynamic));
    }

    /// `MeiImporter::readDir` (`meiimporter.cpp:2511`).
    fn add_direction(&mut self, node: &Element, measure: usize) {
        let typ = node.attribute("type").unwrap_or_default();
        let text = if typ.starts_with(scoretk_mei_common::ids::TBOX_TYPE) {
            crate::lines_of_additive(node)
        } else {
            crate::lines_of(node)
        };
        // Changement d'instrument en cours de partition : MuseScore 4.7.4 ne
        // l'écrit pas, mais `<dir>` porte le texte et `@trans.*` la nouvelle
        // transposition (porteur additionnel).
        if let Some(name) = typ.strip_prefix(scoretk_mei_common::ids::CHORD_LINE_TYPE) {
            let kind = match name {
                "Fall" => ChordLineType::Fall,
                "Doit" => ChordLineType::Doit,
                "Plop" => ChordLineType::Plop,
                "Scoop" => ChordLineType::Scoop,
                _ => return,
            };
            let (tick, track) = self.anchor(node, measure);
            let position = self.score.measures[measure]
                .segments
                .iter()
                .position(|segment| segment.tick == tick && segment.kind == SegmentType::ChordRest);
            if let Some(position) = position {
                if let Some(SegmentItem::ChordRest(cr)) =
                    self.score.measures[measure].segments[position].element_mut(track)
                {
                    if let ChordRestKind::Chord(chord) = &mut cr.kind {
                        chord.chord_line = Some(kind);
                    }
                }
            }
            return;
        }
        if let Some(kind_name) = typ.strip_prefix(scoretk_mei_common::ids::TREMOLO_BAR_TYPE) {
            let mut bar = TremoloBar::from_points(
                text.split(';')
                    .filter_map(|point| {
                        let mut fields = point.split(',');
                        Some(TremoloBarPoint {
                            time: fields.next()?.parse().ok()?,
                            pitch: fields.next()?.parse().ok()?,
                        })
                    })
                    .collect(),
            );
            bar.kind = match kind_name {
                "Dip" => TremoloBarType::Dip,
                "Dive" => TremoloBarType::Dive,
                "ReleaseUp" => TremoloBarType::ReleaseUp,
                "InvertedDip" => TremoloBarType::InvertedDip,
                "Return" => TremoloBarType::Return,
                "ReleaseDown" => TremoloBarType::ReleaseDown,
                _ => TremoloBarType::Custom,
            };
            let (tick, track) = self.anchor(node, measure);
            self.add_annotation(measure, tick, track, Annotation::TremoloBar(bar));
            return;
        }
        if typ == scoretk_mei_common::ids::TEXT_LINE_TYPE {
            let line_text = text.clone();
            self.add_span(node, measure, SpannerType::TextLine);
            if let Some(spanner) = self.score.spanners.last_mut() {
                spanner.text = Some(line_text);
            }
            return;
        }
        if typ == scoretk_mei_common::ids::INSTRUMENT_CHANGE_TYPE {
            let id = node
                .attribute("label")
                .and_then(|label| {
                    label.strip_prefix(scoretk_mei_common::ids::INSTRUMENT_CHANGE_LABEL)
                })
                .unwrap_or_default();
            let diatonic = node
                .attribute("trans.diat")
                .and_then(|value| value.parse::<i32>().ok());
            let chromatic = node
                .attribute("trans.semi")
                .and_then(|value| value.parse::<i32>().ok());
            let mut change = scoretk_core::model::InstrumentChange::new(text);
            if !id.is_empty() || diatonic.is_some() || chromatic.is_some() {
                let mut instrument = scoretk_core::model::Instrument {
                    id: id.to_owned(),
                    ..Default::default()
                };
                if let (Some(diatonic), Some(chromatic)) = (diatonic, chromatic) {
                    instrument.transpose =
                        Some(scoretk_core::model::Transpose::new(diatonic, chromatic));
                }
                change.instrument = Some(instrument);
            }
            let (tick, track) = self.anchor(node, measure);
            self.add_annotation(measure, tick, track, Annotation::InstrumentChange(change));
            return;
        }
        // Porteur additionnel pour un `TBox` de MuseScore : MEI 5.1 n'a pas
        // d'élément de cadre ancré sur une mesure, mais `<dir>` est un
        // événement de contrôle légal et `@label`/`@type` gardent la position.
        if let Some(index) = typ
            .strip_prefix(scoretk_mei_common::ids::TBOX_TYPE)
            .and_then(|value| value.parse::<usize>().ok())
        {
            let mut tbox = scoretk_core::model::TboxText::new(
                scoretk_core::model::RichText::new(text),
                measure,
            );
            if let Some(frame) = node
                .attribute("label")
                .and_then(|label| label.strip_prefix(scoretk_mei_common::ids::TBOX_FRAME_LABEL))
            {
                let mut fields = frame.split(':');
                tbox.measure = fields
                    .next()
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(measure);
                match fields.next() {
                    Some("Below") => tbox.placement = Placement::Below,
                    _ => tbox.placement = Placement::Above,
                }
                tbox.font_size = fields.next().and_then(|value| value.parse::<f64>().ok());
            }
            let texts = &mut self.score.engraving.tbox_texts;
            if texts.len() <= index {
                texts.resize_with(index + 1, || {
                    scoretk_core::model::TboxText::new(
                        scoretk_core::model::RichText::new(String::new()),
                        0,
                    )
                });
            }
            texts[index] = tbox;
            return;
        }
        let (tick, track) = self.anchor(node, measure);
        if typ.contains("mscore-hairpin") {
            let kind = if typ.contains("cresc") {
                HairpinType::Crescendo
            } else {
                HairpinType::Diminuendo
            };
            self.add_annotation(
                measure,
                tick,
                track,
                Annotation::Other {
                    kind: "hairpin-text".to_owned(),
                    text,
                    placement: convert::place_from_mei(node.attribute("place")),
                },
            );
            let _ = kind;
            return;
        }
        if typ.contains("mscore-system-text") {
            self.add_annotation(
                measure,
                tick,
                track,
                Annotation::SystemText(SystemText::new(text)),
            );
        } else {
            self.add_annotation(
                measure,
                tick,
                track,
                Annotation::StaffText(StaffText::new(text)),
            );
        }
    }

    /// `MeiImporter::readTempo` (`meiimporter.cpp:3083`).
    fn add_tempo(&mut self, node: &Element, measure: usize) {
        let text = node.attribute("mm").map(str::to_owned).unwrap_or_else(|| {
            // Mixed content: MuseScore writes a SMuFL `<rend>` glyph before
            // the plain text (`tempoFromMEI`, meiconverter.cpp:3327).
            let mut text = String::new();
            for child in &node.children {
                if child.name == "rend" || child.name == "symbol" {
                    text.push_str(&crate::lines_of(child));
                }
            }
            let plain = node.text_trimmed();
            if !text.is_empty() && !plain.is_empty() {
                // `<rend glyph.auth="smufl"></rend> = 80` : le glyphe et
                // le texte sont séparés par un espace dans le modèle.
                text.push(' ');
            }
            text.push_str(plain);
            text
        });
        let bpm = node
            .attribute("midi.bpm")
            .and_then(|value| value.parse::<f64>().ok());
        let (tick, track) = self.anchor(node, measure);
        let mut tempo = Tempo::new(text);
        // `@midi.bpm` is beats per minute; the pivot stores beats per second.
        tempo.beats_per_second = bpm.map(|value| value / 60.0);
        self.add_annotation(measure, tick, track, Annotation::Tempo(tempo));
    }

    /// `MeiImporter::readReh` (`meiimporter.cpp:2998`).
    fn add_rehearsal(&mut self, node: &Element, measure: usize) {
        let text = crate::lines_of(node);
        if text.is_empty() {
            return;
        }
        let (tick, track) = self.anchor(node, measure);
        self.add_annotation(
            measure,
            tick,
            track,
            Annotation::RehearsalMark(RehearsalMark::new(text)),
        );
    }

    /// `MeiImporter::readFermata` (`meiimporter.cpp:2649`).
    fn add_fermata(&mut self, node: &Element, measure: usize) {
        let kind = match node.attribute("form").unwrap_or("-normal") {
            "short" | "angled" => FermataType::Short,
            "long" | "square" => FermataType::Long,
            _ => FermataType::Normal,
        };
        let (tick, track) = self.anchor(node, measure);
        self.add_annotation(
            measure,
            tick,
            track,
            Annotation::Fermata(Fermata::new(kind)),
        );
    }

    /// `MeiImporter::readArtic` (`meiimporter.cpp:1720`).
    fn add_articulation(&mut self, node: &Element, parent: &Element, measure: usize) {
        let kind = articulation_kind(node.attribute("artic").unwrap_or_default());
        // `<artic>` enfant d'un événement : MEI 5.1 `att.articulated`
        // s'applique à cet événement, pas au dernier accord de la portée.
        // L'`xml:id` du parent (ou `@startid`) donne l'ancrage exact.
        // `mei_artic` n'a pas `att.startEndId` (RNG) : l'ancrage vient de
        // l'événement parent. `xml:id` est lu comme `id` par l'arbre XML
        // (préfixe de namespace retiré) ; pour un `<chord>` sans id, la
        // première `<note>` enfant porte l'identifiant de l'accord.
        let id = node
            .attribute("startid")
            .or_else(|| parent.attribute("id"))
            .or_else(|| {
                parent
                    .children_named("note")
                    .next()
                    .and_then(|note| note.attribute("id"))
            })
            .map(|id| id.trim_start_matches('#'));
        let (tick, track) = id
            .and_then(|id| self.id_events.get(id))
            .map(|(_, track, tick)| (*tick, *track))
            .unwrap_or_else(|| self.anchor(node, measure));
        let position = self.score.measures[measure]
            .segments
            .iter()
            .position(|segment| segment.tick == tick && segment.kind == SegmentType::ChordRest);
        let cr = position.and_then(|position| {
            self.score.measures[measure].segments[position].element_mut(track)
        });
        if let Some(SegmentItem::ChordRest(cr)) = cr {
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                chord.articulations.push(Articulation {
                    kind,
                    ..Articulation::new(ArticulationType::Staccato)
                });
            }
        }
    }

    /// `MeiImporter::readArpeg` (`meiimporter.cpp:2431`).
    fn add_arpeggio(&mut self, node: &Element, measure: usize) {
        let (tick, track) = self.anchor(node, measure);
        if let Some(cr) = self.chord_rest_at_mut(measure, tick, track) {
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                chord.arpeggio = Some(Arpeggio::new(ArpeggioType::Normal));
            }
        }
    }

    /// `MeiImporter::readFing` (`meiimporter.cpp:2691`).
    fn add_fingering(&mut self, node: &Element, measure: usize) {
        let text = crate::lines_of(node);
        let (_, track) = self.anchor(node, measure);
        if let Some(cr) = self.last_chord_rest_mut(measure, track) {
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                if let Some(id) = chord.notes.first().copied() {
                    if id.index() < self.score.notes.len() {
                        self.score.notes[id.index()]
                            .fingerings
                            .push(Fingering::new(text));
                    }
                }
            }
        }
    }

    /// `MeiImporter::readHarm` (`meiimporter.cpp:2795`).
    fn add_harmony(&mut self, node: &Element, measure: usize) {
        if let Some(fb) = node.child("fb") {
            if fb.attribute("type") == Some(scoretk_mei_common::ids::FIGURED_BASS_TYPE) {
                let text = fb.child("f").map(crate::lines_of).unwrap_or_default();
                let mut figure = FiguredBass::new();
                figure.items = decode_figured_bass(&text);
                let (tick, track) = self.anchor(node, measure);
                self.add_annotation(measure, tick, track, Annotation::FiguredBass(figure));
                return;
            }
        }
        let text = crate::lines_of(node);
        if text.is_empty() {
            return;
        }
        let (tick, track) = self.anchor(node, measure);
        self.add_annotation(
            measure,
            tick,
            track,
            Annotation::Harmony(Harmony::new(text)),
        );
    }

    /// `<fb>`/`<f>` (MEI 5.1 `mei_fb`, Guidelines §10). Without our `@type`
    /// the element follows the 4.7.4 best-effort path and is not read.
    fn add_figured_bass(&mut self, node: &Element, measure: usize) {
        if node.attribute("type") != Some(scoretk_mei_common::ids::FIGURED_BASS_TYPE) {
            return;
        }
        let text = node.child("f").map(crate::lines_of).unwrap_or_default();
        let mut figure = FiguredBass::new();
        figure.items = decode_figured_bass(&text);
        let (tick, track) = self.anchor(node, measure);
        self.add_annotation(measure, tick, track, Annotation::FiguredBass(figure));
    }

    /// `MeiImporter::readBreath`/`readCaesura` (`:2461`, `:2486`).
    fn add_breath(&mut self, node: &Element, measure: usize) {
        let (tick, track) = self.anchor(node, measure);
        let type_name = node
            .attribute("type")
            .and_then(|value| value.strip_prefix(scoretk_mei_common::ids::BREATH_TYPE));
        let kind = match type_name {
            Some("Comma") => BreathType::Comma,
            Some("Caesura") => BreathType::Caesura,
            Some("CaesuraCurved") => BreathType::CaesuraCurved,
            Some("CaesuraShort") => BreathType::CaesuraShort,
            Some("CaesuraThick") => BreathType::CaesuraThick,
            Some("CaesuraSingle") => BreathType::CaesuraSingle,
            Some("Tick") => BreathType::Tick,
            Some("Upbow") => BreathType::Upbow,
            Some("Salzedo") => BreathType::Salzedo,
            _ => {
                if node.name == "caesura" {
                    BreathType::Caesura
                } else {
                    BreathType::Comma
                }
            }
        };
        let mut breath = Breath {
            kind,
            placement: Placement::Above,
            pause_ms: None,
        };
        breath.placement = convert::place_from_mei(node.attribute("place"));
        let staff_count = self.score.staves.len().max(1);
        // `<breath>`/`<caesura>` est un fait distinct de la note au même tick :
        // `set_element` dans un segment existant écraserait le `ChordRest` et
        // ferait perdre la note (v4/copypaste_parts). MEI autorise plusieurs
        // éléments à un même `tstamp` (`att.timestamp`, Guidelines §10).
        let mut segment = Segment::new(SegmentType::Breath, tick, staff_count);
        segment.set_element(track, SegmentItem::Breath(breath));
        self.score.measures[measure].add_segment(segment);
    }

    /// `MeiImporter::readOrnam` / `readMordent` / `readTurn` / `readTrill`.
    fn add_ornament(&mut self, node: &Element, measure: usize, kind: OrnamentType) {
        // `@glyph.name` SMuFL est le porteur MEI 5.1 de la variante barrée
        // (`meiconverter.cpp:3722-3725`) : il est lu avant tout jeton privé.
        let smufl = (node.name == "turn"
            && node.attribute("glyph.name") == Some("ornamentTurnSlash"))
        .then_some(OrnamentType::TurnSlash);
        let kind = smufl
            .or_else(|| {
                node.attribute("type")
                    .and_then(|value| value.strip_prefix(scoretk_mei_common::ids::ORNAMENT_TYPE))
                    .and_then(|name| match name {
                        "TrillMark" => Some(OrnamentType::TrillMark),
                        "Turn" => Some(OrnamentType::Turn),
                        "InvertedTurn" => Some(OrnamentType::InvertedTurn),
                        "Mordent" => Some(OrnamentType::Mordent),
                        "InvertedMordent" => Some(OrnamentType::InvertedMordent),
                        "TurnSlash" => Some(OrnamentType::TurnSlash),
                        "VerticalTurn" => Some(OrnamentType::VerticalTurn),
                        "InvertedVerticalTurn" => Some(OrnamentType::InvertedVerticalTurn),
                        _ => None,
                    })
            })
            .unwrap_or(kind);
        let (tick, track) = self.anchor(node, measure);
        if let Some(cr) = self.chord_rest_at_mut(measure, tick, track) {
            if let ChordRestKind::Chord(chord) = &mut cr.kind {
                chord.ornaments.push(Ornament::new(kind));
            }
        }
    }

    /// `MeiImporter::readRepeatMark` (`meiimporter.cpp:3029`).
    fn add_repeat_mark(&mut self, node: &Element, measure: usize) {
        let func = node.attribute("func").unwrap_or_default();
        let typed = node.attribute("type").unwrap_or_default();
        let marker_suffix =
            convert::get_type_value_with_prefix(typed, scoretk_mei_common::ids::MARKER_TYPE);
        let jump_suffix =
            convert::get_type_value_with_prefix(typed, scoretk_mei_common::ids::JUMP_TYPE);
        let text = crate::lines_of(node);
        // `att.staff` (`mei_repeatMark`) est le porteur standard de la portée
        // d'un marqueur/saut ; 4.7.4 ne l'écrit pas, nos sorties additives si.
        let track = node
            .attribute("staff")
            .and_then(|value| value.parse::<u8>().ok())
            .filter(|staff| *staff > 0)
            .map(|staff| Track::new(StaffId::from_index(staff as usize - 1), 0))
            .unwrap_or_else(|| Track::from_raw(0));
        let kind = match marker_suffix {
            Some(suffix) => Some(convert::marker_type_from_mei(suffix)),
            None => match func {
                "segno" => Some(MarkerType::Segno),
                "coda" => Some(MarkerType::Coda),
                "fine" => Some(MarkerType::Fine),
                _ => None,
            },
        };
        if let Some(kind) = kind {
            // A 4.7.4 reference stores the internal label as the element
            // text; this port stores the printed words there and the label
            // in `@label`. Accept both forms.
            let label = node
                .attribute("label")
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .or_else(|| (!text.is_empty()).then(|| text.clone()))
                .unwrap_or_else(|| {
                    marker_suffix
                        .map(|_| convert::marker_type_to_mei(kind))
                        .unwrap_or(func)
                        .to_owned()
                });
            let marker = Marker {
                kind,
                label: label.clone(),
                text: if text.is_empty() {
                    label.clone()
                } else {
                    text.clone()
                },
                placement: Placement::Above,
                track,
                tick: None,
                visible: true,
            };
            self.score.measures[measure]
                .repeat_marks
                .push(scoretk_core::model::RepeatMark::Marker(marker));
        } else if func.contains("daCapo") || func.contains("dalSegno") {
            let jump_kind = jump_suffix.map(convert::jump_type_from_mei).unwrap_or(
                if func.contains("daCapo") {
                    scoretk_core::model::JumpType::Dc
                } else {
                    scoretk_core::model::JumpType::Ds
                },
            );
            // MuseScore 4.7.4 writes the target as the element text; this
            // port writes the printed words there and the target in the
            // standard `@label`. Accept both forms when reading.
            let jump_to = node
                .attribute("label")
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .or_else(|| (!text.is_empty()).then(|| text.clone()))
                .unwrap_or_else(|| {
                    if jump_kind.is_da_capo() {
                        "start"
                    } else {
                        "segno"
                    }
                    .to_owned()
                });
            let mut jump = scoretk_core::model::Jump::new(
                text,
                jump_to.to_owned(),
                String::new(),
                String::new(),
                Placement::Above,
                track,
            );
            jump.kind = jump_kind;
            self.score.measures[measure]
                .repeat_marks
                .push(scoretk_core::model::RepeatMark::Jump(jump));
        }
    }

    /// `MeiImporter::addSpannerEnds` (`meiimporter.cpp:3562`).
    pub(crate) fn add_spanner_ends(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        for item in pending {
            let end = item
                .end_id
                .as_deref()
                .and_then(|id| self.id_events.get(id.trim_start_matches('#')))
                .copied()
                .or_else(|| {
                    item.end_tstamp.map(|stamp| {
                        let den = convert::tstamp_denominator(&self.score.measures[item.measure]);
                        (
                            item.measure,
                            item.start.1,
                            self.score.measures[item.measure].start_tick
                                + convert::tstamp_to_fraction(stamp, den),
                        )
                    })
                });
            let (tick, track) = end
                .map(|(_, track, tick)| (tick, track))
                .unwrap_or((item.start.0, item.start.1));
            let mut spanner = Spanner::new(
                item.kind,
                SpannerAnchor::new(item.start.0, item.start.1),
                SpannerAnchor::new(tick, track),
            );
            spanner.number = item.number;
            spanner.notation = item.placement.map(|placement| {
                SpannerNotation::Slur(Slur {
                    placement: Some(placement),
                    visible: true,
                })
            });
            self.score.add_spanner(spanner);
        }
        let ties = std::mem::take(&mut self.pending_ties);
        for (start, end, up) in ties {
            let (Some(start), Some(end)) = (
                self.id_notes.get(&start).copied(),
                self.id_notes.get(&end).copied(),
            ) else {
                continue;
            };
            if start.index() >= self.score.notes.len() || end.index() >= self.score.notes.len() {
                continue;
            }
            self.score.notes[start.index()].tie_forward = Some(end);
            self.score.notes[start.index()].tie_up = up;
            self.score.notes[end.index()].tie_back = Some(start);
        }
    }

    /// `MeiImporter::readVerses` (`meiimporter.cpp:2248`).
    pub(crate) fn read_verses(
        &mut self,
        parent: &Element,
        measure: usize,
        track: Track,
        _ticks: &mut Fraction,
    ) {
        for verse in parent.children_named("verse") {
            let number = verse
                .attribute("n")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1);
            // `mei_verse` porte le libellé du couplet dans un enfant `<label>`
            // (MEI 5.1 `model.labelLike`) : il s'ajoute à toutes les syllabes
            // de ce couplet, comme le fait `\set stanza` côté LilyPond.
            let key = (track.staff().index(), track.voice(), number);
            let stanza = verse
                .child_text("label")
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .or_else(|| self.verse_stanzas.get(&key).cloned());
            if let Some(label) = &stanza {
                self.verse_stanzas.insert(key, label.clone());
            }
            for syl in verse.children_named("syl") {
                let text = crate::lines_of(syl);
                // `@wordpos="m"` est le porteur MEI 5.1 d'une syllabe
                // médiane ; `@con="m"` reste accepté pour les encodages
                // MuseScore 4.7.4 historiques.
                let syllabic = match (syl.attribute("wordpos"), syl.attribute("con")) {
                    (Some("m"), _) => LyricsSyllabic::Middle,
                    (_, Some("u")) => LyricsSyllabic::Begin,
                    (_, Some("m")) => LyricsSyllabic::Middle,
                    (_, Some("t")) => LyricsSyllabic::End,
                    _ => LyricsSyllabic::Single,
                };
                if let Some(cr) = self.last_chord_rest_mut(measure, track) {
                    let mut lyrics = Lyrics::new(number.saturating_sub(1), syllabic, text);
                    lyrics.stanza = stanza.clone();
                    cr.lyrics.push(lyrics);
                }
            }
        }
    }
}
