// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/slurtielayout.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Ties and phrasing slurs, resolved against the compact atoms.
//!
//! The model keeps a tie as a pair of [`NoteId`] links between notes
//! (`engraving/dom/tie.h`) and a slur as a [`SpannerType::Slur`] spanner. The
//! page pass only knows atoms, so the curve endpoints travel with the measures
//! they span: [`attach`] resolves them once per staff, [`place_system`] turns
//! the part of each curve drawn on one system into a filled Bézier outline.
//! Shapes and thicknesses follow `SlurTieLayout::computeBezier` and
//! `computeMidThickness` (`slurtielayout.cpp:2638-2862`, `:3176-3204`).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use scoretk_core::model::{
    Chord, ChordRestKind, Fraction, NoteId, Placement, Score, SegmentItem, SpannerNotation,
    SpannerType, Tick,
};

use crate::articulations::EventSigns;
use crate::atoms::{Atom, AtomKind, MeasureAtom};
use crate::display::{CurvePath, DisplayItem, DisplayList, ItemKind};
use crate::identity::NoteIdentity;
use crate::slur_direction::{cross_beamed, slur_up, SlurEnd};
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};
use crate::tie_direction::TieNote;

/// Shortest tie considered normal (`minTieLength`, `styledef.cpp:569`: 1 sp).
const MIN_TIE_LENGTH: i32 = SP;
/// Below this length the thickness tapers (`computeMidThickness`,
/// `slurtielayout.cpp:3190`: `shortTieLimit = 4`).
const SHORT_TIE_LIMIT: i32 = 4 * SP;
/// Horizontal gap between a stem and a slur end anchored on it
/// (`stemOffsetX` = 0.35 sp, floored by `minOffset` = 0.2 sp,
/// `slurtielayout.cpp:360-361,493,546`).
const STEM_OFFSET: i32 = SP * 35 / 100;
/// Clearance between a slur anchor and a beam's outer edge
/// (`beamClearance` = 0.35 sp, floored by `minOffset` = 0.2 sp,
/// `slurtielayout.cpp:363-364, 586-590, 738-742`).
const BEAM_CLEARANCE: i32 = SP * 35 / 100;
/// Horizontal inset of a beam-side anchor from the stem
/// (`beamAnchorInset` = 0.15 sp, `slurtielayout.cpp:364, 596, 745`).
const BEAM_ANCHOR_INSET: i32 = SP * 15 / 100;

/// Which kind of curve an outline draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    Tie,
    Slur,
}

/// One end of a curve, in atom coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveEnd {
    /// 0-based measure ordinal (`MeasureAtom::ordinal`).
    pub measure: usize,
    /// Source segment index in the measure.
    pub segment: u16,
    /// Voice (0..3).
    pub voice: u8,
    /// Note identity for ties; `None` when the end anchors on a chord.
    pub note: Option<NoteIdentity>,
}

/// A tie or slur, stored in every measure it spans so a page can draw the
/// part of it belonging to any system without reading the score again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curve {
    /// Unique within one staff; de-duplicates the copies in spanned measures.
    pub id: u32,
    pub kind: CurveKind,
    pub start: CurveEnd,
    pub end: CurveEnd,
    /// Drawn above the notes (`true`) or below (`false`).
    pub up: bool,
    /// `Tie::isInside()` (`SlurTieLayout::calculateIsInside`,
    /// `slurtielayout.cpp:3126-3153`); slurs leave it false.
    pub inside: bool,
}

/// A drawn note of the model, with the atom coordinates of its chord.
#[derive(Clone, Copy, Debug)]
pub struct NotePlace {
    pub note: NoteId,
    pub end: CurveEnd,
    pub stem_up: bool,
}

/// Resolves the ties of one staff into [`Curve`]s and stores each one in every
/// measure it spans. `places` comes from the chord pass, which knows the
/// stable identity of each drawn note.
pub fn attach(
    score: &Score,
    staff: usize,
    atoms: &mut [MeasureAtom],
    places: &[NotePlace],
    syllabic_beams: bool,
) {
    // `chord->up()` is read after `Beam::layout1` has turned the beamed chords.
    let turned = beamed_stems(atoms, syllabic_beams);
    let cross = cross_beamed(atoms, syllabic_beams);
    let final_up = |place: &NotePlace| {
        place
            .end
            .note
            .and_then(|id| turned.get(&stem_key(id)).copied())
            .unwrap_or(place.stem_up)
    };
    let mut curves: Vec<Curve> = Vec::new();
    let chords = chords_by_note(score);
    let tie_style = crate::tie_position::TieStyle::from_style(&score.engraving.style);
    for place in places {
        let Some(note) = score.notes.get(place.note.index()) else {
            continue;
        };
        let Some(target_id) = note.tie_forward else {
            continue;
        };
        if !note.tie_forward_visible {
            continue;
        }
        let Some(target) = places.iter().find(|other| other.note == target_id) else {
            continue;
        };
        if score
            .notes
            .get(target_id.index())
            .is_some_and(|note| !note.tie_back_visible)
        {
            continue;
        }
        let start_count = chords
            .get(place.note.index())
            .and_then(|entry| *entry)
            .map(|(chord, _)| chord.notes.len());
        let end_count = chords
            .get(target_id.index())
            .and_then(|entry| *entry)
            .map(|(chord, _)| chord.notes.len());
        let inside = crate::tie_position::calculate_is_inside(
            note.tie_placement,
            &tie_style,
            start_count,
            end_count,
        );
        curves.push(Curve {
            id: curves.len() as u32,
            kind: CurveKind::Tie,
            start: place.end,
            end: target.end,
            // `<up>` overrides (`tie_up`). With voices the tie goes on the
            // stem side of its start chord, else of its end chord
            // (`slurtielayout.cpp:3025-3029`); otherwise its place in the
            // start chord decides (`crate::tie_direction`).
            up: note.tie_up.unwrap_or_else(|| {
                let (start_up, end_up) = (final_up(place), final_up(target));
                if chord_has_voices(atoms, place.end) {
                    start_up
                } else if chord_has_voices(atoms, target.end) {
                    end_up
                } else {
                    let (notes, primary) = tie_notes(score, staff, &chords, place.note);
                    crate::tie_direction::tie_up(&notes, primary, start_up, end_up)
                }
            }),
            inside,
        });
    }
    // A slur is a spanner between two ticks of one track
    // (`engraving/dom/slur.h`). Its ends become segment anchors, and its
    // direction follows an explicit placement or the stems under it
    // (`SlurTieLayout::computeUp`, `slurtielayout.cpp:2570-2637`).
    for spanner in &score.spanners {
        if spanner.kind != SpannerType::Slur
            || !spanner.visible
            || crate::measure_repeat::spanner_is_copied(score, spanner)
        {
            continue;
        }
        if spanner.start.track.staff().index() != staff {
            continue;
        }
        let slur = match &spanner.notation {
            Some(SpannerNotation::Slur(slur)) => Some(slur),
            _ => None,
        };
        if slur.is_some_and(|slur| !slur.visible) {
            continue;
        }
        let voice = spanner.start.track.voice();
        let Some(start) = find_end(atoms, score, spanner.start.tick, voice) else {
            continue;
        };
        let Some(end) = find_end(atoms, score, spanner.end.tick, voice) else {
            continue;
        };
        let up = match slur.and_then(|slur| slur.placement) {
            Some(Placement::Above) => true,
            Some(Placement::Below) => false,
            _ => {
                let end_voice = spanner.end.track.voice();
                slur_up(
                    atoms,
                    &turned,
                    &cross,
                    slur_end(atoms, score, spanner.start.tick, voice, start),
                    slur_end(atoms, score, spanner.end.tick, end_voice, end),
                    spanner.end.track.staff() == spanner.start.track.staff(),
                )
            }
        };
        curves.push(Curve {
            id: curves.len() as u32,
            kind: CurveKind::Slur,
            start,
            end,
            up,
            inside: false,
        });
    }
    distribute(atoms, &curves);
}

