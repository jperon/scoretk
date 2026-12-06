// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/groups.cpp` et
// `engraving/rendering/score/beamlayout.cpp` de MuseScore Studio 4.7.4,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust) en
// 2026. Les noms suivent le C++ (`Groups::baseBeamMode`,
// `Groups::actualBeamMode`, `BeamLayout::createBeams`).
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

//! Groupes de ligatures pour l'écriture MEI.
//!
//! MEI 5.1 définit `<beam>` comme « a container for a series of explicitly
//! beamed events that begins and ends entirely within a measure »
//! (*Guidelines* 5.1, ch. 5 « CMN », `cmn.html`). Verovio 4.5.1 ne grave une
//! ligature que pour ce conteneur : l'attribut d'identification
//! `type="mscore-beam-*"` n'a aucun effet sur la gravure. Or MuseScore ne
//! stocke pas les objets `Beam` dans le `.mscx` : ils sont créés à la mise en
//! page (`BeamLayout::createBeams`). Les partitions LilyPond, MuseScore,
//! CapXML et Finale arrivent donc au modèle avec `BeamMode::Auto` partout.
//!
//! Ce module reconstitue les groupes de la même manière que
//! `scoretk-musicxml-export/src/beams.rs`, mais ne garde que la frontière des
//! groupes : le writer MEI ouvre `<beam>` sur le premier événement et le ferme
//! sur le dernier. Un groupe ne franchit jamais une limite de mesure, comme
//! `MeiExporter::writeBeam` (`meiexporter.cpp:1163-1166`) l'exige.

use std::collections::BTreeMap;

use scoretk_core::model::{
    BeamMode, ChordRest, DurationType, Fraction, Measure, Score, SegmentItem, SegmentType, TimeSig,
    Track, TupletId, VOICES,
};

/// Rôle d'un événement dans son `<beam>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BeamRole {
    /// Premier événement du groupe : ouvrir `<beam>`.
    Start,
    /// Dernier événement du groupe : fermer `<beam>` après l'événement.
    End,
}

/// Frontières des ligatures, indexées par `(mesure, piste, tick)`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Beams {
    roles: BTreeMap<(usize, u32, Fraction), BeamRole>,
}

impl Beams {
    /// Reconstitue les ligatures de toutes les pistes de la partition.
    pub(crate) fn new(score: &Score) -> Self {
        let mut result = Self::default();
        let tracks = score.staves.len() * VOICES;
        for track in 0..tracks {
            result.compute_track(score, Track::from_raw(track as u32));
        }
        result
    }

    /// Rôle de l'événement, s'il appartient à une ligature d'au moins deux
    /// événements joués (un groupe formé de silences seuls ne porte pas de
    /// `<beam>`).
    pub(crate) fn role(&self, measure: usize, track: Track, tick: Fraction) -> Option<BeamRole> {
        self.roles.get(&(measure, track.raw(), tick)).copied()
    }

    /// `BeamLayout::createBeams` pour une piste, mesure après mesure.
    fn compute_track(&mut self, score: &Score, track: Track) {
        for (measure_index, measure) in score.measures.iter().enumerate() {
            let elements = measure_elements(score, measure, track);
            let time_sig = time_sig_at(score, track.staff(), measure_index, measure);
            let subdivision = beat_subdivision(&elements, measure, &time_sig);
            let mut groups: Vec<Vec<Element>> = Vec::new();
            let mut open: Option<usize> = None;
            let mut first: Option<Element> = None;

            for element in elements {
                let mode = actual_beam_mode(&element, None, measure, &time_sig, &subdivision);
                let beamable = stems_hooks(element.duration) > 0 || element.is_rest;
                if !beamable || mode == BeamMode::None {
                    open = None;
                    first = None;
                    continue;
                }
                if let Some(index) = open {
                    if mode == BeamMode::Begin {
                        open = None;
                    } else {
                        groups[index].push(element);
                        if mode == BeamMode::End {
                            open = None;
                        }
                        continue;
                    }
                }
                match &first {
                    None => first = Some(element),
                    Some(start) => {
                        let continues =
                            matches!(mode, BeamMode::Mid | BeamMode::Begin16 | BeamMode::Begin32);
                        let adjacent = start.tick + start.actual >= element.tick;
                        if !continues && (mode == BeamMode::Begin || !adjacent) {
                            first = Some(element);
                        } else {
                            let mut group = vec![start.clone(), element];
                            open = Some(groups.len());
                            groups.push(std::mem::take(&mut group));
                            first = None;
                        }
                    }
                }
            }
            for group in groups {
                if group.len() < 2 || group.iter().all(|element| element.is_rest) {
                    continue;
                }
                let start = group.first().expect("non-empty group");
                let end = group.last().expect("non-empty group");
                self.roles
                    .insert((measure_index, track.raw(), start.tick), BeamRole::Start);
                self.roles
                    .insert((measure_index, track.raw(), end.tick), BeamRole::End);
            }
        }
    }
}

