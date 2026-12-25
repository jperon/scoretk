// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/horizontalspacing.cpp`
// (`checkCollisionsWithCrossStaffStems`, `applyCrossBeamSpacingCorrection`,
// `minStemDistOnNonAdjacentCross`, `computeCrossBeamSpacing`) de MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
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

//! Horizontal spacing around beams that cross two staves.
//!
//! Port of the four functions of `HorizontalSpacing` that reserve room for a
//! cross-staff beam: `checkCollisionsWithCrossStaffStems`
//! (`horizontalspacing.cpp:682-728`), `applyCrossBeamSpacingCorrection`
//! (`:836-870`), `minStemDistOnNonAdjacentCross` (`:872-911`) and
//! `computeCrossBeamSpacing` (`:913-1010`). Lengths are fixed-point staff
//! spaces, as everywhere in the engraver.

use alloc::vec;
use alloc::vec::Vec;

use scoretk_core::model::{
    ChordRestKind, Score, SegmentItem, SegmentType, StemDirection, StyleSettings,
};

use crate::accidentals::{glyph_box, head_offsets};
use crate::atoms::{self, Atom, AtomKind, MeasureAtom};
use crate::cross_staff;
use crate::grace::{intrinsic_mag, ledger_lines};
use crate::layout::{beam_stem_x, calc_beam_breaks, staff_len};
use crate::spacing::{min_shape_distance, Shape, ShapeKind};
use crate::staffs::StaffInfo;
use crate::strokes::Strokes;
use crate::style::{HALF_SP, SP};

/// `HorizontalSpacing::CrossBeamSpacing` (`horizontalspacing.h:97-105`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CrossBeamSpacing {
    pub(crate) up_down: bool,
    pub(crate) down_up: bool,
    pub(crate) can_be_adjusted: bool,
    pub(crate) has_opposing_beamlets: bool,
    pub(crate) prevent_cross_staff_kerning: bool,
    pub(crate) ensure_min_stem_distance: bool,
}

/// Style values read by `applyCrossBeamSpacingCorrection`
/// (`horizontalspacing.cpp:840-868`) and by the padding table
/// (`paddingtable.cpp:203, 245`).
pub(crate) struct CrossBeamParams {
    /// `score->noteHeadWidth()`: the black-head width at the score spatium.
    pub(crate) note_head_width: i32,
    /// `styleMM(Sid::stemWidth)` (`styledef.cpp:217`).
    pub(crate) stem_width: i32,
    /// `styleMM(Sid::minNoteDistance)` (`styledef.cpp:224`).
    pub(crate) min_note_distance: i32,
    /// `paddingTable` STEM → STEM (`paddingtable.cpp:245`), 0.85 sp.
    pub(crate) stem_stem_padding: i32,
    /// `paddingTable` BEAM → BEAM (`paddingtable.cpp:203`), 0.35 sp.
    pub(crate) beam_beam_padding: i32,
    /// `styleMM(Sid::beamMinLen)` (`styledef.cpp:258`), from the score style.
    pub(crate) beam_min_len: i32,
}

impl CrossBeamParams {
    fn from_style(style: &StyleSettings) -> Self {
        let strokes = Strokes::from_style(style);
        Self {
            note_head_width: atoms::glyph_width("noteheadBlack"),
            stem_width: strokes.stem_width,
            min_note_distance: (style.min_note_distance_sp * SP as f64) as i32,
            stem_stem_padding: SP * 85 / 100,
            beam_beam_padding: SP * 35 / 100,
            beam_min_len: strokes.beam_min_len,
        }
    }
}

/// One chord/rest element as the four rules see it (`ChordRest` in the C++
/// segment lists).
#[derive(Clone)]
struct CbEvent {
    key: usize,
    track: u32,
    segment: u16,
    source_staff: usize,
    staff_move: i8,
    is_chord: bool,
    is_rest: bool,
    visible: bool,
    staff_visible: bool,
    up: bool,
    has_stem: bool,
    is_gap: bool,
    is_full_measure_rest: bool,
    actual_ticks: i64,
    beam: Option<usize>,
    beamlet: bool,
    /// `Stem::posX` (`StemLayout::stemPosX`, `stemlayout.cpp:187-198`), the
    /// SMuFL stem anchor relative to the segment base.
    stem_anchor: Option<i32>,
    /// Shape boxes (notes, accidentals, stems, rests, ledger lines), relative
    /// to the segment base (`Segment::staffShape`).
    shape: Vec<Shape>,
}

