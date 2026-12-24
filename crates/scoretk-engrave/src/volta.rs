// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/volta.cpp` (`Volta::linePos`, `linePos`),
// `engraving/rendering/score/tlayout.cpp` (`layoutVoltaSegment`,
// `layoutTextLineBaseSegment`, `layoutSystemSLine`, `voltaMidEndSegmentStartX`),
// `engraving/rendering/score/systemlayout.cpp` (`layoutVoltas`) et
// `engraving/rendering/score/autoplace.cpp` (`autoplaceSpannerSegment`) de
// MuseScore Studio 4.7.4, Copyright (C) MuseScore Limited and others,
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
// You should have received a copy of the GNU General Public License along
// with this program. If not, see the LICENSE file at the root of this repository or
// <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Volta brackets: [`attach`] resolves each visible `Volta` spanner against the
//! pivot model and stores it in the measures it spans; [`place_system`] draws
//! the bracket of a system (style position, autoplace against the staff
//! horizon, vertical alignment of consecutive voltas, bold label).
//!
//! Geometry follows `Volta::linePos` (`dom/volta.cpp:343-422`) and
//! `TLayout::layoutTextLineBaseSegment` (`tlayout.cpp:5735-5975`):
//! - the horizontal line sits at the segment origin, the hooks go down by
//!   `voltaHook` and the text baseline is `voltaOffset.y` below it;
//! - text is left aligned at `voltaOffset.x`, bold by `voltaFontStyle`;
//! - a continuing system segment keeps its left hook only when it begins or is
//!   single, its right hook only when it ends or is single and closed;
//! - consecutive voltas (one's end tick is the next one's start tick, same
//!   staff) share the outermost height (`SystemLayout::layoutVoltas`).

use alloc::string::String;
use alloc::vec::Vec;

use scoretk_core::model::{BarLineType, Fraction, Score, SegmentItem, SegmentType, SpannerType};
use scoretk_smufl::{anchor, glyph, units_to_fixed};

use crate::atoms::{bar_code, Atom, AtomKind, MeasureAtom};
use crate::display::{DisplayItem, DisplayList, ItemKind};
use crate::hairpins::LINE_END_DISTANCE;
use crate::layout::{measure_header_end, skyline_from_items, PageSpec, SharedMeasure};
use crate::lines::autoplace;
use crate::style::{SP, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH};

/// One volta spanner, stored in every measure it spans on its staff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoltaAtom {
    /// Unique within one staff.
    pub id: u32,
    pub text: String,
    pub start_tick: Fraction,
    pub end_tick: Fraction,
    pub start_measure: usize,
    pub end_measure: usize,
    pub start_at_measure_start: bool,
    pub end_at_measure_end: bool,
    /// The measure starts with a repeat sign (`Measure::repeatStart`).
    pub start_repeat: bool,
    /// Model segment index of the anchor at the start (ChordRest or mid bar
    /// line); unused when the start falls on a measure boundary bar line.
    pub start_segment: Option<u16>,
    pub start_segment_is_bar: bool,
    pub start_bar_code: u8,
    /// Key signature segment at the same tick, for
    /// `voltaAlignStartBeforeKeySig`.
    pub start_key_sig_segment: Option<u16>,
    pub start_key_sig_fifths: i8,
    /// Model segment index of the end when the spanner ends inside a measure.
    pub end_segment: Option<u16>,
    pub end_segment_is_bar: bool,
    pub end_bar_code: u8,
    pub closed: bool,
}

/// Converts a model `BarLineType` to the engraver's bar-line code.
fn model_bar_code(kind: BarLineType) -> u8 {
    bar_code(kind).0
}

/// Last source measure covered by one displayed atom. A folded multi-measure
/// rest is represented by its first measure's atom, with `mm_rest_count`
/// source measures (`Measure::mmRestCount`, `measurelayout.cpp:196-208, 238`),
/// so the atom spans `ordinal .. ordinal + mm_rest_count - 1`.
fn atom_last_measure(atom: &MeasureAtom) -> usize {
    let count = usize::from(atom.mm_rest_count.max(1));
    atom.ordinal.saturating_add(count - 1)
}