/// The stem direction of the beamed chords, by [`stem_key`].
pub(crate) type BeamedStems = BTreeMap<(u32, u8, u32, bool), bool>;

/// What names a chord of one staff: measure, voice, rank and graceness.
pub(crate) fn stem_key(id: NoteIdentity) -> (u32, u8, u32, bool) {
    (id.measure, id.voice, id.chord, id.grace.is_some())
}

/// The directions the beams give their chords (`crate::layout::drawn_beams`,
/// the rule `plan_beams` draws with).
fn beamed_stems(atoms: &[MeasureAtom], syllabic_beams: bool) -> BeamedStems {
    let events: Vec<(i32, &Atom)> = atoms
        .iter()
        .flat_map(|atom| atom.events.iter().map(|event| (0, event)))
        .collect();
    let mut stems = BeamedStems::new();
    for beam in crate::layout::drawn_beams(&events, syllabic_beams) {
        // Rests of the group take the beam's direction too
        // (`chordlayout.cpp:1616-1619`).
        for &index in &beam.group {
            let event = events[index].1;
            let id = match &event.chord {
                Some(chord) => chord.notes.first().map(|note| note.id),
                None => Some(event.id),
            };
            if let Some(id) = id {
                stems.insert(stem_key(id), beam.stem_up(&events, index));
            }
        }
    }
    stems
}

/// The chord, grace chords included, holding each note of the score, with
/// its segment tick (the tick `Note::transposition()` reads).
type ChordAt<'a> = Option<(&'a Chord, Fraction)>;

fn chords_by_note(score: &Score) -> Vec<ChordAt<'_>> {
    fn add<'a>(chords: &mut [ChordAt<'a>], chord: &'a Chord, tick: Fraction) {
        for id in &chord.notes {
            if let Some(slot) = chords.get_mut(id.index()) {
                *slot = Some((chord, tick));
            }
        }
    }
    let mut chords = alloc::vec![None; score.notes.len()];
    for measure in &score.measures {
        for segment in &measure.segments {
            for (_, item) in segment.iter_elements() {
                let SegmentItem::ChordRest(cr) = item else {
                    continue;
                };
                if let ChordRestKind::Chord(chord) = &cr.kind {
                    add(&mut chords, chord, segment.tick);
                    for grace in &chord.grace_chords {
                        add(&mut chords, grace.chord(), segment.tick);
                    }
                }
            }
        }
    }
    chords
}

/// Every note of the chord of `id`, hidden ones included, by ascending pitch
/// like `Chord::notes()`, and the rank of `id` among them.
pub(crate) fn tie_notes(
    score: &Score,
    staff: usize,
    chords: &[ChordAt<'_>],
    id: NoteId,
) -> (Vec<TieNote>, usize) {
    let mut ids = chords
        .get(id.index())
        .copied()
        .flatten()
        .map_or_else(|| alloc::vec![id], |(chord, _)| chord.notes.clone());
    ids.retain(|id| score.notes.get(id.index()).is_some());
    // Only the differences between lines matter: any bottom line will do, and
    // the render transposition, which shifts them all, is not needed. The
    // written spelling is: two concert spellings may not be a second apart.
    // Each note reads the instrument in force at its chord tick
    // (`Note::transposition`, `dom/note.cpp:1604-1610`).
    let line = |id: &NoteId| {
        let tick = chords
            .get(id.index())
            .and_then(|entry| *entry)
            .map_or(Fraction::ZERO, |(_, tick)| tick);
        let inverse = crate::written_pitch::staff_inverse(score, staff, tick);
        let (spelling, pitch) =
            crate::written_pitch::written_pitch(&score.notes[id.index()], inverse, None);
        crate::atoms::note_line(spelling, pitch, 0)
    };
    ids.sort_by_key(|id| (score.notes[id.index()].pitch, line(id)));
    let primary = ids.iter().position(|&other| other == id).unwrap_or(0);
    let notes = ids
        .iter()
        .map(|id| TieNote {
            line: line(id),
            pitch: score.notes[id.index()].pitch,
            tie_for: score.notes[id.index()].tie_forward.is_some(),
        })
        .collect();
    (notes, primary)
}

/// Segment anchor of the chord at `tick` in `voice`.
fn find_end(atoms: &[MeasureAtom], score: &Score, tick: Tick, voice: u8) -> Option<CurveEnd> {
    let atom = atoms
        .iter()
        .find(|atom| {
            score
                .measures
                .get(atom.ordinal)
                .is_some_and(|measure| measure.start_tick <= tick && tick < measure.end_tick())
        })
        .or_else(|| {
            atoms.iter().rev().find(|atom| {
                score
                    .measures
                    .get(atom.ordinal)
                    .is_some_and(|measure| tick == measure.end_tick())
            })
        })?;
    let measure = score.measures.get(atom.ordinal)?;
    let relative = (tick - measure.start_tick).ticks(1920) as i32;
    let event = atom
        .events
        .iter()
        .filter(|event| event.voice == u32::from(voice) && event.chord.is_some())
        .min_by_key(|event| (event.tick - relative).abs())?;
    Some(CurveEnd {
        measure: atom.ordinal,
        segment: event.segment,
        voice,
        note: None,
    })
}

/// The chord or rest `SlurTieLayout::computeUp` reads at `tick`: the one of
/// the voice starting there, else the chord the curve is drawn on.
fn slur_end(
    atoms: &[MeasureAtom],
    score: &Score,
    tick: Tick,
    voice: u8,
    drawn: CurveEnd,
) -> SlurEnd {
    let exact = atoms.iter().find_map(|atom| {
        let measure = score.measures.get(atom.ordinal)?;
        if tick < measure.start_tick || tick >= measure.end_tick() {
            return None;
        }
        let relative = (tick - measure.start_tick).ticks(1920) as i32;
        let event = atom.events.iter().position(|event| {
            event.voice == u32::from(voice)
                && !event.grace
                && event.tick == relative
                && (event.chord.is_some() || matches!(event.kind, AtomKind::Rest { .. }))
        })?;
        Some(SlurEnd {
            measure: atom.ordinal,
            event,
        })
    });
    exact.unwrap_or_else(|| drawn_event(atoms, drawn))
}

/// The [`SlurEnd`] of the chord a curve is drawn on.
fn drawn_event(atoms: &[MeasureAtom], end: CurveEnd) -> SlurEnd {
    let event = atoms
        .iter()
        .find(|atom| atom.ordinal == end.measure)
        .and_then(|atom| {
            atom.events.iter().position(|event| {
                event.segment == end.segment
                    && event.voice == u32::from(end.voice)
                    && event.chord.as_ref().is_some_and(|chord| !chord.grace)
            })
        });
    SlurEnd {
        measure: end.measure,
        event: event.unwrap_or(usize::MAX),
    }
}

/// The chord atom a curve end anchors on.
fn end_event(atoms: &[MeasureAtom], end: CurveEnd) -> Option<&Atom> {
    atoms
        .iter()
        .find(|atom| atom.ordinal == end.measure)?
        .events
        .iter()
        .find(|event| {
            event.segment == end.segment
                && event.voice == u32::from(end.voice)
                && event.chord.as_ref().is_some_and(|chord| !chord.grace)
        })
}

/// `hasVoices(staffIdx, chord->tick(), chord->actualTicks())` of the chord at
/// `end`.
fn chord_has_voices(atoms: &[MeasureAtom], end: CurveEnd) -> bool {
    let Some((_, start, stop)) = end_event(atoms, end).and_then(crate::voices::atom_span) else {
        return false;
    };
    atoms
        .iter()
        .filter(|atom| atom.ordinal == end.measure)
        .any(|atom| {
            let spans = atom.events.iter().filter_map(crate::voices::atom_span);
            crate::voices::has_voices(spans, start, stop)
        })
}

/// Copies each curve into every measure between its two ends.
fn distribute(atoms: &mut [MeasureAtom], curves: &[Curve]) {
    for curve in curves {
        let first = curve.start.measure.min(curve.end.measure);
        let last = curve.start.measure.max(curve.end.measure);
        for atom in atoms.iter_mut() {
            if atom.ordinal >= first && atom.ordinal <= last {
                atom.curves.push(*curve);
            }
        }
    }
}

/// One note of a system, in page-local fixed coordinates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedNote {
    pub x: i32,
    pub line: i32,
    pub head: &'static str,
    /// Offset of the staff the chord is drawn on (`Atom::dy`).
    pub dy: i32,
}