/// Événement rythmique d'une mesure pour une piste (`Beam::elements()`).
#[derive(Clone, Debug)]
struct Element {
    track: Track,
    tick: Fraction,
    duration: DurationType,
    dots: u8,
    actual: Fraction,
    is_rest: bool,
    mode: BeamMode,
    tuplet: Option<TupletId>,
}

/// Événements d'une mesure dans l'ordre du document.
fn measure_elements(score: &Score, measure: &Measure, track: Track) -> Vec<Element> {
    let mut elements = Vec::new();
    for segment in &measure.segments {
        if segment.kind != SegmentType::ChordRest {
            continue;
        }
        let Some(SegmentItem::ChordRest(chord_rest)) = segment.element(track) else {
            continue;
        };
        elements.push(Element {
            track,
            tick: segment.tick,
            duration: chord_rest.duration.kind,
            dots: chord_rest.duration.dots,
            actual: global_ticks(score, chord_rest),
            is_rest: chord_rest.is_rest(),
            mode: chord_rest.engraving.beam_mode,
            tuplet: chord_rest.tuplet,
        });
    }
    elements
}

/// Nombre de crochets d'une figure (`TDuration::hooks`, `durationtype.h:57`).
fn stems_hooks(kind: DurationType) -> u8 {
    match kind {
        DurationType::Long
        | DurationType::Breve
        | DurationType::Whole
        | DurationType::Half
        | DurationType::Quarter
        | DurationType::Zero
        | DurationType::Measure
        | DurationType::Invalid => 0,
        DurationType::Eighth => 1,
        DurationType::Sixteenth => 2,
        DurationType::ThirtySecond => 3,
        DurationType::SixtyFourth => 4,
        DurationType::OneHundredTwentyEighth => 5,
        DurationType::TwoHundredFiftySixth => 6,
        DurationType::FiveHundredTwelfth => 7,
        DurationType::OneThousandTwentyFourth => 8,
    }
}

/// Durée réelle d'un élément, n-olets appliqués (`ChordRest::ticks`).
fn global_ticks(score: &Score, chord_rest: &ChordRest) -> Fraction {
    let mut ticks = chord_rest
        .ticks
        .unwrap_or_else(|| chord_rest.duration.ticks());
    let mut tuplet = chord_rest.tuplet;
    let mut depth = 0;
    while let Some(id) = tuplet {
        let Some(value) = score.tuplets.get(id.index()) else {
            break;
        };
        if value.ratio.is_zero() || depth >= 32 {
            break;
        }
        ticks /= value.ratio;
        tuplet = value.parent;
        depth += 1;
    }
    ticks
}

/// Signature en vigueur sur une portée (`Staff::timeSig`).
fn time_sig_at(
    score: &Score,
    staff: scoretk_core::model::StaffId,
    measure_index: usize,
    measure: &Measure,
) -> TimeSig {
    let track = Track::new(staff, 0);
    let mut found = None;
    for candidate in score.measures.iter().take(measure_index + 1) {
        for segment in &candidate.segments {
            if segment.tick > measure.start_tick {
                break;
            }
            if segment.kind != SegmentType::TimeSig {
                continue;
            }
            if let Some(SegmentItem::TimeSig(time_sig)) = segment.element(track) {
                found = Some(time_sig.clone());
            }
        }
    }
    found.unwrap_or_else(|| TimeSig::new(4, 4))
}

/// Prépassage de `BeamLayout::createBeams` : durée la plus courte par temps.
fn beat_subdivision(
    elements: &[Element],
    measure: &Measure,
    time_sig: &TimeSig,
) -> BTreeMap<i64, DurationType> {
    let mut subdivision = BTreeMap::new();
    if time_sig.denominator != 4 {
        return subdivision;
    }
    let stretch = time_sig.stretch;
    for element in elements {
        let relative = element.tick - measure.start_tick;
        let beat = quarter_floor(relative * stretch);
        subdivision
            .entry(beat)
            .and_modify(|current: &mut DurationType| {
                if element.duration.ticks() < current.ticks() {
                    *current = element.duration;
                }
            })
            .or_insert(element.duration);
    }
    subdivision
}

