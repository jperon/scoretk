// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp:1012-1115`
// (`HorizontalSpacing::computeMinMeasureWidth`, `enforceMinimumMeasureWidths`,
// `stretchMeasureToTargetWidth`, `stretchSegmentsToWidth`) and
// `src/engraving/dom/segment.cpp:2924-2940` (`Segment::hasAccidentals`) of
// MuseScore Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and
// others, modified (rewritten in Rust) in 2026.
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

//! Minimum measure width (`HorizontalSpacing::computeMinMeasureWidth` and
//! `enforceMinimumMeasureWidths`, `horizontalspacing.cpp:1012-1070`).

use alloc::vec::Vec;

use scoretk_core::model::{ChordRestKind, Fraction, Measure, Score, SegmentItem, SegmentType};

use crate::atoms::{Atom, MeasureAtom};
use crate::layout::PageSpec;
use crate::strokes::Strokes;

/// Inputs of `computeMinMeasureWidth` captured when the atom pass builds a
/// measure. `None` on hand-built atoms keeps them out of the minimum-width
/// pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MinMeasureInfo {
    /// First `ChordRest` segment at the measure start (`findFirstR`).
    pub first_cr_segment: Option<u16>,
    /// `(firstCR.x - minLeft()) - segment_bases[first_cr]`, invariant under
    /// the system-header shift.
    pub first_cr_ink_offset: i32,
    /// `Segment::hasAccidentals` (`dom/segment.cpp:2924-2940`).
    pub first_cr_has_accidentals: bool,
    /// Whether the first enabled segment of the source measure is the first
    /// chord/rest segment (`firstCRSegment == firstEnabled()`). A generated
    /// system header makes this false.
    pub first_cr_is_first_enabled: bool,
    /// Actual measure length (`Measure::ticks()`, `len`).
    pub ticks: Fraction,
    /// Nominal time-signature length (`Measure::timesig()`, `nominal_len`).
    pub timesig: Fraction,
}

impl MinMeasureInfo {
    /// Combines the information of the staves of one measure: shared
    /// `Segment::x` and `minLeft()` takes the leftmost shape over staves,
    /// `hasAccidentals` is true when any staff has one.
    pub(crate) fn merge(self, other: Self) -> Self {
        Self {
            first_cr_segment: self.first_cr_segment.or(other.first_cr_segment),
            first_cr_ink_offset: self.first_cr_ink_offset.min(other.first_cr_ink_offset),
            first_cr_has_accidentals: self.first_cr_has_accidentals
                || other.first_cr_has_accidentals,
            first_cr_is_first_enabled: self.first_cr_is_first_enabled
                && other.first_cr_is_first_enabled,
            ticks: self.ticks,
            timesig: self.timesig,
        }
    }
}

/// Geometry of the first chord/rest segment used before the measure is
/// spaced: whether it is the first enabled segment and whether its shape is
/// empty (an invisible or gap rest).
pub(crate) struct FirstCr {
    pub segment: Option<u16>,
    pub is_first_enabled: bool,
    pub shape_empty: bool,
    pub active_header_before: bool,
}