/// One note of a placed chord event, for the tie geometry.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedEventNote {
    pub id: NoteIdentity,
    pub line: i32,
    pub head: &'static str,
    /// Near the chord origin (event x plus second shift).
    pub x: i32,
}

/// One chord/rest event of a system, indexed like a slur end.
#[derive(Clone, Debug)]
pub(crate) struct PlacedEvent {
    pub measure: usize,
    pub segment: u16,
    pub voice: u32,
    pub x: i32,
    pub dy: i32,
    /// Every drawn note of the chord.
    pub notes: Vec<PlacedEventNote>,
    /// Dots written on the chord (`Chord::dots`).
    pub dots: u8,
    /// Whether the chord is a grace note.
    pub grace: bool,
    /// Stem as drawn: direction and length, beam included.
    pub stem: Option<(bool, i32)>,
    /// For an event of a drawn beam group, whether it is the group's first
    /// and last element in time (`Beam::elements()`).
    pub beam: Option<(bool, bool)>,
    /// Flat index in the system's event list, shared with the beam plan.
    pub index: usize,
}

/// One curve end resolved to page coordinates.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    x: i32,
    line: i32,
    head: &'static str,
    inside: bool,
    dy: i32,
    /// Stem-side end already resolved to its page point (`slurPos`),
    /// overriding the notehead anchor.
    stem: Option<(i32, i32)>,
}

/// `slurTipInwardAdjust` of `fixArticulations` (`slurtielayout.cpp:852`).
const SLUR_TIP_INSET: i32 = SP / 10;

/// A slur drawn on the system and the events it ends on.
pub(crate) struct PlacedSlur {
    /// Its item in the display list.
    pub item: usize,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub up: bool,
}

/// Draws the part of every curve that belongs to one system of one staff.
///
/// `atoms` is the system's slice of the staff atoms, `grids` its shared
/// horizontal grids, `events` the placed events (absolute x), `y` the top line
/// of the staff, `left` the system's left margin and `open_start`/`open_end`
/// the system's clipped line ends (`crate::open_ends`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_system(
    out: &mut DisplayList,
    atoms: &[MeasureAtom],
    events: &[(i32, &Atom)],
    stems: &[Option<(bool, i32)>],
    beam_ends: &[Option<(bool, bool)>],
    staff_y: i32,
    left: i32,
    open_start: i32,
    open_end: i32,
    part: usize,
    only: Option<CurveKind>,
    signs: &[EventSigns],
    staff_index: usize,
    lines: i32,
    strokes: Strokes,
    tie_style: &crate::tie_position::TieStyle,
) -> Vec<PlacedSlur> {
    let mut slurs = Vec::new();
    let Some(first_atom) = atoms.first() else {
        return slurs;
    };
    let first_measure = first_atom.ordinal;
    let last_measure = atoms.last().map_or(first_measure, |atom| atom.ordinal);
    let mut curves: Vec<Curve> = Vec::new();
    for atom in atoms {
        for curve in &atom.curves {
            if !curves.iter().any(|known| known.id == curve.id) {
                curves.push(*curve);
            }
        }
    }
    if curves.is_empty() {
        return slurs;
    }
    let mut placed_notes: Vec<(NoteIdentity, PlacedNote)> = Vec::new();
    let mut placed_events: Vec<PlacedEvent> = Vec::new();
    let mut event_index = 0;
    for atom in atoms {
        for event in &atom.events {
            let x = events
                .get(event_index)
                .map_or(left + event.x, |placed| placed.0);
            if let Some(chord) = &event.chord {
                let mut notes = Vec::with_capacity(chord.notes.len());
                // `note->x()` is part of both ends of a curve
                // (`slurtielayout.cpp:438-441`): a mirrored head moves them.
                let up = stems
                    .get(event_index)
                    .copied()
                    .flatten()
                    .map_or(chord.stem_up, |(up, _)| up);
                let shifts = crate::seconds::head_shifts(
                    &chord.notes,
                    up,
                    crate::grace::intrinsic_mag(chord),
                    strokes,
                );
                for (note, shift) in chord.notes.iter().zip(shifts) {
                    placed_notes.push((
                        note.id,
                        PlacedNote {
                            x: x + shift,
                            line: note.line,
                            head: note.head,
                            dy: event.dy,
                        },
                    ));
                    notes.push(PlacedEventNote {
                        id: note.id,
                        line: note.line,
                        head: note.head,
                        x: x + shift,
                    });
                }
                placed_events.push(PlacedEvent {
                    measure: atom.ordinal,
                    segment: event.segment,
                    voice: event.voice,
                    x,
                    dy: event.dy,
                    notes,
                    dots: chord.dots,
                    grace: chord.grace,
                    stem: if crate::atoms::has_stem(chord.duration) {
                        stems
                            .get(event_index)
                            .copied()
                            .flatten()
                            .or(Some((chord.stem_up, chord.stem_len)))
                    } else {
                        None
                    },
                    beam: beam_ends.get(event_index).copied().flatten(),
                    index: event_index,
                });
            }
            event_index += 1;
        }
    }
    if only.is_none_or(|kind| kind == CurveKind::Tie) {
        let tie_curves: Vec<Curve> = curves
            .iter()
            .copied()
            .filter(|curve| curve.kind == CurveKind::Tie)
            .collect();
        let mut works = Vec::new();
        let mut measures = Vec::new();
        for curve in &tie_curves {
            let start_inside =
                curve.start.measure >= first_measure && curve.start.measure <= last_measure;
            let end_inside =
                curve.end.measure >= first_measure && curve.end.measure <= last_measure;
            if let Some(work) = crate::tie_position::place_tie(
                curve,
                start_inside,
                end_inside,
                open_start,
                open_end,
                staff_y,
                lines,
                tie_style,
                strokes,
                &placed_notes,
                &placed_events,
                &out.items,
                out,
                &curves,
            ) {
                measures.push(curve.start.measure.clamp(first_measure, last_measure));
                works.push(work);
            }
        }
        crate::tie_position::resolve_vertical_collisions(&mut works, lines);
        for (measure, work) in measures.into_iter().zip(works) {
            out.set_measure(measure, part);
            out.set_note(None);
            out.push(DisplayItem::curve(ItemKind::Tie, work.path));
        }
    }
    if only.is_none_or(|kind| kind == CurveKind::Slur) {
        for curve in curves.iter().filter(|curve| curve.kind == CurveKind::Slur) {
            let over_beams = slur_over_beams(atoms, beam_ends, &placed_events, curve, curve.up);
            slurs.extend(place_curve(
                out,
                curve,
                first_measure,
                last_measure,
                open_start,
                open_end,
                staff_y,
                part,
                over_beams,
                &placed_notes,
                &placed_events,
                events,
                signs,
                staff_index,
                lines,
                strokes,
            ));
        }
    }
    slurs
}

