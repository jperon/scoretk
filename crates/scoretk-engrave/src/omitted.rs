// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Visible elements of the model that the engraver does not draw.
//!
//! The rule is: every visible sign read into the model is either drawn or
//! listed here. The report is computed on demand from the score; an ordinary
//! engraving pays nothing for it.
//!
//! The `match`es below are exhaustive on purpose (no `_` arm): a new model
//! variant must not compile until someone says whether it is drawn. Whoever
//! adds the drawing of an element removes its line here.
//!
//! Item names are those of `scoretk_core::model::LayerInventory` when it has
//! one. An item drawn only approximately (another glyph, a plain double bar)
//! is listed too.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use scoretk_core::model::{
    AccidentalType, Annotation, ArticulationType, BarLineType, BreathType, Chord, ChordRestKind,
    ClefType, ConversionReport, DurationType, Extension, FermataType, Fraction, GraceType, Layers,
    Measure, Note, NoteHeadGroup, NoteHeadType, RehearsalFrame, RepeatMark, Score, SegmentItem,
    SegmentType, SignKind, SpannerNotation, SpannerType, StaffId, TimeSigType, Track, VOICES,
};

use crate::options::EngraveOptions;

/// What the engraver does with a source measure.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    /// Outside the requested measure range.
    Excluded,
    Drawn,
    /// Swallowed by the multi-measure rest of an earlier measure.
    Folded,
}

/// Visible elements of `score` that an engraving with `options` does not draw,
/// one loss per element. Hidden elements, empty texts, and excluded staves,
/// parts and measures are not listed.
///
/// Not covered because it depends on the layout rather than on the score: a
/// tuplet broken across two systems.
pub fn omitted_elements(score: &Score, options: &EngraveOptions) -> ConversionReport {
    let shown: Vec<bool> = score
        .staves
        .iter()
        .enumerate()
        .map(|(index, staff)| {
            score.staff_shown(StaffId::from_raw(index as u32))
                && options.part_shown(staff.part.index())
        })
        .collect();
    let mut walk = Walk {
        score,
        options,
        fates: fates(score, options),
        shown,
        report: ConversionReport::new(),
        drawn_notes: BTreeMap::new(),
        ties: Vec::new(),
    };
    if walk.shown.contains(&true) {
        walk.clefs_in_force();
        for index in 0..score.measures.len() {
            walk.measure(index);
        }
        walk.ties();
        walk.spanners();
        walk.gregorian();
        walk.text_boxes();
    }
    walk.report
}

/// Same range and multi-measure-rest folding as the atom pass.
fn fates(score: &Score, options: &EngraveOptions) -> Vec<Fate> {
    let len = score.measures.len();
    let (start, end) = match options.measure_range {
        Some(range) if !range.is_empty() => (range.start.min(len), range.end.min(len)),
        _ => (0, len),
    };
    let mut fates = alloc::vec![Fate::Excluded; len];
    let mut index = start;
    while index < end {
        let count = usize::from(score.measures[index].multi_measure_rest.unwrap_or(1))
            .max(1)
            .min(end - index);
        fates[index] = Fate::Drawn;
        fates[index + 1..index + count].fill(Fate::Folded);
        index += count;
    }
    fates
}

struct Walk<'a> {
    score: &'a Score,
    options: &'a EngraveOptions,
    fates: Vec<Fate>,
    /// Per staff index.
    shown: Vec<bool>,
    report: ConversionReport,
    /// Visible notes of drawn measures, with their staff.
    drawn_notes: BTreeMap<usize, usize>,
    /// Visible ties: target note, tick and track of the start.
    ties: Vec<(usize, Fraction, Track)>,
}