/// Index of the atom whose folded source measures contain `measure`.
fn atom_containing(atoms: &[MeasureAtom], measure: usize) -> Option<usize> {
    atoms
        .iter()
        .position(|atom| measure >= atom.ordinal && measure <= atom_last_measure(atom))
}

/// Segment types `Score::tick2leftSegment` queries for a volta.
fn is_volta_anchor(kind: SegmentType) -> bool {
    matches!(
        kind,
        SegmentType::ChordRest
            | SegmentType::StartRepeatBarLine
            | SegmentType::EndBarLine
            | SegmentType::BarLine
    )
}

/// Finds `Score::tick2leftSegment` in one measure over the volta types.
fn segment_left(measure: &scoretk_core::model::Measure, tick: Fraction) -> Option<usize> {
    let mut previous = None;
    for (index, segment) in measure.segments.iter().enumerate() {
        if !is_volta_anchor(segment.kind) {
            continue;
        }
        if tick < segment.tick {
            return previous;
        }
        if tick == segment.tick {
            return Some(index);
        }
        previous = Some(index);
    }
    previous
}

fn bar_line_kind(measure: &scoretk_core::model::Measure, index: usize) -> u8 {
    measure
        .segments
        .get(index)
        .and_then(|segment| {
            segment.iter_elements().find_map(|(_, item)| match item {
                SegmentItem::BarLine(bar) => Some(model_bar_code(bar.kind)),
                _ => None,
            })
        })
        .unwrap_or(1)
}

/// Resolves the voltas of one staff into the measures they span.
pub(crate) fn attach(score: &Score, atoms: &mut [MeasureAtom]) {
    let mut id = 0;
    for spanner in &score.spanners {
        if spanner.kind != SpannerType::Volta
            || !spanner.visible
            || crate::measure_repeat::spanner_is_copied(score, spanner)
        {
            continue;
        }
        let Some(start_measure) = score.measures.iter().position(|measure| {
            spanner.start.tick >= measure.start_tick && spanner.start.tick < measure.end_tick()
        }) else {
            continue;
        };
        let end_measure = score
            .measures
            .iter()
            .position(|end| end.end_tick() >= spanner.end.tick)
            .unwrap_or(start_measure)
            .max(start_measure);
        let measure = &score.measures[start_measure];
        let start_at_measure_start = spanner.start.tick == measure.start_tick;
        let start_repeat = measure.start_bar_line.is_repeat_start();

        let start_segment = segment_left(measure, spanner.start.tick);
        let (start_segment_is_bar, start_bar_code) = match start_segment {
            Some(index) => {
                let kind = measure.segments[index].kind;
                let is_bar = matches!(
                    kind,
                    SegmentType::BarLine
                        | SegmentType::BeginBarLine
                        | SegmentType::StartRepeatBarLine
                        | SegmentType::EndBarLine
                );
                let code = if is_bar {
                    let code = bar_line_kind(measure, index);
                    if kind == SegmentType::StartRepeatBarLine && code == 1 {
                        4
                    } else {
                        code
                    }
                } else {
                    1
                };
                (is_bar, code)
            }
            None => (false, 1),
        };

        let (mut start_key_sig_segment, mut start_key_sig_fifths) = (None, 0);
        if !start_segment_is_bar {
            let mut previous = None;
            for (index, segment) in measure.segments.iter().enumerate() {
                if start_segment.is_some_and(|start| index >= start) {
                    break;
                }
                if segment.kind == SegmentType::KeySig && segment.tick == spanner.start.tick {
                    previous = Some(index);
                }
            }
            if let Some(index) = previous {
                let fifths = measure.segments[index]
                    .iter_elements()
                    .find_map(|(_, item)| match item {
                        SegmentItem::KeySig(key) => Some(key.transposed_key.fifths()),
                        _ => None,
                    })
                    .unwrap_or(0);
                start_key_sig_segment = u16::try_from(index).ok();
                start_key_sig_fifths = fifths;
            }
        }

        let end_measure_ref = &score.measures[end_measure];
        let end_at_measure_end = spanner.end.tick == end_measure_ref.end_tick();
        let end_segment = if end_at_measure_end {
            None
        } else {
            segment_left(end_measure_ref, spanner.end.tick)
        };
        let (end_segment_is_bar, end_bar_code) = match end_segment {
            Some(index) => {
                let kind = end_measure_ref.segments[index].kind;
                let is_bar = matches!(
                    kind,
                    SegmentType::BarLine
                        | SegmentType::BeginBarLine
                        | SegmentType::StartRepeatBarLine
                        | SegmentType::EndBarLine
                );
                let code = if is_bar {
                    let code = bar_line_kind(end_measure_ref, index);
                    if kind == SegmentType::StartRepeatBarLine && code == 1 {
                        4
                    } else {
                        code
                    }
                } else {
                    1
                };
                (is_bar, code)
            }
            None => (false, 1),
        };

        let volta = VoltaAtom {
            id,
            text: spanner.text.clone().unwrap_or_default(),
            start_tick: spanner.start.tick,
            end_tick: spanner.end.tick,
            start_measure,
            end_measure,
            start_at_measure_start,
            end_at_measure_end,
            start_repeat,
            start_segment: start_segment.and_then(|index| u16::try_from(index).ok()),
            start_segment_is_bar,
            start_bar_code,
            start_key_sig_segment,
            start_key_sig_fifths,
            end_segment: end_segment.and_then(|index| u16::try_from(index).ok()),
            end_segment_is_bar,
            end_bar_code,
            closed: spanner.volta.as_ref().is_some_and(|info| info.closed),
        };
        let duplicate = atoms.iter().any(|atom| {
            atom.voltas.iter().any(|prior| {
                prior.text == volta.text
                    && prior.start_tick == volta.start_tick
                    && prior.end_tick == volta.end_tick
                    && prior.closed == volta.closed
            })
        });
        if duplicate {
            continue;
        }
        id += 1;
        for atom in atoms.iter_mut() {
            // A folded multi-measure rest atom covers several source measures:
            // the volta belongs to it whenever its range meets the spanner
            // (`MeasureLayout::createMMRest`, `measurelayout.cpp:196-208`).
            if atom.ordinal <= end_measure && atom_last_measure(atom) >= start_measure {
                atom.voltas.push(volta.clone());
            }
        }
    }
}