#[allow(clippy::too_many_arguments)]
fn place_curve(
    out: &mut DisplayList,
    curve: &Curve,
    first_measure: usize,
    last_measure: usize,
    open_start: i32,
    open_end: i32,
    staff_y: i32,
    part: usize,
    over_beams: bool,
    placed_notes: &[(NoteIdentity, PlacedNote)],
    placed_events: &[PlacedEvent],
    events: &[(i32, &Atom)],
    signs: &[EventSigns],
    staff_index: usize,
    lines: i32,
    strokes: Strokes,
) -> Option<PlacedSlur> {
    let inside = |measure: usize| measure >= first_measure && measure <= last_measure;
    let start_inside = inside(curve.start.measure);
    let end_inside = inside(curve.end.measure);
    if !start_inside && !end_inside && curve.kind == CurveKind::Tie {
        return None;
    }
    let edge = |measure: usize| {
        if measure < first_measure {
            open_start
        } else {
            open_end
        }
    };
    let mut start = resolve(
        curve.start,
        start_inside,
        edge(curve.start.measure),
        curve.up,
        curve.kind == CurveKind::Slur,
        1,
        staff_y,
        placed_notes,
        placed_events,
        strokes,
    );
    let mut end = resolve(
        curve.end,
        end_inside,
        edge(curve.end.measure),
        curve.up,
        curve.kind == CurveKind::Slur,
        -1,
        staff_y,
        placed_notes,
        placed_events,
        strokes,
    );
    // A clipped end borrows the height of the drawn one, so a half tie stays
    // level with its note; a curve clipped on both sides uses the middle line.
    if !start.inside && end.inside {
        start.line = end.line;
        start.dy = end.dy;
    } else if start.inside && !end.inside {
        end.line = start.line;
        end.dy = start.dy;
    }
    // Slur ends sit on the noteheads themselves, on the curve's side; a tie
    // stays level with the head centres.
    // `slurPos` (`slurtielayout.cpp:520-525, 568-572, 704-706`): a slur on the
    // head side anchors 0.9 sp above/below the notehead centre; a tie stays
    // level with the head centres.
    let head_offset = match curve.kind {
        CurveKind::Tie => 0,
        CurveKind::Slur if curve.up => -9 * SP / 10,
        CurveKind::Slur => 9 * SP / 10,
    };
    let mut start_y = start.stem.map_or(
        staff_y + start.dy + start.line * HALF_SP + head_offset,
        |point| point.1,
    );
    let mut end_y = end.stem.map_or(
        staff_y + end.dy + end.line * HALF_SP + head_offset,
        |point| point.1,
    );
    // `slurPos` (`slurtielayout.cpp:568, 704`): the head-side anchor is the
    // notehead centre, `hw * .5 + bboxXShift` (`Note::bboxXShift`,
    // `dom/note.cpp:1102-1106`), not its outer edge. Ties keep their edges.
    let head_mid = |head: &str| head_width(head) / 2;
    let mut start_x = start.stem.map_or_else(
        || {
            if start.inside {
                start.x
                    + match curve.kind {
                        CurveKind::Slur => head_mid(start.head),
                        CurveKind::Tie => head_width(start.head),
                    }
            } else {
                start.x
            }
        },
        |point| point.0,
    );
    let mut end_x = end.stem.map_or_else(
        || {
            if end.inside {
                end.x
                    + match curve.kind {
                        CurveKind::Slur => head_mid(end.head),
                        CurveKind::Tie => 0,
                    }
            } else {
                end.x
            }
        },
        |point| point.0,
    );
    // The chords carrying the two ends of a slur, for the articulations.
    let event_of = |curve_end: CurveEnd, inside: bool| {
        (inside && curve.kind == CurveKind::Slur)
            .then(|| find_event(placed_events, curve_end).map(|event| event.index))
            .flatten()
    };
    let start_event = event_of(curve.start, start.inside);
    let end_event = event_of(curve.end, end.inside);
    if let Some(chord) = start_event.and_then(|index| signs.get(index)) {
        chord.anchor(curve.up, SLUR_TIP_INSET, &mut start_x, &mut start_y);
    }
    if let Some(chord) = end_event.and_then(|index| signs.get(index)) {
        chord.anchor(curve.up, -SLUR_TIP_INSET, &mut end_x, &mut end_y);
    }
    if end_x - start_x < SP / 4 {
        return None;
    }
    let outline = shape(
        curve.kind,
        (start_x, start_y),
        (end_x, end_y),
        curve.up,
        0,
        0,
        over_beams,
        strokes,
    );
    let mut outline = outline;
    // `SlurTieLayout::avoidCollisions` + the slur branch of `computeBezier`
    // (`slurtielayout.cpp:933-1125, 2723-2863`).
    if curve.kind == CurveKind::Slur {
        // `Slur::isCrossStaff` (`slur.cpp:535-540`): a slur with both ends
        // on its own staff ignores the chords moved off it
        // (`slurtielayout.cpp:1198`).
        let cross_staff = start.dy != 0 || end.dy != 0;
        if let Some(path) = crate::slur_collisions::resolve(
            &out.items,
            out,
            events,
            placed_events,
            signs,
            staff_index,
            staff_y,
            lines,
            first_measure,
            curve,
            (start_x, start_y),
            (end_x, end_y),
            start_inside,
            end_inside,
            cross_staff,
            over_beams,
            strokes,
        ) {
            outline = path;
        }
    }
    out.set_measure(curve.start.measure.clamp(first_measure, last_measure), part);
    out.set_note(None);
    let item = out.items.len();
    out.push(DisplayItem::curve(
        match curve.kind {
            CurveKind::Tie => ItemKind::Tie,
            CurveKind::Slur => ItemKind::Slur,
        },
        outline,
    ));
    (curve.kind == CurveKind::Slur).then_some(PlacedSlur {
        item,
        start: start_event,
        end: end_event,
        up: curve.up,
    })
}