/// Finds the first `ChordRest` segment at the measure start and the first
/// enabled segment (`Measure::findFirstR(SegmentType::ChordRest, 0)`,
/// `dom/measure.cpp:741-751`, and `Measure::firstEnabled()`,
/// `dom/measure.h:208`). Ghost segments of a one-bar repeat are not MuseScore
/// segments and are skipped.
pub(crate) fn first_cr(
    score: &Score,
    measure: &Measure,
    staff_index: usize,
    ghost_flags: &[bool],
    first_measure: bool,
) -> FirstCr {
    let mut first_enabled = None;
    let mut first_cr = None;
    for (index, segment) in measure.segments.iter().enumerate() {
        if ghost_flags.get(index).copied().unwrap_or(false) {
            continue;
        }
        first_enabled.get_or_insert(index);
        if segment.kind == SegmentType::ChordRest && segment.tick == measure.start_tick {
            first_cr = Some(index);
            break;
        }
    }
    let shape_empty = first_cr.is_none_or(|index| {
        let segment = &measure.segments[index];
        let mut has_shape = false;
        for (track, item) in segment.iter_elements() {
            if track.staff().index() != staff_index {
                continue;
            }
            let SegmentItem::ChordRest(cr) = item else {
                continue;
            };
            match &cr.kind {
                ChordRestKind::Rest(rest) => {
                    if rest.visible && !rest.gap {
                        has_shape = true;
                    }
                }
                // A chord is visible as an element (`Chord::getProperty(Pid::VISIBLE)`
                // stays true, `dom/chord.cpp:1670`); its stem or heads make a shape.
                ChordRestKind::Chord(_) => has_shape = true,
            }
        }
        !has_shape
    });
    let active_header_before = first_cr.is_some_and(|cr| {
        measure.segments[..cr]
            .iter()
            .enumerate()
            .any(|(index, segment)| {
                if ghost_flags.get(index).copied().unwrap_or(false) {
                    return false;
                }
                match segment.kind {
                    SegmentType::KeySig | SegmentType::TimeSig => {
                        !crate::invisible_items::hidden_signature_segment(score, segment)
                            && segment
                                .iter_elements()
                                .any(|(track, _)| track.staff().index() == staff_index)
                    }
                    kind if kind.is_clef_type() => true,
                    SegmentType::ChordRest | SegmentType::TimeTick => false,
                    _ => segment
                        .iter_elements()
                        .any(|(track, _)| track.staff().index() == staff_index),
                }
            })
    });
    FirstCr {
        segment: first_cr.and_then(|index| u16::try_from(index).ok()),
        is_first_enabled: !first_measure && first_cr.is_some() && first_cr == first_enabled,
        shape_empty,
        active_header_before,
    }
}

/// Captures `firstCR.x - firstCR.minLeft()` and `hasAccidentals` once the
/// atom events are built. `following_left_parts` already models the same
/// shape (heads, accidentals, ledger lines, parentheses, chord lines, grace
/// notes) used by spacing and `TLayout`.
pub(crate) fn info_for(
    measure: &Measure,
    first: &FirstCr,
    events: &[Atom],
    segment_bases: &[i32],
    bracket_padding: i32,
    arpeggio_note_distance: i32,
    strokes: Strokes,
) -> MinMeasureInfo {
    let mut ink_offset = 0;
    let mut has_accidentals = false;
    if let Some(segment) = first.segment {
        if !first.shape_empty {
            let Some(base) = segment_bases.get(usize::from(segment)).copied() else {
                return MinMeasureInfo {
                    first_cr_segment: None,
                    first_cr_ink_offset: 0,
                    first_cr_has_accidentals: false,
                    first_cr_is_first_enabled: first.is_first_enabled,
                    ticks: measure.len,
                    timesig: measure.nominal_len,
                };
            };
            let seg_events: Vec<Atom> = events
                .iter()
                .filter(|event| event.segment == segment)
                .cloned()
                .collect();
            has_accidentals = seg_events.iter().any(|event| {
                event
                    .chord
                    .as_ref()
                    .is_some_and(|chord| chord.notes.iter().any(|note| note.accidental.is_some()))
            });
            let parts = crate::right_aligned::following_left_parts(
                &seg_events,
                0,
                bracket_padding,
                arpeggio_note_distance,
                strokes,
            );
            if let Some(min_left) = parts.iter().map(|part| part.left).min() {
                ink_offset = min_left - base;
            }
        }
    }
    MinMeasureInfo {
        first_cr_segment: first.segment,
        first_cr_ink_offset: ink_offset,
        first_cr_has_accidentals: has_accidentals,
        first_cr_is_first_enabled: first.is_first_enabled,
        ticks: measure.len,
        timesig: measure.nominal_len,
    }
}