impl CbEvent {
    fn v_staff(&self) -> isize {
        self.source_staff as isize + isize::from(self.staff_move)
    }
}

/// One chord/rest element of a beam, in `Beam::elements()` order.
#[derive(Clone, Copy)]
struct CbBeamElement {
    segment: u16,
    key: usize,
    is_chord: bool,
    has_stem: bool,
    up: bool,
    v_staff: isize,
    stem_anchor: Option<i32>,
}

/// A beam group (`Beam` in the C++ port).
#[derive(Clone)]
struct CbBeam {
    cross: bool,
    elements: Vec<CbBeamElement>,
}

/// `HorizontalSpacing::computeCrossBeamSpacing` (`horizontalspacing.cpp:
/// 913-1010`). `this_seg` and `next_seg` are the two adjacent `ChordRest`
/// segments' elements in `Segment::elist()` track order.
fn compute_cross_beam_spacing(
    this_seg: &[CbEvent],
    next_seg: &[CbEvent],
    beams: &[CbBeam],
    this_seg_ticks: i32,
) -> CrossBeamSpacing {
    let mut cross_beam_type = CrossBeamSpacing {
        can_be_adjusted: true,
        ..CrossBeamSpacing::default()
    };
    let mut prevent_cross_staff_kerning = false;
    let mut ensure_min_stem_distance = false;
    // `horizontalspacing.cpp:923-944`
    for e in this_seg {
        if !e.is_chord || !e.visible || !e.staff_visible {
            continue;
        }
        let Some(next_chord) = next_seg.iter().find(|n| n.track == e.track && n.is_chord) else {
            continue;
        };
        if e.staff_move == next_chord.staff_move {
            continue;
        }
        prevent_cross_staff_kerning = e.staff_move > next_chord.staff_move;
        ensure_min_stem_distance = (e.staff_move > next_chord.staff_move && e.up && !next_chord.up)
            || (e.staff_move < next_chord.staff_move && e.up == next_chord.up);
    }
    cross_beam_type.prevent_cross_staff_kerning = prevent_cross_staff_kerning;
    cross_beam_type.ensure_min_stem_distance = ensure_min_stem_distance;

    let mut up_down = false;
    let mut down_up = false;
    let mut can_be_adjusted = true;
    let mut has_opposing_beamlets = false;

    // `horizontalspacing.cpp:954-1002`
    for e in this_seg {
        if !e.staff_visible {
            continue;
        }
        if !e.visible || e.is_full_measure_rest || (e.is_rest && e.is_gap) {
            continue;
        }
        let Some(beam_id) = e.beam else {
            if e.actual_ticks <= i64::from(this_seg_ticks) {
                can_be_adjusted = false;
            }
            continue;
        };
        if beams
            .get(beam_id)
            .is_some_and(|beam| beam.elements.len() == 2 && e.up)
        {
            continue;
        }
        for next in next_seg {
            if !next.staff_visible {
                continue;
            }
            // `horizontalspacing.cpp:976` tests `thisCR`'s gap here (literal
            // port of the 4.7.4 source).
            if !next.visible || next.is_full_measure_rest || (e.is_rest && e.is_gap) {
                continue;
            }
            let Some(next_beam) = next.beam else {
                can_be_adjusted = false;
                continue;
            };
            if next_beam != beam_id {
                continue;
            }
            if e.up == next.up {
                return cross_beam_type;
            }
            if e.up && !next.up {
                if e.beamlet && next.beamlet {
                    has_opposing_beamlets = true;
                }
                up_down = true;
            }
            if !e.up && next.up {
                down_up = true;
            }
            if up_down && down_up {
                return cross_beam_type;
            }
        }
    }
    cross_beam_type.up_down = up_down;
    cross_beam_type.down_up = down_up;
    cross_beam_type.can_be_adjusted = can_be_adjusted;
    cross_beam_type.has_opposing_beamlets = has_opposing_beamlets;
    cross_beam_type
}