/// Page context of one staff's system for [`place_system`].
pub(crate) struct VoltaPage<'a> {
    /// Atoms of the system's measures for this staff.
    pub atoms: &'a [MeasureAtom],
    pub grids: &'a [SharedMeasure],
    pub measure_xs: &'a [i32],
    /// Events of the system for this staff, and each measure's offset in it.
    pub events: &'a [(i32, &'a Atom)],
    pub event_offsets: &'a [usize],
    pub y: i32,
    pub part: usize,
    pub staff_mag: i32,
    pub spec: &'a PageSpec,
}

/// Width of the `repeatDot` glyph in fixed staff spaces.
fn dot_width() -> i32 {
    glyph("repeatDot").map_or(0, |item| units_to_fixed(item.bbox[2] - item.bbox[0]))
}

/// The effective bar line drawn after `local`'s measure: `(code, left, right)`.
fn boundary_after(
    atoms: &[MeasureAtom],
    local: usize,
    grids: &[SharedMeasure],
    measure_xs: &[i32],
) -> (u8, i32, i32) {
    let atom = &atoms[local];
    let next_start = atoms.get(local + 1).map_or(0, |next| next.start_bar.0);
    let grid = &grids[local];
    let bar_right = measure_xs[local] + grid.end();
    if atom.end_bar.0 == 1 && next_start == 4 {
        let code = 4;
        let left = bar_right; // grid.bar is 0 in this case (`end_width`).
        return (
            code,
            left,
            left + crate::barline_width::width(crate::atoms::BarCode(code)),
        );
    }
    let code = if atom.end_bar.0 == 0 {
        1
    } else {
        atom.end_bar.0
    };
    let width = crate::barline_width::width(crate::atoms::BarCode(code));
    let span = if grid.bar > 0 { grid.bar } else { width };
    (code, bar_right - span, bar_right)
}