fn quarter_floor(value: Fraction) -> i64 {
    let quarters = value * Fraction::from_integer(4);
    quarters.numerator() / quarters.denominator()
}

fn on_beat(value: Fraction) -> bool {
    (value * Fraction::from_integer(4)).denominator() == 1
}

/// `Groups::actualBeamMode`, avec le contexte de la mesure.
fn actual_beam_mode(
    element: &Element,
    previous: Option<&Element>,
    measure: &Measure,
    time_sig: &TimeSig,
    subdivision: &BTreeMap<i64, DurationType>,
) -> BeamMode {
    if element.is_rest && element.mode == BeamMode::Auto {
        return BeamMode::None;
    }
    if !element.is_rest && stems_hooks(element.duration) == 0 {
        return BeamMode::None;
    }
    let mut mode = base_beam_mode(element, previous, measure, time_sig, None);
    if mode == BeamMode::Auto {
        let relative = element.tick - measure.start_tick;
        if relative.is_zero() {
            return BeamMode::Begin;
        }
        let tick = relative * time_sig.stretch;
        if time_sig.denominator == 4 && on_beat(tick) {
            let beat = quarter_floor(tick);
            let current = subdivision.get(&beat);
            let before = subdivision.get(&(beat - 1));
            let shortest = match (current, before) {
                (Some(left), Some(right)) => Some(if left.ticks() <= right.ticks() {
                    *left
                } else {
                    *right
                }),
                (Some(value), None) | (None, Some(value)) => Some(*value),
                (None, None) => None,
            };
            if let Some(shortest) = shortest {
                mode = base_beam_mode(element, previous, measure, time_sig, Some(shortest));
            }
        }
    }
    if mode == BeamMode::Auto {
        BeamMode::Mid
    } else {
        mode
    }
}

/// `Groups::baseBeamMode` (`groups.cpp:126-175`).
fn base_beam_mode(
    element: &Element,
    previous: Option<&Element>,
    measure: &Measure,
    time_sig: &TimeSig,
    duration_override: Option<DurationType>,
) -> BeamMode {
    if element.mode != BeamMode::Auto {
        return element.mode;
    }
    let duration = duration_override.unwrap_or(element.duration);
    let actual = duration_override.map_or(element.actual, |kind| kind.ticks());
    if !actual.is_positive() {
        return BeamMode::Auto;
    }
    let relative = element.tick - measure.start_tick;
    let max_tick_len = previous.map_or(actual, |other| actual.max(other.actual));
    let mut smallest = Fraction::new(1, 8);
    let limit = Fraction::new(1, 32);
    loop {
        let divides = (relative / smallest).denominator() == 1;
        if smallest <= max_tick_len && divides {
            break;
        }
        smallest /= Fraction::from_integer(2);
        if smallest < limit {
            smallest = actual;
            break;
        }
    }
    let big_beat = figure_of(smallest);
    let groups = Groups::of(time_sig);
    let mut tick = relative * time_sig.stretch;
    if measure.start_tick.is_zero() && measure.len < measure.nominal_len {
        tick += measure.nominal_len - measure.len;
    }
    let by_type = groups.beam_mode(tick, duration);
    let by_position = groups.beam_mode(tick, big_beat);
    let mut value = if by_type == BeamMode::Auto {
        by_position
    } else {
        by_type
    };
    if value == BeamMode::Auto && !tick.is_zero() {
        if let Some(other) = previous {
            if element.tuplet != other.tuplet
                && element.duration == other.duration
                && element.dots == other.dots
            {
                value = if is_eighth_or_longer(duration) {
                    groups.beam_mode(tick, DurationType::Sixteenth)
                } else if duration == DurationType::Sixteenth {
                    groups.beam_mode(tick, DurationType::ThirtySecond)
                } else {
                    groups.beam_mode(tick, DurationType::SixtyFourth)
                };
            }
        }
        if !element.track.raw().is_multiple_of(VOICES as u32) {
            if let Some(other) = previous {
                if other.tick + other.actual < element.tick && other.tuplet.is_none() {
                    value = BeamMode::Begin;
                }
            }
        }
    }
    value
}