impl Walk<'_> {
    fn lose(&mut self, layer: Layers, item: &'static str, tick: Fraction, track: Track) {
        self.report.record(layer, item, Some(tick), Some(track));
    }

    fn lose_global(&mut self, layer: Layers, item: &'static str, tick: Option<Fraction>) {
        self.report.record(layer, item, tick, None);
    }

    fn staff_shown(&self, staff: usize) -> bool {
        self.shown.get(staff).copied().unwrap_or(false)
    }

    /// Initial clef of each staff when no clef segment writes it: the staff
    /// default, or the last clef before the engraved range.
    fn clefs_in_force(&mut self) {
        let Some(first) = self.fates.iter().position(|fate| *fate != Fate::Excluded) else {
            return;
        };
        let score = self.score;
        let start = score.measures[first].start_tick;
        for (index, staff) in score.staves.iter().enumerate() {
            if !self.staff_shown(index) || staff.lines == 0 {
                continue;
            }
            let of_staff = |measure: &Measure| {
                let mut clefs = Vec::new();
                for segment in &measure.segments {
                    for (track, item) in segment.iter_elements() {
                        if let SegmentItem::Clef(clef) = item {
                            if track.staff().index() == index {
                                clefs.push((segment.tick, clef.transposed));
                            }
                        }
                    }
                }
                clefs
            };
            if of_staff(&score.measures[first])
                .iter()
                .any(|(tick, _)| *tick == start)
            {
                continue;
            }
            let clef = score.measures[..first]
                .iter()
                .flat_map(of_staff)
                .last()
                .map_or(staff.default_clef.transposed, |(_, clef)| clef);
            if !clef_drawn(clef) {
                let track = Track::from_raw((index * VOICES) as u32);
                self.lose(Layers::METRIC, "clef", start, track);
            }
        }
    }

    fn measure(&mut self, index: usize) {
        let fate = self.fates[index];
        if fate == Fate::Excluded {
            return;
        }
        let score = self.score;
        let measure = &score.measures[index];
        let start = measure.start_tick;
        if measure
            .measure_repeat
            .is_some_and(|mark| mark.count != 1 && self.staff_shown(mark.staff.index()))
        {
            self.lose_global(Layers::METRIC, "measure-repeat", Some(start));
        }
        // Only `Measure::multi_measure_rest` folds; per-staff counts are
        // ignored.
        if measure.multi_measure_rest.is_none()
            && measure
                .mmrests
                .iter()
                .any(|(staff, count)| count > 1 && self.staff_shown(staff.index()))
        {
            self.lose_global(Layers::METRIC, "multi-measure-rest", Some(start));
        }
        if fate == Fate::Drawn {
            self.bar_lines(index);
        } else {
            self.folded_repeat_marks(measure);
        }
        for segment in &measure.segments {
            for annotation in &segment.annotations {
                if crate::measure_repeat::annotation_is_copied(
                    score,
                    index,
                    annotation.track.staff().index(),
                    segment.tick,
                    &annotation.annotation,
                ) {
                    continue;
                }
                self.annotation(
                    index,
                    &segment.annotations,
                    &annotation.annotation,
                    segment.tick,
                    annotation.track,
                );
            }
            let mut mid_bar = false;
            for (track, item) in segment.iter_elements() {
                let staff = track.staff().index();
                if !self.staff_shown(staff) {
                    continue;
                }
                let lines = score.staves[staff].lines;
                let tick = segment.tick;
                match item {
                    SegmentItem::ChordRest(cr) => {
                        if crate::measure_repeat::is_one_bar_repeat(score, index, staff) {
                            // Replaced by the one-bar repeat sign, not an
                            // omitted element.
                            continue;
                        }
                        // Lyrics and tuplets are drawn.
                        match &cr.kind {
                            ChordRestKind::Chord(chord) => {
                                self.chord(chord, cr.duration.kind, fate, tick, track);
                            }
                            ChordRestKind::Rest(rest) => {
                                for grace in &rest.grace_chords {
                                    if self.any_visible(&grace.chord) {
                                        self.lose(Layers::EVENTS, "grace-note", tick, track);
                                    }
                                }
                            }
                        }
                    }
                    SegmentItem::KeySig(_) => {}
                    SegmentItem::TimeSig(time) => {
                        let drawn = match time.kind {
                            TimeSigType::Normal
                            | TimeSigType::FourFour
                            | TimeSigType::AllaBreve => true,
                            TimeSigType::CutBach | TimeSigType::CutTriple => false,
                        };
                        if !drawn && lines > 0 {
                            self.lose(Layers::METRIC, "time-sig", tick, track);
                        }
                    }
                    SegmentItem::Clef(clef) => {
                        if !clef_drawn(clef.transposed) && lines > 0 {
                            self.lose(Layers::METRIC, "clef", tick, track);
                        }
                    }
                    SegmentItem::BarLine(bar) => {
                        // One loss per bar line, not one per staff.
                        if fate == Fate::Drawn
                            && segment.kind == SegmentType::BarLine
                            && !bar_drawn(bar.kind)
                            && !mid_bar
                        {
                            mid_bar = true;
                            self.lose_global(Layers::METRIC, "barline", Some(tick));
                        }
                    }
                    SegmentItem::Breath(breath) => {
                        let glyph = match breath.kind {
                            BreathType::Comma
                            | BreathType::Caesura
                            | BreathType::CaesuraCurved
                            | BreathType::CaesuraShort
                            | BreathType::CaesuraSingle => true,
                            BreathType::CaesuraThick
                            | BreathType::Tick
                            | BreathType::Upbow
                            | BreathType::Salzedo => false,
                        };
                        if !glyph || segment.kind != SegmentType::Breath || fate == Fate::Folded {
                            self.lose(Layers::EVENTS, "breath", tick, track);
                        }
                    }
                }
            }
        }
    }

    fn bar_lines(&mut self, index: usize) {
        let measures = &self.score.measures;
        let measure = &measures[index];
        // A trailing bar line segment replaces the measure's end bar line; it
        // is examined with the other segments.
        let overridden = measure
            .segments
            .iter()
            .rposition(|segment| segment.kind == SegmentType::BarLine)
            .is_some_and(|position| {
                measure.segments[position + 1..]
                    .iter()
                    .all(|segment| segment.kind != SegmentType::ChordRest)
            });
        if !overridden && !bar_drawn(measure.end_bar_line) {
            self.lose_global(Layers::METRIC, "barline-end", Some(measure.end_tick()));
        }
        // A start bar line is only drawn for a repeat.
        let start = measure.start_bar_line;
        let drawn_by_previous = index
            .checked_sub(1)
            .is_some_and(|previous| measures[previous].end_bar_line == start);
        if start != BarLineType::Normal && !start.is_repeat_start() && !drawn_by_previous {
            self.lose_global(Layers::METRIC, "barline-start", Some(measure.start_tick));
        }
    }

    /// Repeat marks are all drawn, except those of a folded measure.
    fn folded_repeat_marks(&mut self, measure: &Measure) {
        for mark in &measure.repeat_marks {
            let (item, visible, tick, track) = match mark {
                RepeatMark::Marker(marker) => ("marker", marker.visible, marker.tick, marker.track),
                RepeatMark::Jump(jump) => ("jump", jump.visible, jump.tick, jump.track),
            };
            if visible {
                self.lose(
                    Layers::METRIC,
                    item,
                    tick.unwrap_or(measure.start_tick),
                    track,
                );
            }
        }
    }

    fn annotation(
        &mut self,
        index: usize,
        siblings: &[scoretk_core::model::SegmentAnnotation],
        annotation: &Annotation,
        tick: Fraction,
        track: Track,
    ) {
        if !annotation.visible() || crate::invisible_items::hidden_fermata(annotation) {
            return;
        }
        let staff = track.staff().index();
        let shown = self.staff_shown(staff);
        // Tempo and rehearsal marks of a staff that is not laid out are moved
        // to the top staff; everything else on such a staff is excluded.
        let system = matches!(
            annotation,
            Annotation::Tempo(_) | Annotation::RehearsalMark(_)
        );
        if !shown && !system {
            return;
        }
        let folded = self.fates[index] == Fate::Folded;
        let empty = annotation.text().is_empty();
        // `Some` when the annotation is not drawn at all.
        let lost = match annotation {
            Annotation::Dynamic(dynamic) => {
                let drawable = crate::dynamic_text::classify(dynamic).is_some();
                let present = !empty
                    || dynamic
                        .markup
                        .as_deref()
                        .is_some_and(|markup| !markup.trim().is_empty());
                (present && (!drawable || folded)).then_some("dynamic")
            }
            Annotation::StaffText(_) => (!empty && folded).then_some("staff-text"),
            Annotation::Expression(_) => (!empty && folded).then_some("expression"),
            Annotation::SystemText(_) => (!empty && folded).then_some("system-text"),
            // A tempo is only drawn on the top staff: its own, or moved there
            // from a staff that is not laid out.
            Annotation::Tempo(tempo) => {
                let top = self.shown.iter().position(|shown| *shown);
                let drawn = !shown
                    || top == Some(staff)
                    || siblings.iter().any(|other| {
                        let other_staff = other.track.staff().index();
                        matches!(&other.annotation, Annotation::Tempo(t)
                            if t.visible && t.text.plain() == tempo.text.plain())
                            && (top == Some(other_staff) || !self.staff_shown(other_staff))
                    });
                (!empty && (!drawn || folded)).then_some("tempo")
            }
            Annotation::RehearsalMark(mark) => {
                let frame = match mark.frame {
                    RehearsalFrame::Rectangle
                    | RehearsalFrame::NoFrame
                    | RehearsalFrame::Circle => true,
                };
                if folded {
                    (!empty).then_some("rehearsal-mark")
                } else {
                    (!empty && !frame).then_some("rehearsal-frame")
                }
            }
            Annotation::InstrumentChange(_) => (!empty && folded).then_some("instrument-change"),
            Annotation::Harmony(harmony) => {
                if harmony.fret_diagram.is_some() {
                    self.lose(Layers::TEXT, "fret-diagram", tick, track);
                }
                let drawn = !harmony.text.is_empty() || !harmony.name.is_empty();
                let present = drawn || harmony.root_tpc != scoretk_core::model::note::tpc::INVALID;
                (present && (!drawn || folded)).then_some("harmony")
            }
            Annotation::Fermata(fermata) => {
                let glyph = match fermata.kind {
                    FermataType::Normal
                    | FermataType::Short
                    | FermataType::Long
                    | FermataType::VeryLong => true,
                    // No outline in the bundled font subset.
                    FermataType::VeryShort
                    | FermataType::LongHenze
                    | FermataType::ShortHenze
                    | FermataType::Curlew => false,
                };
                (fermata.visible && (!glyph || folded)).then_some("fermata")
            }
            Annotation::FiguredBass(fb) => {
                if crate::figured_bass::draws(fb) {
                    None
                } else {
                    Some("figured-bass")
                }
            }
            Annotation::TremoloBar(_) => Some("tremolo-bar"),
            Annotation::Other { .. } => Some("annotation"),
        };
        if let Some(item) = lost {
            let layer = if item == "fermata" || item == "tremolo-bar" {
                Layers::EVENTS
            } else {
                Layers::TEXT
            };
            self.lose(layer, item, tick, track);
        }
    }

    fn any_visible(&self, chord: &Chord) -> bool {
        chord.notes.iter().any(|id| self.score.note(*id).visible)
    }

    fn chord(
        &mut self,
        chord: &Chord,
        duration: DurationType,
        fate: Fate,
        tick: Fraction,
        track: Track,
    ) {
        self.chord_marks(chord, duration, tick, track);
        for id in &chord.notes {
            self.note(*id, duration, fate, tick, track);
        }
        for grace in &chord.grace_chords {
            self.chord_marks(&grace.chord, grace.duration.kind, tick, track);
            for id in &grace.chord.notes {
                self.note(*id, grace.duration.kind, fate, tick, track);
            }
        }
    }

    /// Signs carried by a chord or grace chord. Articulations and ornaments
    /// are drawn, but not all of them.
    fn chord_marks(&mut self, chord: &Chord, duration: DurationType, tick: Fraction, track: Track) {
        for articulation in chord
            .articulations
            .iter()
            .filter(|a| a.visible && !crate::articulations::draws(&a.kind))
        {
            let item = articulation_item(&articulation.kind);
            self.lose(Layers::EVENTS, item, tick, track);
        }
        for _ in chord
            .ornaments
            .iter()
            .filter(|o| o.visible && crate::ornaments::glyph_name(&o.kind).is_none())
        {
            self.lose(Layers::EVENTS, "ornament", tick, track);
        }
        // Drawn on main chords only (`crate::arpeggios`).
        if chord.grace.is_some() && chord.arpeggio.as_ref().is_some_and(|a| a.visible) {
            self.lose(Layers::EVENTS, "arpeggio", tick, track);
        }
        if !self.any_visible(chord) {
            return;
        }
        // Drawn on main chords; a two-chord one only between two chords
        // without beams on their own staff, and is one sign, reported on its
        // first chord (`crate::tremolos`).
        if chord.tremolo.as_ref().is_some_and(|tremolo| {
            chord.grace.is_some()
                || (chord.tremolo_two_chord
                    && tremolo.kind == scoretk_core::model::TremoloKind::Start
                    && !(chord.staff_move == 0
                        && matches!(
                            duration,
                            DurationType::Long
                                | DurationType::Breve
                                | DurationType::Whole
                                | DurationType::Half
                                | DurationType::Quarter
                        )))
        }) {
            self.lose(Layers::EVENTS, "tremolo", tick, track);
        }
        if chord.chord_line.is_some() {
            self.lose(Layers::EVENTS, "chord-line", tick, track);
        }
        // Grace notes are drawn, without the slash of an acciaccatura.
        if chord.grace_slash || chord.grace == Some(GraceType::Acciaccatura) {
            self.lose(Layers::EVENTS, "grace-slash", tick, track);
        }
    }

    fn note(
        &mut self,
        id: scoretk_core::model::NoteId,
        duration: DurationType,
        fate: Fate,
        tick: Fraction,
        track: Track,
    ) {
        let note = self.score.note(id);
        for fingering in &note.fingerings {
            // Those of a hidden note are not carried to the page.
            if fingering.visible
                && !fingering.text.is_empty()
                && !(note.visible && crate::fingerings::draws(fingering))
            {
                self.lose(Layers::TEXT, "fingering", tick, track);
            }
        }
        if !note.visible {
            return;
        }
        if fate == Fate::Drawn {
            self.drawn_notes.insert(id.index(), track.staff().index());
            if let Some(target) = note.tie_forward {
                if note.tie_forward_visible {
                    self.ties.push((target.index(), tick, track));
                }
            }
        }
        if !head_drawn(note, duration) {
            self.lose(Layers::ENGRAVING, "note-head", tick, track);
        }
        if note.parentheses {
            self.lose(Layers::ENGRAVING, "note-parentheses", tick, track);
        }
        if note.ghost {
            self.lose(Layers::ENGRAVING, "ghost-note", tick, track);
        }
        if let Some(accidental) = note.accidental.as_ref().filter(|a| a.visible) {
            // A transposing engraving computes its own accidentals.
            if self.options.transpose_semitones != 0 {
                return;
            }
            // Composite and triple signs (`dom/accidental.cpp:53-63`) and the
            // parentheses/brackets laid out by `TLayout::layoutAccidental`
            // (`rendering/score/tlayout.cpp:521-618`) are drawn. An unknown
            // raw `Other` type still has no glyph, and its brackets cannot be
            // drawn without the sign.
            let glyph = match accidental.kind {
                AccidentalType::None
                | AccidentalType::Flat
                | AccidentalType::Natural
                | AccidentalType::Sharp
                | AccidentalType::DoubleFlat
                | AccidentalType::DoubleSharp
                | AccidentalType::NaturalFlat
                | AccidentalType::NaturalSharp
                | AccidentalType::TripleFlat
                | AccidentalType::TripleSharp => true,
                AccidentalType::Other(_) => false,
            };
            if !glyph {
                self.lose(Layers::ENGRAVING, "accidental", tick, track);
                if accidental.bracket {
                    self.lose(Layers::ENGRAVING, "accidental-bracket", tick, track);
                }
                if accidental.parentheses {
                    self.lose(Layers::ENGRAVING, "accidental-parentheses", tick, track);
                }
            }
        }
    }

    /// A tie is drawn when both ends are drawn on the same staff.
    fn ties(&mut self) {
        for (target, tick, track) in core::mem::take(&mut self.ties) {
            let note = &self.score.notes[target];
            if note.visible
                && note.tie_back_visible
                && self.drawn_notes.get(&target) != Some(&track.staff().index())
            {
                self.lose(Layers::EVENTS, "tie", tick, track);
            }
        }
    }

    fn spanners(&mut self) {
        let score = self.score;
        let drawn = |fate: &Fate| *fate != Fate::Excluded;
        let (Some(first), Some(last)) = (
            self.fates.iter().position(drawn),
            self.fates.iter().rposition(drawn),
        ) else {
            return;
        };
        let from = score.measures[first].start_tick;
        let to = score.measures[last].end_tick();
        for spanner in &score.spanners {
            let start = spanner.start.tick;
            let track = spanner.start.track;
            if !spanner.visible
                || start >= to
                || spanner.end.tick < from
                || crate::measure_repeat::spanner_is_copied(score, spanner)
            {
                continue;
            }
            let (layer, item) = match &spanner.kind {
                SpannerType::Slur => {
                    let hidden = matches!(&spanner.notation,
                        Some(SpannerNotation::Slur(slur)) if !slur.visible);
                    if hidden
                        || (self.has_slur_end(start, track)
                            && self.has_slur_end(spanner.end.tick, track))
                    {
                        continue;
                    }
                    (Layers::EVENTS, "slur")
                }
                // Drawn above the top staff, when it has a text.
                SpannerType::Volta => {
                    if spanner.text.as_deref().is_some_and(|text| !text.is_empty()) {
                        continue;
                    }
                    self.lose(Layers::METRIC, "volta", start, track);
                    continue;
                }
                // Wedges, their texts and text lines are drawn; markup which
                // is not understood is not.
                SpannerType::Hairpin(_) => {
                    let omitted = spanner.hairpin.as_ref().is_some_and(|hairpin| {
                        if hairpin.line {
                            !crate::hairpin_lines::HairpinLine::drawable(hairpin)
                        } else {
                            !crate::hairpin_text::HairpinText::drawable(hairpin)
                        }
                    });
                    if !omitted {
                        continue;
                    }
                    (Layers::EVENTS, "hairpin")
                }
                SpannerType::Ottava(_) => continue,
                // Text written out and arrow ends are not drawn.
                SpannerType::Pedal => {
                    if spanner.pedal.as_ref().is_none_or(crate::lines::pedal_drawn) {
                        continue;
                    }
                    (Layers::EVENTS, "pedal")
                }
                SpannerType::TextLine => {
                    if spanner
                        .text_line
                        .as_ref()
                        .is_some_and(crate::text_lines::drawn)
                    {
                        continue;
                    }
                    (Layers::EVENTS, "text-line")
                }
                SpannerType::Trill => {
                    if matches!(&spanner.notation,
                        Some(SpannerNotation::Trill(trill)) if !crate::lines::trill_drawn(trill.kind))
                    {
                        (Layers::EVENTS, "trill")
                    } else {
                        continue;
                    }
                }
                SpannerType::Glissando => {
                    // One ending on another staff is not drawn.
                    if matches!(&spanner.notation,
                        Some(SpannerNotation::Glissando(glissando)) if !glissando.visible)
                        || spanner.end.track.staff() == track.staff()
                    {
                        continue;
                    }
                    (Layers::EVENTS, "glissando")
                }
                SpannerType::Other(_) => (Layers::EVENTS, "spanner"),
            };
            if self.staff_shown(track.staff().index()) {
                self.lose(layer, item, start, track);
            }
        }
    }

    /// Whether the slur pass finds a chord to anchor `tick` on `track`: any
    /// chord of the voice in the drawn measure holding the tick.
    fn has_slur_end(&self, tick: Fraction, track: Track) -> bool {
        let drawn = || {
            self.score
                .measures
                .iter()
                .zip(&self.fates)
                .filter(|(_, fate)| **fate == Fate::Drawn)
                .map(|(measure, _)| measure)
        };
        drawn()
            .find(|m| m.start_tick <= tick && tick < m.end_tick())
            .or_else(|| drawn().rfind(|m| m.end_tick() == tick))
            .is_some_and(|measure| {
                measure.segments.iter().any(|segment| {
                    segment
                        .chord_rest(track)
                        .is_some_and(|cr| matches!(cr.kind, ChordRestKind::Chord(_)))
                })
            })
    }

    /// Signs of the GABC payload that the derived modern view, which is what
    /// the engraver draws, does not carry. They have no position in that view,
    /// hence no tick, and the measure range cannot filter them.
    fn gregorian(&mut self) {
        // `Extension` is `non_exhaustive`: this cannot be an exhaustive match.
        let Some(Extension::Gregorian(gregorian)) = &self.score.extensions.format else {
            return;
        };
        if !self.staff_shown(0) {
            return;
        }
        for syllable in &gregorian.syllables {
            if syllable.rubric.as_deref().is_some_and(|t| !t.is_empty()) {
                self.lose_global(Layers::EXTENSIONS, "gregorian-rubric", None);
            }
            if syllable
                .above_text
                .as_deref()
                .is_some_and(|t| !t.is_empty())
            {
                self.lose_global(Layers::EXTENSIONS, "gregorian-above-text", None);
            }
            let note_signs = syllable.notes.iter().flat_map(|note| &note.signs);
            for sign in syllable.signs.iter().chain(note_signs) {
                let carried = match sign.kind {
                    // Duration dot, tenuto, ornament (itself not drawn) and
                    // accidental in the derived view.
                    SignKind::PunctumMora
                    | SignKind::HorizontalEpisema
                    | SignKind::Quilisma
                    | SignKind::Alteration => true,
                    SignKind::Ictus
                    | SignKind::Oriscus
                    | SignKind::Virga
                    | SignKind::Stropha
                    | SignKind::Liquescentia
                    | SignKind::Linea
                    | SignKind::Cavum
                    | SignKind::Accent
                    | SignKind::Other => false,
                };
                if !carried {
                    self.lose_global(Layers::EXTENSIONS, "gregorian-sign", None);
                }
            }
        }
    }

    /// The texts of `TBox` frames are only drawn where the frames are laid out
    /// (`vertical_frames.rs`).
    fn text_boxes(&mut self) {
        if crate::vertical_frames::applies(self.score, self.options) {
            return;
        }
        let last = self.score.measures.len().saturating_sub(1);
        for text in &self.score.engraving.tbox_texts {
            let index = text.measure.min(last);
            if self.fates.get(index) == Some(&Fate::Excluded) || text.text.is_blank() {
                continue;
            }
            let tick = self.score.measures.get(index).map(|m| m.start_tick);
            self.lose_global(Layers::ENGRAVING, "tbox-text", tick);
        }
    }
}