/// Horizontal position of `Volta::linePos(Grip::START)` for this system.
fn start_x(page: &VoltaPage<'_>, volta: &VoltaAtom, local: usize) -> i32 {
    let spec = page.spec;
    let half = spec.volta_line_width / 2;
    let measure_x = page.measure_xs[local];
    let grid = &page.grids[local];
    let atom = &page.atoms[local];
    let at_system_start = local == 0;

    if volta.start_at_measure_start && at_system_start {
        if volta.start_repeat || atom.start_bar.0 == 4 || atom.start_bar.0 == 6 {
            let code = if atom.start_bar.0 == 4 { 4 } else { 6 };
            let bar_left = if code == 4 {
                let header =
                    measure_header_end(atom, page.events, page.event_offsets[local], measure_x)
                        .max(measure_x);
                header - THICK_BARLINE_WIDTH / 2
            } else {
                measure_x - THIN_BARLINE_WIDTH / 2
            };
            return bar_left + half;
        }
        // `Volta::linePos` line 385-386: a chord/rest segment at a system
        // start moves left by `barNoteDistance` and right by half a line width.
        if let Some(segment) = volta.start_segment {
            let segment_x = measure_x + grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
            if volta.start_segment_is_bar {
                return segment_x + half;
            }
            return segment_x - spec.bar_note_distance + half;
        }
        return measure_x + half;
    }

    if volta.start_at_measure_start {
        // Boundary after the previous measure of the system.
        if let Some(previous) = local.checked_sub(1) {
            let (code, _, right) =
                boundary_after(page.atoms, previous, page.grids, page.measure_xs);
            let mut x = right;
            if code == 5 && spec.volta_align_end_left_of_barline {
                x -= THICK_BARLINE_WIDTH;
            }
            return x - half;
        }
        return measure_x - half;
    }

    if spec.volta_align_start_before_key_sig && !volta.start_segment_is_bar {
        if let Some(segment) = volta.start_key_sig_segment {
            let mut x = measure_x + grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
            if volta.start_key_sig_fifths != 0 {
                let name = if volta.start_key_sig_fifths > 0 {
                    "accidentalSharp"
                } else {
                    "accidentalFlat"
                };
                if let Some(glyph) = glyph(name) {
                    if let Some((ax, _)) = anchor(glyph, "cutOutNW") {
                        x += units_to_fixed(ax);
                    }
                }
            }
            return x + if at_system_start { half } else { -half };
        }
    }

    if let Some(segment) = volta.start_segment {
        let segment_x = measure_x + grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
        if volta.start_segment_is_bar {
            let right = segment_x
                + crate::barline_width::width(crate::atoms::BarCode(volta.start_bar_code));
            return right - half;
        }
        return segment_x - spec.bar_note_distance - half;
    }
    measure_x + grid.end() - grid.bar - half
}

/// `TLayout::voltaMidEndSegmentStartX` (`tlayout.cpp:6676-6700`).
fn mid_end_start_x(page: &VoltaPage<'_>) -> i32 {
    let Some(first) = page.atoms.first() else {
        return 0;
    };
    let spec = page.spec;
    let measure_x = page.measure_xs[0];
    let grid = &page.grids[0];
    let code = first.start_bar.0;
    if code == 4 || code == 6 {
        let bar_left = if code == 4 {
            let header = measure_header_end(first, page.events, page.event_offsets[0], measure_x)
                .max(measure_x);
            header - THICK_BARLINE_WIDTH / 2
        } else {
            measure_x - THIN_BARLINE_WIDTH / 2
        };
        return bar_left;
    }
    if spec.volta_align_start_before_key_sig {
        // First key signature of the system's first measure.
        if let Some((index, fifths)) = first_key_signature(page) {
            let mut x = measure_x + grid.xs.get(usize::from(index)).copied().unwrap_or(0);
            if fifths != 0 {
                let name = if fifths > 0 {
                    "accidentalSharp"
                } else {
                    "accidentalFlat"
                };
                if let Some(glyph) = glyph(name) {
                    if let Some((ax, _)) = anchor(glyph, "cutOutNW") {
                        x += units_to_fixed(ax);
                    }
                }
            }
            return x;
        }
    }
    // `Measure::firstNoteRestSegmentX(true)`: header end plus one spatium,
    // at most the first chord/rest segment.
    let header = measure_header_end(first, page.events, page.event_offsets[0], measure_x);
    let first_note = first
        .events
        .iter()
        .enumerate()
        .find(|(_, event)| {
            matches!(
                event.kind,
                AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
            )
        })
        .and_then(|(index, _)| page.events.get(page.event_offsets[0] + index))
        .map_or(measure_x, |&(x, _)| x);
    (header + SP).min(first_note)
}