/// `SlurTieLayout::isOverBeams` (`slurtielayout.cpp:1430-1476`): true when
/// every chord/rest the slur spans is beamed on the slur's side. The slur
/// shoulder is then reduced (`computeShoulderHeight`,
/// `slurtielayout.cpp:2869-2874`).
fn slur_over_beams(
    atoms: &[MeasureAtom],
    beam_ends: &[Option<(bool, bool)>],
    placed_events: &[PlacedEvent],
    curve: &Curve,
    up: bool,
) -> bool {
    let (Some(start), Some(end)) = (
        find_event(placed_events, curve.start),
        find_event(placed_events, curve.end),
    ) else {
        return false;
    };
    if start.index >= end.index || start.voice != end.voice {
        return false;
    }
    let mut index = 0;
    let mut any = false;
    for atom in atoms {
        for event in &atom.events {
            let position = index;
            index += 1;
            if position < start.index || position > end.index || event.voice != start.voice {
                continue;
            }
            any = true;
            let beamed = beam_ends.get(position).is_some_and(Option::is_some);
            match &event.chord {
                Some(_) if beamed && drawn_up(placed_events, position) == Some(up) => {}
                None if beamed => {}
                _ => return false,
            }
        }
    }
    any
}

/// The stem direction drawn for the event at `index`.
fn drawn_up(placed_events: &[PlacedEvent], index: usize) -> Option<bool> {
    let event = placed_events.iter().find(|event| event.index == index)?;
    event.stem.map(|(up, _)| up)
}

/// Horizontal centre of a chord's stem, as `place_chord` draws it
/// (`tlayout.cpp:5180-5187`, `StemLayout::stemPos`).
fn stem_x(event: &PlacedEvent, stem_up: bool, strokes: Strokes) -> i32 {
    let head = event
        .notes
        .first()
        .map_or("noteheadBlack", |note| note.head);
    let left =
        scoretk_smufl::glyph(head).map_or(0, |glyph| scoretk_smufl::units_to_fixed(glyph.bbox[0]));
    event.x - left + strokes.stem_center(crate::layout::stem_anchor_x(head, stem_up), stem_up)
}

/// y of a cubic at the parameter whose x is closest to `target`.
#[cfg(test)]
fn cubic_y_at(
    p0: (i32, i32),
    p1: (i32, i32),
    p2: (i32, i32),
    p3: (i32, i32),
    target: i32,
) -> Option<i32> {
    let point = |t: i32| {
        let t = i64::from(t);
        let mt = 1024 - t;
        let a = mt * mt * mt;
        let b = 3 * mt * mt * t;
        let c = 3 * mt * t * t;
        let d = t * t * t;
        let denominator = 1024i64 * 1024 * 1024;
        let axis = |p0: i32, p1: i32, p2: i32, p3: i32| {
            ((a * i64::from(p0) + b * i64::from(p1) + c * i64::from(p2) + d * i64::from(p3))
                / denominator) as i32
        };
        (axis(p0.0, p1.0, p2.0, p3.0), axis(p0.1, p1.1, p2.1, p3.1))
    };
    let mut best: Option<(i32, i32)> = None;
    for step in 1..32 {
        let sample = point(step * 1024 / 32);
        let distance = (sample.0 - target).abs();
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, sample.1));
        }
    }
    best.filter(|(distance, _)| *distance < SP).map(|(_, y)| y)
}

#[allow(clippy::too_many_arguments)]
fn resolve(
    end: CurveEnd,
    inside: bool,
    edge: i32,
    up: bool,
    stem_side: bool,
    side: i32,
    staff_y: i32,
    placed_notes: &[(NoteIdentity, PlacedNote)],
    placed_events: &[PlacedEvent],
    strokes: Strokes,
) -> Anchor {
    if inside {
        if let Some(identity) = end.note {
            if let Some((_, note)) = placed_notes.iter().find(|(id, _)| *id == identity) {
                return Anchor {
                    x: note.x,
                    line: note.line,
                    head: note.head,
                    dy: note.dy,
                    inside: true,
                    stem: None,
                };
            }
        }
        if let Some(event) = find_event(placed_events, end) {
            let note = event
                .notes
                .iter()
                .min_by_key(|note| if up { note.line } else { -note.line });
            if let Some(note) = note {
                let (line, head) = (note.line, note.head);
                // `SlurTieLayout::slurPos` (`slurtielayout.cpp:446-530`): when
                // the slur is on the stem side, it starts at the stem (or
                // beam) tip, `stemOffsetX` away from the stem, not at the
                // notehead. `stemSideInset` (0.5 sp, `:360`) is applied toward
                // the staff (`yadj *= __up`, `:491-493`): the slur is allowed
                // to overlap the stem tip slightly. A chord inside a beam
                // (not its outer element on the slur side) is anchored clear
                // of the beam instead (`:586-597, 738-747`): beam half width
                // plus `beamClearance`, `beamAnchorInset` from the stem.
                let stem = if stem_side {
                    event.stem.and_then(|(stem_up, stem_len)| {
                        if stem_up != up {
                            return None;
                        }
                        let anchor_line = if stem_up {
                            event
                                .notes
                                .iter()
                                .map(|note| note.line)
                                .max()
                                .unwrap_or(line)
                        } else {
                            event
                                .notes
                                .iter()
                                .map(|note| note.line)
                                .min()
                                .unwrap_or(line)
                        };
                        let tip = staff_y
                            + event.dy
                            + anchor_line * HALF_SP
                            + if stem_up { -stem_len } else { stem_len };
                        let stem_x = stem_x(event, stem_up, strokes);
                        // `start`: `beam()->elements().back() != chord`;
                        // `end`: `beam()->elements().front() != chord`.
                        let over_beam =
                            event
                                .beam
                                .is_some_and(|(first, last)| if side > 0 { !last } else { !first });
                        if over_beam {
                            let stem_half = if up {
                                -strokes.stem_width / 2
                            } else {
                                strokes.stem_width / 2
                            };
                            let x = if side > 0 {
                                stem_x + stem_half + BEAM_ANCHOR_INSET
                            } else {
                                stem_x + stem_half - BEAM_ANCHOR_INSET
                            };
                            let y = tip
                                + if up {
                                    -(strokes.beam_width / 2 + BEAM_CLEARANCE)
                                } else {
                                    strokes.beam_width / 2 + BEAM_CLEARANCE
                                };
                            return Some((x, y));
                        }
                        Some((
                            stem_x + side * STEM_OFFSET,
                            tip + if up { HALF_SP } else { -HALF_SP },
                        ))
                    })
                } else {
                    None
                };
                return Anchor {
                    x: event.x,
                    line,
                    head,
                    dy: event.dy,
                    inside: true,
                    stem,
                };
            }
        }
    }
    Anchor {
        x: edge,
        line: 4,
        head: "noteheadBlack",
        dy: 0,
        inside: false,
        stem: None,
    }
}