fn clef_drawn(clef: ClefType) -> bool {
    match clef {
        ClefType::G
        | ClefType::G8Vb
        | ClefType::G8Va
        | ClefType::G15Mb
        | ClefType::G15Ma
        | ClefType::G1
        | ClefType::C1
        | ClefType::C2
        | ClefType::C3
        | ClefType::C4
        | ClefType::C5
        | ClefType::F
        | ClefType::F8Vb
        | ClefType::F8Va
        | ClefType::F15Mb
        | ClefType::F15Ma
        | ClefType::FBaritone
        | ClefType::FSubbass => true,
        // Drawn as a G clef.
        ClefType::Invalid
        | ClefType::Perc
        | ClefType::Perc2
        | ClefType::Tab
        | ClefType::Tab4
        | ClefType::TabSerif
        | ClefType::Tab4Serif => false,
    }
}

fn bar_drawn(kind: BarLineType) -> bool {
    match kind {
        BarLineType::Normal
        | BarLineType::Double
        | BarLineType::End
        | BarLineType::StartRepeat
        | BarLineType::EndRepeat
        | BarLineType::EndStartRepeat
        | BarLineType::Tick
        | BarLineType::Short
        | BarLineType::Dotted
        | BarLineType::Broken
        | BarLineType::Dashed => true,
        // No equivalent in MuseScore 4.7.4: kept as a plain double bar and
        // still reported as approximate.
        BarLineType::DoubleShort | BarLineType::DoubleDotted => false,
    }
}