fn first_key_signature(page: &VoltaPage<'_>) -> Option<(u16, i8)> {
    let first = page.atoms.first()?;
    let mut found = None;
    for event in &first.events {
        if let AtomKind::KeySig { fifths, .. } = event.kind {
            found = Some((event.segment, fifths));
            break;
        }
    }
    found
}

/// `Volta::linePos(Grip::END)` (`dom/volta.cpp:343-422`).
fn end_x(page: &VoltaPage<'_>, volta: &VoltaAtom, local: usize) -> i32 {
    let spec = page.spec;
    let half = spec.volta_line_width / 2;
    let measure_x = page.measure_xs[local];
    let grid = &page.grids[local];
    let last_in_system = local + 1 >= page.atoms.len();

    if volta.end_at_measure_end {
        if last_in_system {
            // `linePos` line 405-411: at the system end the bracket stops
            // half a line width before the bar line right edge.
            let bar_right = measure_x + grid.end();
            return bar_right - half;
        }
        let (code, left, _) = boundary_after(page.atoms, local, page.grids, page.measure_xs);
        let mut x = left;
        if code == 5 || code == 6 {
            x += dot_width() + crate::style::REPEAT_DOT_SEPARATION;
        }
        return x + half;
    }

    if let Some(segment) = volta.end_segment {
        let segment_x = measure_x + grid.xs.get(usize::from(segment)).copied().unwrap_or(0);
        if volta.end_segment_is_bar {
            let mut x = segment_x;
            if volta.end_bar_code == 5 || volta.end_bar_code == 6 {
                x += dot_width() + crate::style::REPEAT_DOT_SEPARATION;
            }
            return x + half;
        }
        return segment_x;
    }
    measure_x + grid.end() - grid.bar - half
}

struct Seg {
    start_tick: Fraction,
    end_tick: Fraction,
    measure: usize,
    axis: i32,
    items: DisplayList,
}