fn find_event(events: &[PlacedEvent], end: CurveEnd) -> Option<&PlacedEvent> {
    events
        .iter()
        .filter(|event| event.measure == end.measure && event.voice == u32::from(end.voice))
        .min_by_key(|event| (i32::from(event.segment) - i32::from(end.segment)).abs())
}

/// Width of a notehead's ink box.
fn head_width(head: &str) -> i32 {
    scoretk_smufl::glyph(head).map_or(SP, |glyph| {
        scoretk_smufl::units_to_fixed(glyph.bbox[2] - glyph.bbox[0])
    })
}

/// Filled outline of a tie between two points.
///
/// Port of `SlurTieLayout::computeBezier` (`slurtielayout.cpp:2638-2720`):
/// shoulder height grows with the length, the two cubic controls sit at 20 %
/// and 80 % of the chord, and the thickness is applied on both sides in the
/// rotated frame. The rotation is done with integer unit vectors so the crate
/// stays `no_std` without `libm`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape(
    kind: CurveKind,
    start: (i32, i32),
    end: (i32, i32),
    up: bool,
    extra: i32,
    shoulder_offset: i32,
    over_beams: bool,
    strokes: Strokes,
) -> CurvePath {
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length =
        isqrt((i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)) as u64) as i32;
    let length = length.max(1);
    let (ux, uy) = (dx * 1024 / length, dy * 1024 / length);
    // Downward normal of the start→end direction.
    let (nx, ny) = (-uy, ux);
    let mut shoulder = match kind {
        CurveKind::Tie => tie_shoulder(length),
        // A slur over beams has a lower shoulder (`isOverBeams`,
        // `slurtielayout.cpp:2869-2874`: `shoulderH *= 0.75`).
        CurveKind::Slur if over_beams => slur_shoulder(length) * 3 / 4,
        CurveKind::Slur => slur_shoulder(length),
    };
    shoulder += extra;
    if up {
        shoulder = -shoulder;
    }
    // `computeBezier` (`slurtielayout.cpp:2653-2673`): the local vertical
    // shoulder offset is rotated with the chord and subtracted from the
    // signed shoulder height.
    if kind == CurveKind::Tie {
        let up_sign = if up { -1 } else { 1 };
        shoulder += -up_sign * shoulder_offset;
    }
    let width = shoulder_width(kind, length);
    let first = (1024 - width) / 2;
    let second = first + width;
    let along = |fraction: i32| {
        (
            start.0 + dx * fraction / 1024,
            start.1 + dy * fraction / 1024,
        )
    };
    let normal = |height: i32| (nx * height / 1024, ny * height / 1024);
    let add = |a: (i32, i32), b: (i32, i32)| (a.0 + b.0, a.1 + b.1);
    let c1 = add(along(first), normal(shoulder));
    let c2 = add(along(second), normal(shoulder));
    let thickness = mid_thickness(length, kind, strokes);
    let offset = normal(thickness);
    let sub = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0, a.1 - b.1);
    CurvePath {
        start,
        end,
        c1: sub(c1, offset),
        c2: sub(c2, offset),
        back1: add(c1, offset),
        back2: add(c2, offset),
        // `TDraw::draw(SlurSegment*)` / `draw(TieSegment*)`
        // (`tdraw.cpp:2666, 3112`): contour pen width.
        stroke: curve_widths(kind, strokes).0,
    }
}

/// Shoulder height of a tie, in fixed staff spaces.
///
/// `minShoulderHeight + spatium * 0.3 * sqrt(|lengthSp - 1|)`, clamped to
/// `[tieMinShoulderHeight, tieMaxShoulderHeight]` = `[0.3, 2]` sp
/// (`slurtielayout.cpp:2660-2664`, `styledef.cpp:583-584`).
fn tie_shoulder(length: i32) -> i32 {
    let difference = (length - SP).unsigned_abs();
    let growth = 3 * isqrt(u64::from(difference) * SP as u64) as i32 / 10;
    (3 * SP / 10 + growth).clamp(3 * SP / 10, 2 * SP)
}

/// Shoulder height of a slur, in fixed staff spaces.
///
/// `sqrt(slurLengthSp / 4) * spatium` (`slurtielayout.cpp:2871-2873`), i.e.
/// `sqrt(length * spatium) / 2` in fixed units. Bounded so a system-wide slur
/// stays a curve and not a huge dome.
fn slur_shoulder(length: i32) -> i32 {
    let height = isqrt(length as u64 * SP as u64) as i32 / 2;
    height.clamp(2 * SP / 5, 4 * SP)
}

/// Horizontal fraction of the chord between the two cubic controls.
///
/// Ties use 0.6 (`slurtielayout.cpp:2670`); slurs follow
/// `slurtielayout.cpp:2784-2792` from the length in staff spaces.
fn shoulder_width(kind: CurveKind, length: i32) -> i32 {
    match kind {
        CurveKind::Tie => 614,
        CurveKind::Slur => {
            if length < 2 * SP {
                614
            } else if length < 10 * SP {
                512
            } else if length < 18 * SP {
                614
            } else {
                717
            }
        }
    }
}

/// Contour stroke and mid width of a tie or slur, in fixed staff spaces:
/// `dom/tie.cpp:209-217` (`tieEndWidth`, `tieMidWidth`) and
/// `dom/slur.cpp:347-354` (`slurEndWidth`, `slurMidWidth`).
///
/// Returns `(endWidth, midWidth)`.
pub(crate) fn curve_widths(kind: CurveKind, strokes: Strokes) -> (i32, i32) {
    match kind {
        CurveKind::Tie => (strokes.tie_end_width, strokes.tie_mid_width),
        CurveKind::Slur => (strokes.slur_end_width, strokes.slur_mid_width),
    }
}

/// Half the maximal thickness of the outline, in fixed staff spaces.
///
/// Port of `SlurTieLayout::computeMidThickness` (`slurtielayout.cpp:3176-
/// 3204`): normal thickness `midWidth - endWidth`, tapering linearly to
/// `0.15 sp - endWidth` below 4 sp; the tie reads its own style keys
/// (`dom/tie.cpp:211-216`), the slur its own (`dom/slur.cpp:347-354`).
pub(crate) fn mid_thickness(length: i32, kind: CurveKind, strokes: Strokes) -> i32 {
    let (end_width, mid_width) = curve_widths(kind, strokes);
    let normal = mid_width - end_width;
    let minimum = 3 * SP / 20 - end_width;
    if length >= SHORT_TIE_LIMIT {
        return normal;
    }
    // A = 1 / (short - min), B = normal - minimum, C = short*min - min*normal
    let span = SHORT_TIE_LIMIT - MIN_TIE_LENGTH;
    let b = normal - minimum;
    let c = SHORT_TIE_LIMIT * minimum - MIN_TIE_LENGTH * normal;
    (b * length + c) / span
}