/// Whether the head is drawn with its own shape.
fn head_drawn(note: &Note, duration: DurationType) -> bool {
    match &note.head_group {
        NoteHeadGroup::Normal => {
            let head = match note.head {
                NoteHeadType::Auto => duration.head_type(),
                head => head,
            };
            match head {
                NoteHeadType::Auto
                | NoteHeadType::Breve
                | NoteHeadType::Whole
                | NoteHeadType::Half
                | NoteHeadType::Quarter => true,
                NoteHeadType::Cross
                | NoteHeadType::Diamond
                | NoteHeadType::Triangle
                | NoteHeadType::Slash
                | NoteHeadType::Square
                | NoteHeadType::X
                | NoteHeadType::Other(_) => false,
            }
        }
        NoteHeadGroup::Cross
        | NoteHeadGroup::Plus
        | NoteHeadGroup::XCircle
        | NoteHeadGroup::WithX
        | NoteHeadGroup::BrevisAlt
        | NoteHeadGroup::TriangleUp
        | NoteHeadGroup::TriangleDown
        | NoteHeadGroup::Slashed1
        | NoteHeadGroup::Slashed2
        | NoteHeadGroup::Diamond => true,
        // Drawn with the glyph of a neighbouring group.
        NoteHeadGroup::DiamondOld
        | NoteHeadGroup::Circled
        | NoteHeadGroup::CircledLarge
        | NoteHeadGroup::LargeArrow
        | NoteHeadGroup::LargeDiamond
        | NoteHeadGroup::HeavyCross
        | NoteHeadGroup::HeavyCrossHat
        | NoteHeadGroup::Slash
        | NoteHeadGroup::Do
        | NoteHeadGroup::Re
        | NoteHeadGroup::Mi
        | NoteHeadGroup::Fa
        | NoteHeadGroup::Sol
        | NoteHeadGroup::La
        | NoteHeadGroup::Ti
        | NoteHeadGroup::Other(_) => false,
    }
}