/// `HorizontalSpacing::applyCrossBeamSpacingCorrection`
/// (`horizontalspacing.cpp:836-870`). Returns the new segment width and the
/// width offset added to it (`Segment::widthOffset`).
fn apply_cross_beam_spacing_correction(
    spacing: &CrossBeamSpacing,
    width: i32,
    params: &CrossBeamParams,
) -> (i32, i32) {
    let displacement = params.note_head_width - params.stem_width;
    let mut width = width;
    let mut offset = 0;
    // `horizontalspacing.cpp:846-852`
    if spacing.up_down && spacing.can_be_adjusted {
        offset += displacement;
        width += displacement;
    } else if spacing.down_up && spacing.can_be_adjusted {
        offset -= displacement;
        width -= displacement;
    }
    // `horizontalspacing.cpp:854-861`
    if spacing.up_down {
        if spacing.has_opposing_beamlets {
            let min_beamlet_clearance = params.beam_min_len * 2 + params.beam_beam_padding;
            width = width.max(displacement + min_beamlet_clearance);
        } else {
            width = width.max(2 * displacement);
        }
    }
    // `horizontalspacing.cpp:863-869`
    if spacing.prevent_cross_staff_kerning {
        let padding = if spacing.ensure_min_stem_distance {
            params.stem_stem_padding
        } else {
            params.min_note_distance
        };
        width = width.max(params.note_head_width + padding);
    } else if spacing.ensure_min_stem_distance {
        width = width.max(params.stem_stem_padding);
    }
    (width, offset)
}

/// `HorizontalSpacing::minStemDistOnNonAdjacentCross`
/// (`horizontalspacing.cpp:872-911`): distance between the stem of a
/// down-stem chord of a cross beam and the preceding up-stem chord of the
/// same beam on an earlier segment.
fn min_stem_dist_on_non_adjacent_cross(
    this_seg: &[CbEvent],
    next_seg: &[CbEvent],
    beams: &[CbBeam],
    params: &CrossBeamParams,
) -> Option<i32> {
    let this_segment = this_seg.first()?.segment;
    let mut dist: Option<i32> = None;
    for chord in next_seg {
        if !chord.is_chord {
            continue;
        }
        let Some(beam_id) = chord.beam else {
            continue;
        };
        let beam = beams.get(beam_id)?;
        if !chord.has_stem || chord.up || !beam.cross {
            continue;
        }
        let Some(position) = beam
            .elements
            .iter()
            .position(|element| element.key == chord.key)
        else {
            continue;
        };
        let Some(previous) = position
            .checked_sub(1)
            .and_then(|index| beam.elements.get(index))
        else {
            continue;
        };
        if !previous.is_chord
            || previous.segment != this_segment
            || !previous.up
            || !previous.has_stem
        {
            continue;
        }
        let (Some(previous_stem), Some(chord_stem)) = (previous.stem_anchor, chord.stem_anchor)
        else {
            continue;
        };
        // C++ `prevChordOnBeam->x() + stem()->x()` uses `Stem::posX`, the
        // SMuFL stem anchor (`horizontalspacing.cpp:904-905`).
        let min_stem_dist = previous_stem - chord_stem + params.stem_stem_padding;
        dist = Some(dist.map_or(min_stem_dist, |value| value.max(min_stem_dist)));
    }
    dist
}

/// `HorizontalSpacing::checkCollisionsWithCrossStaffStems`
/// (`horizontalspacing.cpp:682-728`), for one `staffIdx`. Returns the new
/// minimum distance if any previous stem crosses a next-segment element.
fn check_collisions_with_cross_staff_stems(
    this_seg: &[CbEvent],
    next_seg: &[CbEvent],
    beams: &[CbBeam],
    staff_idx: isize,
    style: &StyleSettings,
    strokes: Strokes,
) -> Option<i32> {
    let this_segment = this_seg.first().map(|event| event.segment)?;
    let mut items_to_check: Vec<&CbEvent> = Vec::new();
    for element in next_seg {
        if element.v_staff() == staff_idx {
            if let Some(beam_id) = element.beam {
                if beams.get(beam_id).is_some_and(|beam| beam.cross) {
                    items_to_check.push(element);
                }
            }
        }
    }
    let mut cur_min_dist: Option<i32> = None;
    for cr in items_to_check {
        let Some(beam_id) = cr.beam else {
            continue;
        };
        let Some(beam) = beams.get(beam_id) else {
            continue;
        };
        let Some(potential) = beam
            .elements
            .iter()
            .find(|element| element.is_chord && element.segment == this_segment)
        else {
            // `horizontalspacing.cpp:706-708`: the source returns from the
            // whole function, even after earlier elements updated the
            // distance.
            return cur_min_dist;
        };
        if potential.up != cr.up || !potential.has_stem {
            return cur_min_dist;
        }
        let check_stem_collision = (cr.up && potential.v_staff > cr.v_staff())
            || (!cr.up && potential.v_staff < cr.v_staff());
        if !check_stem_collision {
            return cur_min_dist;
        }
        let Some(stem_anchor) = potential.stem_anchor else {
            return cur_min_dist;
        };
        let stem_left = strokes.stem_left(stem_anchor, potential.up);
        let previous_stem: Shape = (
            stem_left,
            stem_left + strokes.stem_width,
            -100_000,
            100_000,
            ShapeKind::Stem,
        );
        let next_shape: Vec<Shape> = next_seg
            .iter()
            .filter(|event| event.v_staff() == staff_idx)
            .flat_map(|event| event.shape.iter().copied())
            .collect();
        if next_shape.is_empty() {
            continue;
        }
        let min_dist = min_shape_distance(&[previous_stem], &next_shape, style);
        cur_min_dist = Some(cur_min_dist.map_or(min_dist, |value| value.max(min_dist)));
    }
    cur_min_dist
}