pub(crate) fn isqrt(value: u64) -> u64 {
    if value < 2 {
        return value;
    }
    let mut root = value;
    let mut next = root.div_ceil(2);
    while next < root {
        root = next;
        next = (root + value / root) / 2;
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atoms::{AtomKind, ChordAtom, NoteAtom};
    use crate::display::Geometry;
    use alloc::vec;

    fn chord(voice: u32, tick: i32, ticks: i32, stem_up: bool) -> Atom {
        Atom {
            voice,
            tick,
            ticks,
            chord: Some(ChordAtom {
                duration: 5,
                dots: 0,
                grace: false,
                slash: false,
                stem_up,
                stem_len: 0,
                notes: Vec::new(),
                shared_head: false,
                note_parens: Vec::new(),
            }),
            ..Atom::at_segment(0, AtomKind::Chord, 0)
        }
    }

    /// A black-note chord on the given staff lines, at `x`, in `segment`.
    fn chord_at(x: i32, segment: u16, stem_up: bool, stem_len: i32, lines: &[i32]) -> Atom {
        let mut atom = Atom::at_segment(x, AtomKind::Chord, segment);
        atom.chord = Some(ChordAtom {
            duration: 4,
            dots: 0,
            grace: false,
            slash: false,
            stem_up,
            stem_len,
            notes: lines
                .iter()
                .map(|&line| NoteAtom {
                    hidden: false,
                    spelling: (14, 60),
                    line,
                    head: "noteheadBlack",
                    accidental: None,
                    accidental_bracket: Default::default(),
                    accidental_x: None,
                    id: NoteIdentity::default(),
                    parentheses: false,
                    dot_offset: 0,
                })
                .collect(),
            shared_head: false,
            note_parens: Vec::new(),
        });
        atom
    }

    fn slur(start: u16, end: u16, up: bool) -> Curve {
        Curve {
            id: 0,
            kind: CurveKind::Slur,
            start: CurveEnd {
                measure: 0,
                segment: start,
                voice: 0,
                note: None,
            },
            end: CurveEnd {
                measure: 0,
                segment: end,
                voice: 0,
                note: None,
            },
            up,
            inside: false,
        }
    }

    /// Engraves one measure holding `events` and returns the slur outline.
    fn slur_path(
        mut measure: MeasureAtom,
        events: &[Atom],
        stems: &[Option<(bool, i32)>],
        beam_ends: &[Option<(bool, bool)>],
    ) -> CurvePath {
        let placed: Vec<(i32, &Atom)> = events.iter().map(|event| (event.x, event)).collect();
        measure.events = events.to_vec();
        let mut out = DisplayList::new(0);
        place_system(
            &mut out,
            &[measure],
            &placed,
            stems,
            beam_ends,
            1000,
            0,
            0,
            2000,
            0,
            None,
            &[],
            0,
            5,
            Strokes::default(),
            &crate::tie_position::TieStyle::default(),
        );
        out.items
            .iter()
            .find_map(|item| match item.geometry {
                Geometry::Curve(path) if item.kind == ItemKind::Slur => Some(path),
                _ => None,
            })
            .expect("slur outline")
    }

    fn midpoint(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
        ((a.0 + b.0) / 2, (a.1 + b.1) / 2)
    }

    #[test]
    fn slur_on_the_stem_side_anchors_at_the_stem_tips() {
        // Up slur, up stems: `slurPos` (`slurtielayout.cpp:446-530`) starts
        // and ends on the stem tip, `stemOffsetX` away from the stem.
        let a = chord_at(100, 0, true, 3072, &[2, 4]);
        let b = chord_at(2500, 2, true, 3072, &[2, 4]);
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let path = slur_path(m, &[a, b], &[Some((true, 3072)), Some((true, 3072))], &[]);
        // Tip: anchor line 4 → 1000 + 4*512 - 3072 = -24; `stemSideInset`
        // (0.5 sp, `slurtielayout.cpp:360`) is applied toward the staff
        // (`yadj *= __up`, `:491-493`), allowing the slur to overlap the tip.
        let tip = 1000 + 4 * HALF_SP - 3072;
        assert_eq!(path.start.1, tip + HALF_SP);
        assert_eq!(path.end.1, tip + HALF_SP);
        let stem = 100 + head_width("noteheadBlack") - Strokes::default().stem_width / 2;
        assert_eq!(path.start.0, stem + STEM_OFFSET);
        assert_eq!(path.end.0, stem + 2400 - STEM_OFFSET);
    }

    #[test]
    fn a_slur_on_the_stem_side_clears_a_beam() {
        // Two beamed chords, up slur on the up stems: the start is not the
        // beam's last element and the end not its first, so `slurPos`
        // (`slurtielayout.cpp:586-597, 738-747`) anchors both ends half a
        // beam width plus `beamClearance` beyond the beam line, inset by
        // `beamAnchorInset` from the stem. With the plain `stemSideInset`
        // the curve started inside the beam and cut it.
        let events = [
            chord_at(100, 0, true, 3072, &[2, 4]),
            chord_at(2500, 2, true, 3072, &[2, 4]),
        ];
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let stems = [Some((true, 3072)), Some((true, 3072))];
        let beamed = [Some((true, false)), Some((false, true))];
        let path = slur_path(m, &events, &stems, &beamed);
        let tip = 1000 + 4 * HALF_SP - 3072;
        let clear = Strokes::default().beam_width / 2 + BEAM_CLEARANCE;
        assert_eq!(path.start.1, tip - clear);
        assert_eq!(path.end.1, tip - clear);
        let stem = 100 + head_width("noteheadBlack") - Strokes::default().stem_width / 2;
        assert_eq!(
            path.start.0,
            stem - Strokes::default().stem_width / 2 + BEAM_ANCHOR_INSET
        );
        assert_eq!(
            path.end.0,
            stem + 2400 - Strokes::default().stem_width / 2 - BEAM_ANCHOR_INSET
        );
        // The curve stays above the beam between the anchors.
        let beam_top = tip - Strokes::default().beam_width / 2;
        for x in [path.start.0 + SP, path.start.0 + 2 * SP, path.end.0 - SP] {
            let y = cubic_y_at(
                path.start,
                midpoint(path.c1, path.back1),
                midpoint(path.c2, path.back2),
                path.end,
                x,
            )
            .expect("curve above the beam");
            assert!(y < beam_top, "slur at {y}, beam top {beam_top}");
        }

        // The beam's outer elements keep the stem-tip inset: the beam stops
        // at that stem, so there is nothing to clear on the slur's side.
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let path = slur_path(
            m,
            &events,
            &stems,
            &[Some((false, true)), Some((true, false))],
        );
        assert_eq!(path.start.1, tip + HALF_SP);
        assert_eq!(path.end.1, tip + HALF_SP);

        // A slur over beams has a shoulder reduced by a quarter
        // (`computeShoulderHeight`, `slurtielayout.cpp:2869-2874`).
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let plain = slur_path(m, &events, &stems, &beamed);
        let height = |path: CurvePath| path.bbox().3 - path.bbox().1;
        assert!(
            height(path) < height(plain),
            "over beams {} vs plain {}",
            height(path),
            height(plain)
        );
    }

    #[test]
    fn slur_on_the_head_side_keeps_the_notehead_anchor() {
        // Up slur, down stems: opposite side, the notehead anchor is kept.
        let a = chord_at(100, 0, false, 3072, &[2, 4]);
        let b = chord_at(2500, 2, false, 3072, &[2, 4]);
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let path = slur_path(m, &[a, b], &[Some((false, 3072)), Some((false, 3072))], &[]);
        // `slurPos` anchors 0.9 sp above the head centre and `adjustEndPoints`
        // snaps an endpoint closer than `staffLineMargin` to a staff line
        // (`slurtielayout.cpp:568-572, 888-931`).
        let margin =
            0.175 + 0.5 * (crate::strokes::Strokes::default().staff_line_width as f64 / SP as f64);
        let snapped = 1000 - (margin * f64::from(SP)).round() as i32;
        assert_eq!(path.start.1, snapped);
        assert_eq!(path.start.0, 100 + head_width("noteheadBlack") / 2);
        assert_eq!(path.end.1, snapped);
    }

    #[test]
    fn an_intermediate_stem_lifts_the_slur() {
        // Both ends on short stems, a much longer stem in the middle: the
        // clearance pass must see the stem, not just the noteheads.
        let a = chord_at(100, 0, true, 1536, &[4]);
        let middle = chord_at(1300, 1, true, 3584, &[4]);
        let b = chord_at(2500, 2, true, 1536, &[4]);
        let mut m = measure(0, Vec::new());
        m.curves.push(slur(0, 2, true));
        let path = slur_path(
            m,
            &[a, middle, b],
            &[Some((true, 1536)), Some((true, 3584)), Some((true, 1536))],
            &[],
        );
        let stem = 1300 + head_width("noteheadBlack") - Strokes::default().stem_width / 2;
        let tip = 1000 + 4 * HALF_SP - 3584;
        let y = cubic_y_at(
            path.start,
            midpoint(path.c1, path.back1),
            midpoint(path.c2, path.back2),
            path.end,
            stem,
        )
        .expect("curve over the middle stem");
        // `addMinClearanceToShapes` pads a stem by `itemClearance` 0.1 sp
        // (`slurtielayout.cpp:1295, 1305-1307`); the centre line also sits
        // half the slur thickness above its lower edge.
        assert!(y <= tip - SP / 4, "slur at {y}, stem tip {tip}");
    }

    fn measure(ordinal: usize, events: Vec<Atom>) -> MeasureAtom {
        MeasureAtom {
            ordinal,
            events,
            ..MeasureAtom::default()
        }
    }

    fn end(measure: usize, voice: u8) -> CurveEnd {
        CurveEnd {
            measure,
            segment: 0,
            voice,
            note: None,
        }
    }

    fn slur_direction(
        atoms: &[MeasureAtom],
        turned: &BeamedStems,
        start: CurveEnd,
        end: CurveEnd,
    ) -> bool {
        slur_up(
            atoms,
            turned,
            &Default::default(),
            drawn_event(atoms, start),
            drawn_event(atoms, end),
            true,
        )
    }

    #[test]
    fn polyphonic_slur_follows_the_voice_direction() {
        // Voice 1 goes above; every later voice goes below, voice 3 included
        // (`slurtielayout.cpp:2619-2625`: `voice() > 0` sets `up` false).
        let atoms = vec![measure(
            0,
            vec![
                chord(0, 0, 480, true),
                chord(1, 0, 480, false),
                chord(2, 480, 480, true),
                chord(3, 480, 480, false),
            ],
        )];
        assert!(
            slur_direction(&atoms, &BeamedStems::new(), end(0, 0), end(0, 0)),
            "voice 1"
        );
        assert!(
            !slur_direction(&atoms, &BeamedStems::new(), end(0, 1), end(0, 1)),
            "voice 2"
        );
        assert!(
            !slur_direction(&atoms, &BeamedStems::new(), end(0, 2), end(0, 2)),
            "voice 3"
        );
        assert!(
            !slur_direction(&atoms, &BeamedStems::new(), end(0, 3), end(0, 3)),
            "voice 4"
        );
    }

    #[test]
    fn monophonic_slur_stays_on_the_notehead_side() {
        // Without polyphony, the slur sits opposite the stems it covers.
        let up = vec![measure(0, vec![chord(0, 0, 480, true)])];
        assert!(!slur_direction(
            &up,
            &BeamedStems::new(),
            end(0, 0),
            end(0, 0)
        ));
        let down = vec![measure(0, vec![chord(0, 0, 480, false)])];
        assert!(slur_direction(
            &down,
            &BeamedStems::new(),
            end(0, 0),
            end(0, 0)
        ));
    }

    #[test]
    fn a_second_voice_slur_alone_goes_below() {
        // `hasVoices` counts the slur's own voice (`measure.cpp:2373`,
        // `slurtielayout.cpp:2609-2624`): down stems do not lift it above.
        let atoms = vec![measure(0, vec![chord(1, 0, 480, false)])];
        assert!(!slur_direction(
            &atoms,
            &BeamedStems::new(),
            end(0, 1),
            end(0, 1)
        ));
    }

    #[test]
    fn alternating_voices_are_not_polyphony() {
        // `Measure::hasVoices` only looks at voices 2 to 4 under the slur: a
        // second voice sounding after it keeps the stem rule.
        let atoms = vec![measure(
            0,
            vec![chord(0, 0, 240, true), chord(1, 240, 240, false)],
        )];
        assert!(!slur_direction(
            &atoms,
            &BeamedStems::new(),
            end(0, 0),
            end(0, 0)
        ));
    }

    #[test]
    fn integer_square_root_is_exact_on_squares() {
        for value in [0u64, 1, 4, 9, 1024 * 1024, 4_194_304] {
            let root = isqrt(value);
            assert!(root * root <= value && (root + 1) * (root + 1) > value);
        }
    }

    #[test]
    fn a_slur_over_beams_reads_the_drawn_stems() {
        // `isOverBeams` (`slurtielayout.cpp:1451`) compares `cr->up()`, which
        // the beam has turned: both chords had a down stem of their own.
        let mut second = chord(0, 240, 240, false);
        second.segment = 1;
        let atoms = [measure(0, vec![chord(0, 0, 240, false), second])];
        let placed: Vec<PlacedEvent> = (0..2)
            .map(|index| PlacedEvent {
                dy: 0,
                measure: 0,
                segment: index as u16,
                voice: 0,
                x: index as i32 * SP,
                notes: Vec::new(),
                dots: 0,
                grace: false,
                stem: Some((true, SP)),
                beam: Some((index == 0, index == 1)),
                index,
            })
            .collect();
        let curve = Curve {
            id: 0,
            kind: CurveKind::Slur,
            start: end(0, 0),
            end: CurveEnd {
                segment: 1,
                ..end(0, 0)
            },
            up: true,
            inside: false,
        };
        let beam_ends = [Some((true, false)), Some((false, true))];
        assert!(slur_over_beams(&atoms, &beam_ends, &placed, &curve, true));
        assert!(!slur_over_beams(&atoms, &beam_ends, &placed, &curve, false));
    }
}