fn articulation_item(kind: &ArticulationType) -> &'static str {
    match kind {
        ArticulationType::Staccato => "articulation-staccato",
        ArticulationType::Staccatissimo => "articulation-staccatissimo",
        ArticulationType::Accent => "articulation-accent",
        ArticulationType::Marcato => "articulation-marcato",
        ArticulationType::Tenuto => "articulation-tenuto",
        ArticulationType::Portato => "articulation-portato",
        ArticulationType::SoftAccent => "articulation-soft-accent",
        ArticulationType::SoftAccentStaccato => "articulation-soft-accent-staccato",
        ArticulationType::SoftAccentTenuto => "articulation-soft-accent-tenuto",
        ArticulationType::SoftAccentTenutoStaccato => "articulation-soft-accent-tenuto-staccato",
        ArticulationType::Stress => "articulation-stress",
        ArticulationType::Unstress => "articulation-unstress",
        ArticulationType::Spiccato => "articulation-spiccato",
        ArticulationType::Fermata
        | ArticulationType::FermataShort
        | ArticulationType::FermataLong
        | ArticulationType::FermataVeryShort
        | ArticulationType::FermataVeryLong => "fermata",
        ArticulationType::BreathMark => "breath",
        ArticulationType::Caesura => "articulation-caesura",
        ArticulationType::UpBow => "articulation-up-bow",
        ArticulationType::DownBow => "articulation-down-bow",
        ArticulationType::Harmonic => "articulation-harmonic",
        ArticulationType::Open => "articulation-open",
        ArticulationType::Stopped => "articulation-stopped",
        ArticulationType::SnapPizzicato => "articulation-snap-pizzicato",
        ArticulationType::Other(_) => "articulation",
    }
}