/// One note/rest's staff shape boxes relative to its segment base, used by
/// `checkCollisionsWithCrossStaffStems` (`Segment::staffShape(staffIdx)`).
fn event_shape(event: &Atom, offset: i32, bracket_padding: i32, strokes: Strokes) -> Vec<Shape> {
    let mut shape = Vec::new();
    match event.kind {
        AtomKind::Rest { duration, .. } => {
            let line = if duration == 0 { SP } else { 2 * SP };
            let box_ = glyph_box(atoms::rest_name(duration)).moved(offset, line);
            shape.push((
                box_.left,
                box_.right,
                box_.top,
                box_.bottom,
                ShapeKind::Rest,
            ));
        }
        AtomKind::Chord => {
            let Some(chord) = event.chord.as_ref() else {
                return shape;
            };
            let up = chord.stem_up;
            let own = intrinsic_mag(chord);
            let offsets = head_offsets(chord, strokes);
            let widths: Vec<i32> = chord
                .notes
                .iter()
                .map(|note| staff_len(atoms::glyph_width(note.head), own))
                .collect();
            for ((note, &head_x), &width) in chord.notes.iter().zip(&offsets).zip(&widths) {
                if note.hidden {
                    continue;
                }
                let left = offset + head_x;
                let right = left + width;
                let y = note.line * HALF_SP;
                shape.push((left, right, y - HALF_SP, y + HALF_SP, ShapeKind::Note));
                for ledger in ledger_lines(note.line) {
                    let ly = ledger * HALF_SP;
                    shape.push((
                        left - strokes.ledger_extension,
                        right + strokes.ledger_extension,
                        ly - strokes.ledger_width / 2,
                        ly + strokes.ledger_width / 2,
                        ShapeKind::Ledger,
                    ));
                }
            }
            for rect in crate::side_shapes::accidental_rects(event, offset, bracket_padding) {
                shape.push((
                    rect.left,
                    rect.right,
                    rect.top,
                    rect.bottom,
                    ShapeKind::Accidental,
                ));
            }
            if atoms::has_stem(chord.duration) && !chord.notes.is_empty() {
                let lines = chord.notes.iter().map(|note| note.line);
                let Some(high) = lines.clone().min() else {
                    return shape;
                };
                let Some(low) = lines.max() else {
                    return shape;
                };
                let anchor = if up {
                    chord.notes.first()
                } else {
                    chord.notes.last()
                };
                let head = anchor.map_or("noteheadBlack", |note| note.head);
                let left = offset - glyph_box(head).left
                    + strokes.stem_left(crate::layout::stem_anchor_x(head, up), up);
                let (top, bottom) = if up {
                    let y = low * HALF_SP;
                    (y - chord.stem_len, y + HALF_SP)
                } else {
                    let y = high * HALF_SP;
                    (y - HALF_SP, y + chord.stem_len)
                };
                shape.push((
                    left,
                    left + strokes.stem_width,
                    top,
                    bottom,
                    ShapeKind::Stem,
                ));
            }
        }
        _ => {}
    }
    shape
}