/// Draws the voltas of one staff of a system; returns the drawn item range.
pub(crate) fn place_system(
    out: &mut DisplayList,
    page: &VoltaPage<'_>,
    staff_start: usize,
    decoration_start: Option<usize>,
) -> core::ops::Range<usize> {
    let first_drawn = out.items.len();
    let Some(first_atom) = page.atoms.first() else {
        return first_drawn..first_drawn;
    };
    let last_atom = page.atoms.last().expect("non-empty atoms");
    // Collect each volta once, in measure order.
    let mut voltas: Vec<&VoltaAtom> = Vec::new();
    let last_measure = atom_last_measure(last_atom);
    for atom in page.atoms {
        for volta in &atom.voltas {
            if !voltas.iter().any(|prior| prior.id == volta.id)
                && volta.start_measure <= last_measure
                && volta.end_measure >= first_atom.ordinal
            {
                voltas.push(volta);
            }
        }
    }
    if voltas.is_empty() {
        return first_drawn..first_drawn;
    }
    voltas.sort_by_key(|volta| (volta.start_tick.ticks(1920), volta.id));

    // Skyline of the staff as it stands before the voltas: everything drawn
    // before them in `SystemLayout::layoutSystemElements`, minus rehearsal
    // marks and tempo texts, which come after `layoutVoltas`.
    let mut temp = DisplayList::new(out.page);
    if let Some(start) = decoration_start {
        temp.items.extend_from_slice(&out.items[start..staff_start]);
    }
    temp.items.extend(
        out.items[staff_start..]
            .iter()
            .copied()
            .filter(|item| !matches!(item.kind, ItemKind::Tempo | ItemKind::RehearsalMark)),
    );
    let base = skyline_from_items(&temp.items, &temp, page.y, page.spec, true);

    let spec = page.spec;
    let lw = spec.volta_line_width;
    let hook = spec.volta_hook;
    let em = crate::layout::text_font_em(spec, spec.volta_font_size, true);
    let bold = spec.volta_font_style & 1 != 0;
    let mut segments = Vec::new();
    for volta in &voltas {
        let start_atom = atom_containing(page.atoms, volta.start_measure);
        let end_atom = atom_containing(page.atoms, volta.end_measure);
        let begins = start_atom.is_some();
        let ends = end_atom.is_some();
        // Locate the displayed atom that holds the boundary: a folded
        // multi-measure rest has the ordinal of its *first* source measure, so
        // subtracting ordinals would miss measures inside it and, after a
        // preceding fold, shift every following index.
        let local_start = start_atom.unwrap_or(0);
        let local_end = end_atom.unwrap_or(page.atoms.len() - 1);
        let (from, to) = match (begins, ends) {
            (true, true) => {
                let from = start_x(page, volta, local_start);
                let to = end_x(page, volta, local_end);
                (from, to)
            }
            (true, false) => {
                let from = start_x(page, volta, local_start);
                let last = page.atoms.len() - 1;
                let open = page.measure_xs[last] + page.grids[last].end()
                    - page.grids[last].bar
                    - LINE_END_DISTANCE;
                (from, open)
            }
            (false, true) => {
                let from = mid_end_start_x(page);
                let to = end_x(page, volta, local_end);
                (from, to)
            }
            (false, false) => {
                let from = mid_end_start_x(page);
                let last = page.atoms.len() - 1;
                let open = page.measure_xs[last] + page.grids[last].end()
                    - page.grids[last].bar
                    - LINE_END_DISTANCE;
                (from, open)
            }
        };
        if to <= from {
            continue;
        }

        let mut items = DisplayList::new(out.page);
        // Horizontal line: `boundingBoxOfLine` keeps the stroke width across
        // the axis and does not extend the endpoints along x.
        items.push(DisplayItem::rect(
            ItemKind::Volta,
            from,
            -lw / 2,
            to - from,
            lw,
        ));
        // Open/closed hooks: only at the beginning of a single/begin segment
        // and at the end of a single/end segment.
        if begins {
            items.push(DisplayItem::rect(
                ItemKind::Volta,
                from - lw / 2,
                0,
                lw,
                hook,
            ));
        }
        if ends && volta.closed {
            items.push(DisplayItem::rect(ItemKind::Volta, to - lw / 2, 0, lw, hook));
        }
        if begins && !volta.text.is_empty() {
            let x = from + spec.volta_offset_x;
            let baseline = spec.volta_offset_y;
            let cap = crate::layout::text_cap_height(&volta.text, em, bold);
            crate::layout::place_text_kind(
                &mut items,
                ItemKind::Volta,
                &volta.text,
                x,
                baseline - cap,
                em,
                bold,
                0,
                page.staff_mag,
            );
        }
        let mut boxes = Vec::new();
        for item in &items.items {
            if let Some((x0, y0, x1, y1)) = item.bbox(&items) {
                boxes.push((x0, y0, x1, y1));
            }
        }
        let axis = autoplace(
            &base,
            &boxes,
            spec.volta_pos_above,
            true,
            spec.volta_min_distance,
        );
        let measure = if begins {
            volta.start_measure
        } else {
            first_atom.ordinal
        };
        segments.push(Seg {
            start_tick: volta.start_tick,
            end_tick: volta.end_tick,
            measure,
            axis,
            items,
        });
    }

    // `SystemLayout::layoutVoltas` + `AlignmentLayout::alignItemsGroup`:
    // consecutive voltas of the same staff (one's end tick is the next one's
    // start tick) share the outermost y.
    let mut aligned = alloc::vec![false; segments.len()];
    for index in 0..segments.len() {
        if aligned[index] {
            continue;
        }
        let mut group = alloc::vec![index];
        aligned[index] = true;
        let mut last_end = segments[index].end_tick;
        for other in (index + 1)..segments.len() {
            if aligned[other] {
                continue;
            }
            if segments[other].start_tick == last_end {
                aligned[other] = true;
                last_end = segments[other].end_tick;
                group.push(other);
            }
        }
        if group.len() > 1 {
            let axis = group
                .iter()
                .map(|&member| segments[member].axis)
                .min()
                .unwrap_or(0);
            for member in group {
                segments[member].axis = axis;
            }
        }
    }

    let mut emitted = Vec::new();
    for mut segment in segments {
        out.set_measure(segment.measure, page.part);
        out.set_note(None);
        for mut item in segment.items.items.drain(..) {
            item.translate_y(page.y + segment.axis);
            emitted.push(item);
        }
    }
    for item in emitted {
        out.push(item);
    }
    first_drawn..out.items.len()
}