/// `minWidth *= (m->ticks() / m->timesig()).toDouble()` (`:1023-1025`).
fn anacrusis_scaled(min_width: i32, ticks: Fraction, timesig: Fraction) -> i32 {
    if ticks < timesig && ticks.is_positive() && timesig.is_positive() {
        let numerator = i128::from(min_width)
            * i128::from(ticks.numerator())
            * i128::from(timesig.denominator());
        let denominator = i128::from(ticks.denominator()) * i128::from(timesig.numerator());
        if denominator > 0 {
            return ((numerator + denominator / 2) / denominator) as i32;
        }
    }
    min_width
}

/// Target content width (without the end bar line, which our layout adds
/// separately) from `HorizontalSpacing::computeMinMeasureWidth`
/// (`horizontalspacing.cpp:1012-1046`).
///
/// `header_shift` is the width added by a generated system header when the
/// measure is measured before that header is inserted; `atom` bases must be
/// the source bases in that case. When enforcing on an already augmented
/// atom, pass `header_shift = 0` and `has_header` accordingly.
fn target_content(
    atom: &MeasureAtom,
    info: &MinMeasureInfo,
    spec: &PageSpec,
    header_shift: i32,
    has_header: bool,
    max_sys_width: i32,
    end_bar_width: i32,
) -> i32 {
    let mut min_width = spec.min_measure_width.min(max_sys_width);
    min_width = anacrusis_scaled(min_width, info.ticks, info.timesig);
    if let Some(segment) = info.first_cr_segment {
        let first_enabled = info.first_cr_is_first_enabled && !has_header;
        if !first_enabled {
            let base = atom
                .segment_bases
                .get(usize::from(segment))
                .copied()
                .unwrap_or(0);
            let ink_left = base + info.first_cr_ink_offset + header_shift;
            let bar_distance = if info.first_cr_has_accidentals {
                spec.bar_accidental_distance
            } else {
                spec.bar_note_distance
            };
            min_width += ink_left - bar_distance;
        }
    }
    min_width = min_width.min(max_sys_width);
    (min_width - end_bar_width).max(0)
}

/// Width a measure needs beyond its current atom width from the minimum
/// measure width rule, for the breaking pass. Returns `(target_content,
/// extra)`.
pub(crate) fn needed_width(
    atom: &MeasureAtom,
    spec: &PageSpec,
    header_shift: i32,
    has_header: bool,
    max_sys_width: i32,
    end_bar_width: i32,
) -> (i32, i32) {
    if atom.mm_rest_one || atom.mm_rest_count > 1 {
        return (atom.width, 0);
    }
    let Some(info) = atom.min_measure else {
        return (atom.width, 0);
    };
    let target = target_content(
        atom,
        &info,
        spec,
        header_shift,
        has_header,
        max_sys_width,
        end_bar_width,
    );
    let natural = atom.width + header_shift;
    (target.max(natural), (target - natural).max(0))
}