fn beamlets(events: &[(i32, &Atom)], group: &[usize]) -> Vec<usize> {
    let max_beams = group
        .iter()
        .map(|&index| usize::from(events[index].1.beams))
        .max()
        .unwrap_or(0);
    let mut result = Vec::new();
    for level in 0..max_beams {
        let mut run: Vec<usize> = Vec::new();
        for &index in group {
            let event = events[index].1;
            let (broken16, broken32) = calc_beam_breaks(event, level as i32);
            let broken = broken16 || broken32;
            if usize::from(event.beams) > level && !broken {
                run.push(index);
            } else {
                if run.len() == 1 && events[run[0]].1.chord.is_some() {
                    result.push(run[0]);
                }
                run.clear();
                if usize::from(event.beams) > level && broken {
                    run.push(index);
                }
            }
        }
        if run.len() == 1 && events[run[0]].1.chord.is_some() {
            result.push(run[0]);
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

/// Applies the four cross-beam spacing rules to the aligned measure atoms.
/// Files without any moved chord (`staffMove != 0`) return immediately, so
/// their spacing stays byte-for-byte unchanged.
pub(crate) fn apply(
    score: &Score,
    staffs: &[StaffInfo],
    style: &StyleSettings,
    all: &mut [Vec<MeasureAtom>],
    syllabic_beams: bool,
) {
    if all.is_empty() {
        return;
    }
    let params = CrossBeamParams::from_style(style);
    let strokes = Strokes::from_style(style);
    let bracket_padding = (style.bracketed_accidental_padding_sp * SP as f64) as i32;
    let measure_count = all.iter().map(Vec::len).min().unwrap_or(0);
    for measure_idx in 0..measure_count {
        if all.iter().all(|measures| {
            measures[measure_idx]
                .events
                .iter()
                .all(|event| event.staff_move == 0)
        }) {
            continue;
        }
        let base_count = all[0][measure_idx].segment_bases.len();
        if base_count == 0
            || all
                .iter()
                .any(|measures| measures[measure_idx].segment_bases.len() != base_count)
        {
            continue;
        }
        let mut bases: Vec<i32> = all[0][measure_idx].segment_bases.clone();
        let mut minima: Vec<Vec<i32>> = all
            .iter()
            .map(|measures| {
                let atom = &measures[measure_idx];
                let mut table = atom.segment_minima.clone();
                table.resize(base_count, 0);
                table
            })
            .collect();
        let mut events: Vec<CbEvent> = Vec::new();
        let mut slots: Vec<Vec<usize>> = Vec::with_capacity(all.len());
        for (staff_pos, measures) in all.iter().enumerate() {
            let atom = &measures[measure_idx];
            let model_staff = staffs.get(staff_pos).map_or(staff_pos, |info| info.index);
            let mut staff_slots = vec![usize::MAX; atom.events.len()];
            for (event_idx, event) in atom.events.iter().enumerate() {
                if event.grace
                    || !matches!(
                        event.kind,
                        AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
                    )
                {
                    continue;
                }
                let seg = usize::from(event.segment);
                let base = bases.get(seg).copied().unwrap_or(0);
                let offset = event.x - base;
                let is_chord = matches!(event.kind, AtomKind::Chord);
                let is_rest = !is_chord;
                let model_measure = score.measures.get(atom.ordinal);
                let model_segment = model_measure.and_then(|measure| measure.segments.get(seg));
                let model_cr = model_segment.and_then(|segment| {
                    segment.iter_elements().find_map(|(track, item)| {
                        if track.staff().index() == model_staff
                            && track.voice() as u32 == event.voice
                        {
                            match item {
                                SegmentItem::ChordRest(cr) => Some(cr),
                                _ => None,
                            }
                        } else {
                            None
                        }
                    })
                });
                let (visible, is_gap, is_full_measure_rest) = match model_cr {
                    Some(cr) => match &cr.kind {
                        ChordRestKind::Rest(rest) => {
                            (rest.visible, rest.gap, cr.is_full_measure_rest())
                        }
                        ChordRestKind::Chord(_) => (true, false, false),
                    },
                    None => (
                        true,
                        false,
                        matches!(event.kind, AtomKind::Rest { measure: true, .. }),
                    ),
                };
                let chord_up = event.chord.as_ref().is_none_or(|chord| chord.stem_up);
                let has_stem = event
                    .chord
                    .as_ref()
                    .is_some_and(|chord| atoms::has_stem(chord.duration));
                let stem_anchor = event
                    .chord
                    .as_ref()
                    .filter(|chord| has_stem && !chord.grace)
                    .map(|chord| {
                        let left = beam_stem_x(offset, event, chord.stem_up, strokes);
                        left + if chord.stem_up { strokes.stem_width } else { 0 }
                    });
                let key = events.len();
                staff_slots[event_idx] = key;
                events.push(CbEvent {
                    key,
                    track: (staff_pos as u32) * 4 + event.voice,
                    segment: event.segment,
                    source_staff: staff_pos,
                    staff_move: event.staff_move,
                    is_chord,
                    is_rest,
                    visible,
                    staff_visible: true,
                    up: chord_up,
                    has_stem,
                    is_gap,
                    is_full_measure_rest,
                    actual_ticks: crate::voices::actual_ticks(event),
                    beam: None,
                    beamlet: false,
                    stem_anchor,
                    shape: event_shape(event, offset, bracket_padding, strokes),
                });
            }
            slots.push(staff_slots);
        }
        let mut beams: Vec<CbBeam> = Vec::new();
        for staff_pos in 0..all.len() {
            let atom = &all[staff_pos][measure_idx];
            let pairs: Vec<(usize, usize)> = atom
                .events
                .iter()
                .enumerate()
                .filter(|(event_idx, _)| slots[staff_pos][*event_idx] != usize::MAX)
                .map(|(event_idx, _)| (event_idx, slots[staff_pos][event_idx]))
                .collect();
            if pairs.is_empty() {
                continue;
            }
            let slice: Vec<(i32, &Atom)> = pairs
                .iter()
                .map(|&(event_idx, _)| (atom.events[event_idx].x, &atom.events[event_idx]))
                .collect();
            for voice in 0..4u32 {
                for group in crate::layout::beam_groups(&slice, voice, syllabic_beams) {
                    let members: Vec<usize> = group
                        .iter()
                        .filter_map(|&slice_idx| pairs.get(slice_idx).map(|&(_, key)| key))
                        .collect();
                    if members.len() < 2 {
                        continue;
                    }
                    let moves: Vec<i8> = members
                        .iter()
                        .filter(|&&key| events[key].is_chord)
                        .map(|&key| events[key].staff_move)
                        .collect();
                    let min = moves.iter().copied().min().unwrap_or(0);
                    let max = moves.iter().copied().max().unwrap_or(0);
                    let cross_index = cross_staff::cross_index_bounds(min, max);
                    // `BeamLayout::layout1` (`beamlayout.cpp:237-287`) and
                    // `drawn_beams` (`layout.rs`): explicit beam direction,
                    // then moved chords, then multiple voices, then the
                    // notes' own direction. All chords of a non-cross beam
                    // share it.
                    let explicit = slice
                        .get(group[0])
                        .and_then(|(_, event)| event.beam_dir)
                        .map(|direction| direction == StemDirection::Up);
                    let chords_slice: Vec<usize> = group
                        .iter()
                        .copied()
                        .filter(|&slice_idx| slice[slice_idx].1.chord.is_some())
                        .collect();
                    let moved = cross_staff::beam_up(&slice, &chords_slice);
                    let first_event = slice[group[0]].1;
                    let last_event = slice[*group.last().unwrap()].1;
                    let group_start = first_event.tick;
                    let group_end = if last_event.measure == first_event.measure {
                        last_event.tick + last_event.ticks
                    } else {
                        i32::MAX
                    };
                    let multi_voice = slice.iter().any(|(_, event)| {
                        event.measure == first_event.measure
                            && event.voice != 0
                            && event.tick < group_end
                            && event.tick + event.ticks > group_start
                    });
                    let beam_up = match explicit {
                        Some(up) => up,
                        _ if moved.is_some() => moved == Some(true),
                        _ if multi_voice => first_event.voice.is_multiple_of(2),
                        _ => {
                            let custom = group.iter().find_map(|&slice_idx| {
                                let event = slice[slice_idx].1;
                                let chord = event.chord.as_ref()?;
                                let lines: Vec<i32> =
                                    chord.notes.iter().map(|note| note.line).collect();
                                (event.stem_dir.is_some()
                                    && chord.stem_up != atoms::auto_stem_up(&lines))
                                .then_some(chord.stem_up)
                            });
                            match custom {
                                Some(up) => up,
                                None => {
                                    let mut positions: Vec<i32> = group
                                        .iter()
                                        .filter_map(|&slice_idx| slice[slice_idx].1.chord.as_ref())
                                        .flat_map(|chord| chord.notes.iter().map(|note| note.line))
                                        .collect();
                                    positions.sort_unstable();
                                    positions.dedup();
                                    atoms::auto_stem_up(&positions)
                                }
                            }
                        }
                    };
                    let beamlet_slice_indices = beamlets(&slice, &group);
                    let beam_id = beams.len();
                    for &key in &members {
                        let event = &mut events[key];
                        event.beam = Some(beam_id);
                        event.up = if let Some(cross) = cross_index {
                            if event.is_chord {
                                cross_staff::cross_beam_chord_up(event.staff_move, cross)
                            } else {
                                beam_up
                            }
                        } else {
                            beam_up
                        };
                    }
                    for slice_idx in beamlet_slice_indices {
                        if let Some(&(_, key)) = pairs.get(slice_idx) {
                            events[key].beamlet = true;
                        }
                    }
                    let elements: Vec<CbBeamElement> = group
                        .iter()
                        .filter_map(|&slice_idx| pairs.get(slice_idx).map(|&(_, key)| key))
                        .map(|key| {
                            let event = &events[key];
                            CbBeamElement {
                                segment: event.segment,
                                key,
                                is_chord: event.is_chord,
                                has_stem: event.has_stem,
                                up: event.up,
                                v_staff: event.v_staff(),
                                stem_anchor: event.stem_anchor,
                            }
                        })
                        .collect();
                    beams.push(CbBeam {
                        cross: cross_index.is_some(),
                        elements,
                    });
                }
            }
        }
        let mut segment_events: Vec<Vec<CbEvent>> = vec![Vec::new(); base_count];
        for event in &events {
            if let Some(list) = segment_events.get_mut(usize::from(event.segment)) {
                list.push(event.clone());
            }
        }
        for list in &mut segment_events {
            list.sort_by_key(|event| event.track);
        }
        let model_measure = score.measures.get(all[0][measure_idx].ordinal);
        let is_chordrest: Vec<bool> = (0..base_count)
            .map(|segment| {
                model_measure
                    .and_then(|measure| measure.segments.get(segment))
                    .map_or(!segment_events[segment].is_empty(), |seg| {
                        seg.kind == SegmentType::ChordRest
                    })
            })
            .collect();
        let segment_ticks: Vec<i32> = (0..base_count)
            .map(|segment| {
                let Some(measure) = model_measure else {
                    return 1920;
                };
                let Some(seg) = measure.segments.get(segment) else {
                    return 1920;
                };
                let next = measure
                    .segments
                    .iter()
                    .skip(segment + 1)
                    .find(|next| next.kind != SegmentType::TimeTick && next.tick > seg.tick)
                    .map(|next| (next.tick - seg.tick).ticks(1920) as i32)
                    .unwrap_or_else(|| (measure.len - seg.tick).ticks(1920) as i32);
                next.max(1)
            })
            .collect();
        let density = ((style.spacing_density * SP as f64) as i32).max(1);
        for segment in 0..base_count {
            if is_chordrest[segment] && !segment_events[segment].is_empty() {
                let mut demands: Vec<(usize, i32)> = Vec::new();
                let mut floor_x = bases[segment];
                for previous in 0..segment {
                    if !is_chordrest[previous] {
                        continue;
                    }
                    let mut needed: Option<i32> = None;
                    if let Some(dist) = min_stem_dist_on_non_adjacent_cross(
                        &segment_events[previous],
                        &segment_events[segment],
                        &beams,
                        &params,
                    ) {
                        needed = Some(needed.map_or(dist, |value| value.max(dist)));
                    }
                    for target in 0..all.len() {
                        if let Some(dist) = check_collisions_with_cross_staff_stems(
                            &segment_events[previous],
                            &segment_events[segment],
                            &beams,
                            target as isize,
                            style,
                            strokes,
                        ) {
                            needed = Some(needed.map_or(dist, |value| value.max(dist)));
                        }
                    }
                    if let Some(needed) = needed {
                        let have = bases[segment] - bases[previous];
                        if needed > have {
                            demands.push((previous, needed));
                            floor_x = floor_x.max(bases[previous] + needed);
                        }
                    }
                }
                if floor_x > bases[segment] {
                    for minima_staff in &mut minima {
                        for &(previous, needed) in &demands {
                            atoms::reserve_minimum(
                                minima_staff,
                                &bases,
                                0,
                                previous as u16,
                                segment as u16,
                                needed,
                            );
                        }
                    }
                    let deficit = floor_x - bases[segment];
                    for base in &mut bases[segment..] {
                        *base += deficit;
                    }
                }
            }
            if is_chordrest[segment] && segment + 1 < base_count && is_chordrest[segment + 1] {
                let spacing = compute_cross_beam_spacing(
                    &segment_events[segment],
                    &segment_events[segment + 1],
                    &beams,
                    segment_ticks[segment],
                );
                let stretch = all[0][measure_idx]
                    .segment_stretch
                    .get(segment)
                    .copied()
                    .unwrap_or(0);
                if stretch > 0 {
                    let natural_width = crate::style::QUARTER_NOTE_SPACE * stretch / density;
                    let (new_natural, _offset) =
                        apply_cross_beam_spacing_correction(&spacing, natural_width, &params);
                    let current_span = bases[segment + 1] - bases[segment];
                    let shape_floor = minima
                        .iter()
                        .filter_map(|table| table.get(segment).copied())
                        .max()
                        .unwrap_or(0)
                        .clamp(0, current_span);
                    let new_span = if current_span > natural_width {
                        current_span.max(new_natural)
                    } else {
                        new_natural.max(shape_floor)
                    };
                    let delta = new_span - current_span;
                    if delta != 0 {
                        for base in &mut bases[segment + 1..] {
                            *base += delta;
                        }
                        if delta < 0 {
                            for minima_staff in &mut minima {
                                if let Some(minimum) = minima_staff.get_mut(segment) {
                                    *minimum = (*minimum).min(new_span.max(0));
                                }
                            }
                        }
                    }
                }
            }
        }
        for (staff_pos, measures) in all.iter_mut().enumerate() {
            let atom = &mut measures[measure_idx];
            if atom.segment_bases.len() != base_count {
                continue;
            }
            let old_last = atom.segment_bases.last().copied().unwrap_or(0);
            let tail = (atom.width - old_last).max(0);
            for (index, &new_base) in bases.iter().enumerate() {
                let old_base = atom.segment_bases[index];
                let delta = new_base - old_base;
                if delta == 0 {
                    continue;
                }
                atom.segment_bases[index] = new_base;
                for event in &mut atom.events {
                    if usize::from(event.segment) == index {
                        event.x += delta;
                    }
                }
                for direction in &mut atom.directions {
                    if usize::from(direction.segment) == index {
                        direction.x += delta;
                    }
                }
            }
            let new_last = atom.segment_bases.last().copied().unwrap_or(0);
            atom.width = new_last + tail;
            if let Some(table) = minima.get(staff_pos) {
                atom.segment_minima = table.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord_event(key: usize, segment: u16, up: bool, stem_anchor: i32) -> CbEvent {
        CbEvent {
            key,
            track: 0,
            segment,
            source_staff: 0,
            staff_move: 0,
            is_chord: true,
            is_rest: false,
            visible: true,
            staff_visible: true,
            up,
            has_stem: true,
            is_gap: false,
            is_full_measure_rest: false,
            actual_ticks: 240,
            beam: Some(0),
            beamlet: false,
            stem_anchor: Some(stem_anchor),
            shape: Vec::new(),
        }
    }

    #[test]
    fn min_stem_dist_on_non_adjacent_cross_ports_the_stem_formula() {
        // `horizontalspacing.cpp:904-905`: prev chord x + stem x - (next
        // chord x + stem x) + paddingTable[STEM][STEM].
        let params = CrossBeamParams {
            note_head_width: 1331,
            stem_width: 102,
            min_note_distance: 358,
            stem_stem_padding: 870,
            beam_beam_padding: 358,
            beam_min_len: 1126,
        };
        let previous = chord_event(0, 2, true, 1300);
        let next = chord_event(1, 3, false, 0);
        let beam = CbBeam {
            cross: true,
            elements: vec![
                CbBeamElement {
                    segment: 2,
                    key: 0,
                    is_chord: true,
                    has_stem: true,
                    up: true,
                    v_staff: 0,
                    stem_anchor: Some(1300),
                },
                CbBeamElement {
                    segment: 3,
                    key: 1,
                    is_chord: true,
                    has_stem: true,
                    up: false,
                    v_staff: 0,
                    stem_anchor: Some(0),
                },
            ],
        };
        let dist = min_stem_dist_on_non_adjacent_cross(
            core::slice::from_ref(&previous),
            core::slice::from_ref(&next),
            core::slice::from_ref(&beam),
            &params,
        );
        assert_eq!(dist, Some(1300 + 870));
        // A non-cross beam never triggers the rule (`:883`).
        let flat = CbBeam {
            cross: false,
            elements: beam.elements,
        };
        assert_eq!(
            min_stem_dist_on_non_adjacent_cross(
                core::slice::from_ref(&previous),
                core::slice::from_ref(&next),
                core::slice::from_ref(&flat),
                &params,
            ),
            None
        );
    }
}