fn is_eighth_or_longer(kind: DurationType) -> bool {
    matches!(
        kind,
        DurationType::Long
            | DurationType::Breve
            | DurationType::Whole
            | DurationType::Half
            | DurationType::Quarter
            | DurationType::Eighth
            | DurationType::Measure
    )
}

/// Groupes de ligature par défaut de `groups.cpp` (`noteGroups`).
struct Groups {
    nodes: Vec<(Fraction, u16)>,
}

impl Groups {
    fn of(time_sig: &TimeSig) -> Self {
        if let Some(nodes) = &time_sig.groups {
            return Self {
                nodes: nodes
                    .iter()
                    .map(|(position, action)| (Fraction::new(i64::from(*position), 32), *action))
                    .collect(),
            };
        }
        if let Some(nodes) = default_groups((time_sig.numerator, time_sig.denominator)) {
            return Self {
                nodes: nodes
                    .iter()
                    .map(|(position, action)| (Fraction::new(i64::from(*position), 32), *action))
                    .collect(),
            };
        }
        let unit = match time_sig.denominator {
            2 => Fraction::new(16, 32),
            4 => Fraction::new(8, 32),
            8 => Fraction::new(4, 32),
            16 => Fraction::new(2, 32),
            _ => Fraction::new(1, 32),
        };
        let nodes = (1..time_sig.numerator)
            .map(|index| (unit * Fraction::from_integer(i64::from(index)), 0x111))
            .collect();
        Self { nodes }
    }

    fn beam_mode(&self, tick: Fraction, duration: DurationType) -> BeamMode {
        let shift = match duration {
            DurationType::Eighth => 0,
            DurationType::Sixteenth => 4,
            DurationType::ThirtySecond
            | DurationType::SixtyFourth
            | DurationType::OneHundredTwentyEighth
            | DurationType::TwoHundredFiftySixth
            | DurationType::FiveHundredTwelfth
            | DurationType::OneThousandTwentyFourth => 8,
            _ => return BeamMode::Auto,
        };
        for (position, action) in &self.nodes {
            if *position < tick {
                continue;
            }
            if *position > tick {
                break;
            }
            return match (action >> shift) & 0xf {
                1 => BeamMode::Begin,
                2 => BeamMode::Begin16,
                3 => BeamMode::Begin32,
                _ => BeamMode::Auto,
            };
        }
        BeamMode::Auto
    }
}

/// `noteGroups` de `groups.cpp`, positions en trente-deuxièmes de ronde.
fn default_groups((numerator, denominator): (i32, i32)) -> Option<&'static [(i32, u16)]> {
    let nodes: &'static [(i32, u16)] = match (numerator, denominator) {
        (2, 2) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x111),
            (20, 0x200),
            (24, 0x110),
            (28, 0x200),
        ],
        (3, 2) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x111),
            (20, 0x200),
            (24, 0x110),
            (28, 0x200),
            (32, 0x111),
            (36, 0x200),
            (40, 0x110),
            (44, 0x200),
        ],
        (4, 2) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x111),
            (20, 0x200),
            (24, 0x110),
            (28, 0x200),
            (32, 0x111),
            (36, 0x200),
            (40, 0x110),
            (44, 0x200),
            (48, 0x111),
            (52, 0x200),
            (56, 0x110),
            (60, 0x200),
        ],
        (2, 4) => &[(4, 0x200), (8, 0x111), (12, 0x200)],
        (3, 4) => &[
            (4, 0x200),
            (8, 0x111),
            (12, 0x200),
            (16, 0x111),
            (20, 0x200),
        ],
        (4, 4) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x111),
            (20, 0x200),
            (24, 0x110),
            (28, 0x200),
        ],
        (5, 4) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x110),
            (20, 0x200),
            (24, 0x111),
            (28, 0x200),
            (32, 0x110),
            (36, 0x200),
        ],
        (6, 4) => &[
            (4, 0x200),
            (8, 0x110),
            (12, 0x200),
            (16, 0x110),
            (20, 0x200),
            (24, 0x111),
            (28, 0x200),
            (32, 0x110),
            (36, 0x200),
            (40, 0x110),
            (44, 0x200),
        ],
        (3, 8) => &[(4, 0x200), (8, 0x200)],
        (5, 8) => &[(4, 0x200), (8, 0x200), (12, 0x111), (16, 0x200)],
        (6, 8) => &[
            (4, 0x200),
            (8, 0x200),
            (12, 0x111),
            (16, 0x200),
            (20, 0x200),
        ],
        (7, 8) => &[
            (4, 0x200),
            (8, 0x200),
            (12, 0x111),
            (16, 0x200),
            (20, 0x111),
            (24, 0x200),
        ],
        (9, 8) => &[
            (4, 0x200),
            (8, 0x200),
            (12, 0x111),
            (16, 0x200),
            (20, 0x200),
            (24, 0x111),
            (28, 0x200),
            (32, 0x200),
        ],
        (12, 8) => &[
            (4, 0x200),
            (8, 0x200),
            (12, 0x111),
            (16, 0x200),
            (20, 0x200),
            (24, 0x111),
            (28, 0x200),
            (32, 0x200),
            (36, 0x111),
            (40, 0x200),
            (44, 0x200),
        ],
        _ => return None,
    };
    Some(nodes)
}