/// Computes the stretched segment bases and measure width from a spring set
/// (`HorizontalSpacing::stretchSegmentsToWidth`, `horizontalspacing.cpp:
/// 1087-1115`). `springs` holds `(segment index, duration stretch * 1024)`.
fn stretch_plan(
    bases: &[i32],
    width: i32,
    springs: &[(usize, i32)],
    target: i32,
) -> Option<(Vec<i32>, i32, Vec<i32>)> {
    if target <= width || bases.is_empty() || springs.is_empty() {
        return None;
    }
    struct Spring {
        index: usize,
        width: f64,
        stretch: f64,
        pre_tension: f64,
    }
    let mut list: Vec<Spring> = springs
        .iter()
        .map(|&(index, stretch)| {
            let next = bases.get(index + 1).copied().unwrap_or(width);
            let span = f64::from(next - bases[index]);
            let stretch = f64::from(stretch.max(1)) / 1024.0;
            // `springConst = 1 / s.stretch(); preTension = width * springConst`
            Spring {
                index,
                width: span,
                stretch,
                pre_tension: span / stretch,
            }
        })
        .collect();
    list.sort_by(|a, b| {
        a.pre_tension
            .partial_cmp(&b.pre_tension)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    let delta = f64::from(target - width);
    let mut inverse_spring_const = 0.0_f64;
    let mut total = delta;
    let mut force = 0.0_f64;
    for (position, spring) in list.iter().enumerate() {
        inverse_spring_const += spring.stretch;
        total += spring.width;
        force = total / inverse_spring_const;
        if position + 1 == list.len() || force >= list[position + 1].pre_tension {
            break;
        }
    }
    let mut new_widths: Vec<Option<f64>> = alloc::vec![None; bases.len()];
    for spring in &list {
        if force > spring.pre_tension {
            new_widths[spring.index] = Some(force * spring.stretch);
        }
    }
    let mut shift = 0i64;
    let mut new_bases = bases.to_vec();
    let mut segment_shifts = alloc::vec![0i32; bases.len()];
    for index in 0..bases.len() {
        segment_shifts[index] = shift as i32;
        new_bases[index] = bases[index] + shift as i32;
        let next = bases.get(index + 1).copied().unwrap_or(width);
        let old_span = next - bases[index];
        if let Some(new_width) = new_widths[index] {
            let rounded = new_width.round() as i32;
            shift += i64::from(rounded - old_span);
        }
    }
    Some((new_bases, width + shift as i32, segment_shifts))
}

fn apply_plan(atom: &mut MeasureAtom, new_bases: Vec<i32>, new_width: i32, segment_shifts: &[i32]) {
    atom.segment_bases = new_bases;
    atom.width = new_width;
    for event in &mut atom.events {
        if event.segment == u16::MAX {
            continue;
        }
        if let Some(&movement) = segment_shifts.get(usize::from(event.segment)) {
            event.x += movement;
        }
    }
    for direction in &mut atom.directions {
        if let Some(&movement) = segment_shifts.get(usize::from(direction.segment)) {
            direction.x += movement;
        }
    }
}

/// Applies the shared minimum measure width to every staff of one measure
/// (`HorizontalSpacing::enforceMinimumMeasureWidths`, `:1048-1064`).
pub(crate) fn enforce_measure(
    all: &mut [Vec<MeasureAtom>],
    measure: usize,
    spec: &PageSpec,
    max_sys_width: i32,
) {
    let mut merged: Option<MinMeasureInfo> = None;
    let mut has_header = false;
    let mut shared_width = 0;
    for atoms in all.iter() {
        let Some(atom) = atoms.get(measure) else {
            continue;
        };
        if atom.mm_rest_one || atom.mm_rest_count > 1 {
            return;
        }
        if let Some(info) = atom.min_measure {
            merged = Some(match merged {
                Some(previous) => previous.merge(info),
                None => info,
            });
        }
        has_header |= atom.header_width > 0;
        shared_width = shared_width.max(atom.width);
    }
    let Some(info) = merged else {
        return;
    };
    let Some(reference) = all.iter().filter_map(|atoms| atoms.get(measure)).next() else {
        return;
    };
    let end_bar_width = crate::barline_width::width(reference.end_bar, &reference.bar_style);
    let target = target_content(
        reference,
        &info,
        spec,
        0,
        has_header,
        max_sys_width,
        end_bar_width,
    );
    if target <= shared_width || reference.segment_bases.is_empty() {
        return;
    }
    let bases = reference.segment_bases.clone();
    let mut springs: Vec<(usize, i32)> = Vec::new();
    for index in 0..bases.len() {
        let any = all.iter().any(|atoms| {
            atoms
                .get(measure)
                .is_some_and(|atom| crate::timetick::is_spring(atom, index))
        });
        if any {
            let stretch = all
                .iter()
                .filter_map(|atoms| atoms.get(measure))
                .filter_map(|atom| atom.segment_stretch.get(index).copied())
                .max()
                .unwrap_or(1024);
            springs.push((index, stretch));
        }
    }
    let Some((new_bases, new_width, shifts)) = stretch_plan(&bases, shared_width, &springs, target)
    else {
        return;
    };
    for atoms in all.iter_mut() {
        if let Some(atom) = atoms.get_mut(measure) {
            apply_plan(atom, new_bases.clone(), new_width, &shifts);
        }
    }
}