fn figure_of(value: Fraction) -> DurationType {
    if value >= Fraction::new(1, 4) {
        DurationType::Quarter
    } else if value >= Fraction::new(1, 8) {
        DurationType::Eighth
    } else if value >= Fraction::new(1, 16) {
        DurationType::Sixteenth
    } else {
        DurationType::ThirtySecond
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoretk_core::model::{ChordRestKind, Duration, Note, Part};

    fn score_with_eighths(mode: BeamMode) -> (Score, Track) {
        let mut score = Score::new();
        let part = score.add_part(Part::new("Piano", "Pno"));
        let staff = score.add_staff(part);
        let track = Track::new(staff, 0);
        let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
        for (index, pitch) in [60, 62].into_iter().enumerate() {
            let mut chord_rest = ChordRest::chord(Duration::new(DurationType::Eighth));
            chord_rest.engraving.beam_mode = mode;
            let note = score.add_note(Note::new(pitch, 14));
            if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
                chord.notes = vec![note];
            }
            let mut segment = scoretk_core::model::Segment::new(
                SegmentType::ChordRest,
                Fraction::new(index as i64, 8),
                1,
            );
            segment.set_element(track, SegmentItem::ChordRest(chord_rest));
            measure.add_segment(segment);
        }
        score.add_measure(measure);
        (score, track)
    }

    #[test]
    fn auto_eighths_are_grouped_within_a_beat() {
        let (score, track) = score_with_eighths(BeamMode::Auto);
        let beams = Beams::new(&score);
        assert_eq!(beams.role(0, track, Fraction::ZERO), Some(BeamRole::Start));
        assert_eq!(
            beams.role(0, track, Fraction::new(1, 8)),
            Some(BeamRole::End)
        );
    }

    #[test]
    fn explicit_none_breaks_the_group() {
        let (score, track) = score_with_eighths(BeamMode::None);
        let beams = Beams::new(&score);
        assert_eq!(beams.role(0, track, Fraction::ZERO), None);
        assert_eq!(beams.role(0, track, Fraction::new(1, 8)), None);
    }

    #[test]
    fn a_group_never_crosses_a_measure_boundary() {
        let (mut score, track) = score_with_eighths(BeamMode::Auto);
        for (index, segment) in score.measures[0].segments.iter_mut().enumerate() {
            if let Some(SegmentItem::ChordRest(chord)) = segment.element_mut(track) {
                chord.engraving.beam_mode = if index == 0 {
                    BeamMode::Begin
                } else {
                    BeamMode::End
                };
            }
        }
        let mut measure = Measure::new(1, Fraction::new(4, 4), Fraction::new(4, 4));
        let mut segment =
            scoretk_core::model::Segment::new(SegmentType::ChordRest, Fraction::new(4, 4), 1);
        let mut chord_rest = ChordRest::chord(Duration::new(DurationType::Eighth));
        chord_rest.engraving.beam_mode = BeamMode::End;
        let note = score.add_note(Note::new(64, 16));
        if let ChordRestKind::Chord(chord) = &mut chord_rest.kind {
            chord.notes = vec![note];
        }
        segment.set_element(track, SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
        score.add_measure(measure);

        let beams = Beams::new(&score);
        assert_eq!(beams.role(0, track, Fraction::ZERO), Some(BeamRole::Start));
        assert_eq!(beams.role(1, track, Fraction::new(4, 4)), None);
    }

    #[test]
    fn a_single_short_note_has_no_beam() {
        let (mut score, track) = score_with_eighths(BeamMode::Auto);
        score.measures[0].segments.pop();
        let beams = Beams::new(&score);
        assert_eq!(beams.role(0, track, Fraction::ZERO), None);
    }
}
