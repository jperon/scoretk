// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/dom/system.cpp:1035-1047`
// (`System::firstNoteRestSegmentX`) and `:1055-1066`
// (`System::endingXForOpenEndedLines`) and of
// `src/engraving/dom/measure.cpp:3325-3402`
// (`Measure::firstNoteRestSegmentX`, `Measure::endingXForOpenEndedLines`) of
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

//! Horizontal ends of lines cut by a system break.
//!
//! `System::firstNoteRestSegmentX(true)` and
//! `System::endingXForOpenEndedLines()` are shared by slurs, ties, hairpins,
//! ottavas, pedals, trills, voltas and glissandos in MuseScore 4.7.4
//! (`rendering/score/slurtielayout.cpp:171, 1625, 2010`,
//! `tlayout.cpp:4734-4747, 6648-6666`).

use alloc::vec::Vec;

use crate::atoms::{glyph_width, Atom, AtomKind, MeasureAtom};
use crate::breaking::SystemPlan;
use crate::layout::{time_sig_rect, PageSpec, SharedMeasure};
use crate::style::{THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH};

/// The two open ends of a system, in absolute page x.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpenEnds {
    /// `System::firstNoteRestSegmentX(true)`: start of a line continuing from
    /// the previous system.
    pub start: i32,
    /// `System::endingXForOpenEndedLines()`: end of a line continuing on the
    /// next system.
    pub end: i32,
    /// `x` of the `StartRepeatBarLine` segment at the start of the system,
    /// when the first measure starts with a repeat (`voltaMidEndSegmentStartX`,
    /// `tlayout.cpp:6687-6698`).
    pub repeat_bar_left: Option<i32>,
}

/// The system-wide inputs of the open ends.
pub(crate) struct Context<'a> {
    /// Measure atoms of every staff (indexed by staff index).
    pub atoms: &'a [Vec<MeasureAtom>],
    /// Visible staff indices of the system.
    pub visible: &'a [usize],
    pub system: &'a SystemPlan,
    pub grids: &'a [SharedMeasure],
    /// Absolute left x of every measure of the system.
    pub measure_xs: &'a [i32],
}

/// Computes both open ends of one system.
pub(crate) fn for_system(ctx: &Context<'_>, spec: &PageSpec) -> OpenEnds {
    let start = first_note_rest_segment_x(ctx, spec, true);
    let end = ending_x_for_open_ended_lines(ctx, spec);
    let repeat_bar_left = repeat_bar_left(ctx);
    OpenEnds {
        start,
        end,
        repeat_bar_left,
    }
}

fn is_chord_rest(kind: &AtomKind) -> bool {
    matches!(
        kind,
        AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
    )
}

fn is_header(kind: &AtomKind) -> bool {
    matches!(
        kind,
        AtomKind::Clef { .. } | AtomKind::KeySig { .. } | AtomKind::TimeSig { .. }
    )
}

/// Ordering key of a header segment before the first chord/rest. Synthetic
/// system-header clef and key (`with_system_header`) precede the source
/// segments (`measurelayout.cpp:2673-2739`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SegmentKey {
    Synthetic(u8),
    Source(u16),
}

fn segment_key(event: &Atom) -> Option<SegmentKey> {
    if !is_header(&event.kind) {
        return None;
    }
    if event.segment == u16::MAX {
        let rank = match event.kind {
            AtomKind::Clef { .. } => 0,
            AtomKind::KeySig { .. } => 1,
            AtomKind::TimeSig { .. } => 2,
            _ => return None,
        };
        Some(SegmentKey::Synthetic(rank))
    } else {
        Some(SegmentKey::Source(event.segment))
    }
}

/// Events of a measure before its first chord/rest segment.
fn header_prefix(atom: &MeasureAtom) -> impl Iterator<Item = &Atom> {
    atom.events
        .iter()
        .take_while(|event| !is_chord_rest(&event.kind))
}

/// Right ink edge of one header element relative to its segment origin, in
/// fixed staff spaces. Mirrors `TLayout::layoutClef`, `layoutKeySig` and
/// `layoutTimeSig` (`tlayout.cpp:1694-1727, 3399-3630, 6044-6185`) as drawn
/// by the page. `measure_header_end` adds `KEYSIG_ACCIDENTAL_DISTANCE` after a
/// non-empty key signature explicitly; `System::firstNoteRestSegmentX` uses
/// the ink edge itself (`e->ldata()->bbox().right()`, `measure.cpp:3350-3354`).
pub(crate) fn header_element_width(event: &Atom) -> i32 {
    match event.kind {
        AtomKind::Clef { name, small, .. } => {
            glyph_width(name) * crate::courtesy::clef_mag(small) / 1024
        }
        AtomKind::KeySig {
            fifths, naturals, ..
        } => crate::key_naturals::key_width(fifths, naturals),
        AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } => crate::timesig::symbol_width(time_type).unwrap_or_else(|| {
            time_sig_rect(u32::from(numerator))
                .0
                .max(time_sig_rect(u32::from(denominator)).0)
        }),
        _ => 0,
    }
}

/// Position of the first source `ChordRest` segment of the system's first
/// measure, from all staves (as `Measure::firstNoteRestSegmentX` walks the
/// measure's segments, not one staff's).
fn first_chord_rest(ctx: &Context<'_>) -> Option<i32> {
    if ctx.system.count == 0 || ctx.grids.is_empty() || ctx.measure_xs.is_empty() {
        return None;
    }
    let measure = ctx.system.first;
    let grid = &ctx.grids[0];
    let measure_x = ctx.measure_xs[0];
    let mut first: Option<(u16, i32)> = None;
    for staff in ctx.atoms {
        let Some(atom) = staff.get(measure) else {
            continue;
        };
        let Some(event) = atom.events.iter().find(|event| is_chord_rest(&event.kind)) else {
            continue;
        };
        let segment = event.segment;
        let x = if segment != u16::MAX {
            measure_x
                + grid
                    .xs
                    .get(usize::from(segment))
                    .copied()
                    .unwrap_or(event.x)
        } else {
            measure_x + event.x
        };
        if first.is_none_or(|(known, _)| segment < known) {
            first = Some((segment, x));
        }
    }
    first.map(|(_, x)| x)
}

/// Maximum right ink edge of the chosen header segment's elements in the
/// system's first measure, over visible staves (`Measure::firstNoteRestSegmentX`,
/// `measure.cpp:3343-3360`).
fn header_right(ctx: &Context<'_>, key: SegmentKey) -> i32 {
    let measure = ctx.system.first;
    let grid = &ctx.grids[0];
    let measure_x = ctx.measure_xs[0];
    let mut right = measure_x;
    for &staff_index in ctx.visible {
        let Some(atom) = ctx
            .atoms
            .get(staff_index)
            .and_then(|staff| staff.get(measure))
        else {
            continue;
        };
        for event in atom.events.iter() {
            if is_chord_rest(&event.kind) {
                break;
            }
            if !is_header(&event.kind) {
                continue;
            }
            if segment_key(event) != Some(key) {
                continue;
            }
            let x =
                crate::layout::shared_event_x(event, grid, measure_x) + header_element_width(event);
            right = right.max(x);
        }
    }
    right
}

/// `StartRepeatBarLine` segment's left edge at the system start
/// (`measurelayout.cpp:1102-1113` and `layout.rs`'s `start_repeat_x`).
fn repeat_bar_left(ctx: &Context<'_>) -> Option<i32> {
    if ctx.system.count == 0 || ctx.grids.is_empty() || ctx.measure_xs.is_empty() {
        return None;
    }
    let measure = ctx.system.first;
    let bar = ctx
        .atoms
        .iter()
        .find_map(|staff| staff.get(measure))
        .map_or(0, |atom| atom.start_bar.0);
    if bar != 4 && bar != 6 {
        return None;
    }
    if bar == 4 {
        // A start repeat at a system start is drawn after the first visible
        // staff's header (`layout.rs`, `start_repeat_x`), whose width comes
        // from `measure_header_end` (`Measure::firstNoteRestSegmentX` uses
        // the `StartRepeatBarLine` segment position, `measure.cpp:3354-3358`).
        let staff_index = *ctx.visible.first()?;
        let atom = ctx.atoms.get(staff_index)?.get(measure)?;
        let grid = &ctx.grids[0];
        let measure_x = ctx.measure_xs[0];
        let placed: Vec<(i32, &Atom)> = atom
            .events
            .iter()
            .map(|event| (crate::layout::shared_event_x(event, grid, measure_x), event))
            .collect();
        let header = crate::layout::measure_header_end(atom, &placed, 0, measure_x).max(measure_x);
        Some(header - THICK_BARLINE_WIDTH / 2)
    } else {
        // Other start bars are anchored on the system's left edge.
        Some(ctx.measure_xs[0] - THIN_BARLINE_WIDTH / 2)
    }
}

/// Port of `System::firstNoteRestSegmentX(leading)` and
/// `Measure::firstNoteRestSegmentX(leading)` (`dom/system.cpp:1035-1047`,
/// `dom/measure.cpp:3325-3381`).
pub(crate) fn first_note_rest_segment_x(ctx: &Context<'_>, spec: &PageSpec, leading: bool) -> i32 {
    let margin = spec.header_to_line_start_distance;
    let Some(note_rest_pos) = first_chord_rest(ctx) else {
        return margin;
    };
    if !leading {
        return note_rest_pos;
    }
    // A `startRepeatBarLine` segment is inserted before the first chord/rest
    // (`measurelayout.cpp:1102-1113`) and is the active segment immediately
    // before it.
    if let Some(left) = repeat_bar_left(ctx) {
        let bar = ctx
            .atoms
            .iter()
            .find_map(|staff| staff.get(ctx.system.first))
            .map_or(0, |atom| atom.start_bar.0);
        let width = if bar == 6 {
            crate::barline_width::width(crate::atoms::BarCode(6))
        } else {
            crate::barline_width::width(crate::atoms::BarCode(4))
        };
        return (left + width + spec.line_end_to_barline_distance).min(note_rest_pos);
    }
    // The active segment just before the first chord/rest, skipping segments
    // whose elements are invisible (`Measure::firstNoteRestSegmentX`,
    // `measure.cpp:3343-3353`). The atom pass only keeps drawn header
    // elements; the preceding header is the latest one before the chord/rest.
    let mut chosen: Option<SegmentKey> = None;
    for &staff_index in ctx.visible {
        let Some(atom) = ctx
            .atoms
            .get(staff_index)
            .and_then(|staff| staff.get(ctx.system.first))
        else {
            continue;
        };
        for event in header_prefix(atom) {
            if let Some(key) = segment_key(event) {
                if chosen.is_none_or(|known| key > known) {
                    chosen = Some(key);
                }
            }
        }
    }
    let Some(key) = chosen else {
        // No header segment before the first chord/rest: the system's first
        // measure is first in its system, so the note/rest position is kept
        // (`measure.cpp:3362-3380`).
        return note_rest_pos;
    };
    let right = header_right(ctx, key);
    (right + margin).min(note_rest_pos)
}

/// Port of `System::endingXForOpenEndedLines()` and
/// `Measure::endingXForOpenEndedLines()` (`dom/system.cpp:1055-1066`,
/// `dom/measure.cpp:3383-3400`): the last `BarLineType` segment's left edge,
/// which precedes any courtesy trailer segments, minus
/// `lineEndToBarlineDistance`.
pub(crate) fn ending_x_for_open_ended_lines(ctx: &Context<'_>, spec: &PageSpec) -> i32 {
    let margin = spec.line_end_to_barline_distance;
    if ctx.grids.is_empty() || ctx.measure_xs.is_empty() {
        return -margin;
    }
    let last = ctx.grids.len() - 1;
    // `SharedMeasure::bar` already includes the courtesy trailer placed after
    // the bar line (`layout.rs`'s `trailer_width`), so `end() - bar` is the
    // bar line's left edge before the trailer.
    ctx.measure_xs[last] + ctx.grids[last].end() - ctx.grids[last].bar - margin
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atoms::{AtomKind, BarCode, MeasureAtom};
    use crate::breaking::SystemPlan;
    use crate::layout::SharedMeasure;
    use crate::style::SP;
    use scoretk_core::model::ClefType;

    fn measure(_x: i32, events: Vec<Atom>, start_bar: u8) -> MeasureAtom {
        MeasureAtom {
            events,
            start_bar: BarCode(start_bar),
            ..MeasureAtom::default()
        }
    }

    fn ctx<'a>(
        atoms: &'a [Vec<MeasureAtom>],
        visible: &'a [usize],
        system: &'a SystemPlan,
        grids: &'a [SharedMeasure],
        measure_xs: &'a [i32],
    ) -> Context<'a> {
        Context {
            atoms,
            visible,
            system,
            grids,
            measure_xs,
        }
    }

    fn spec() -> PageSpec {
        PageSpec::default()
    }

    type Fixture = (
        Vec<Vec<MeasureAtom>>,
        Vec<usize>,
        SystemPlan,
        Vec<SharedMeasure>,
        Vec<i32>,
    );

    fn one_measure(events: &[Atom], grid: SharedMeasure, measure_x: i32) -> Fixture {
        let atoms = alloc::vec![alloc::vec![measure(measure_x, events.to_vec(), 1)]];
        let visible = alloc::vec![0];
        let system = SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 0,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: alloc::vec![0],
            visible_staves: alloc::vec![0],
        };
        (
            atoms,
            visible,
            system,
            alloc::vec![grid],
            alloc::vec![measure_x],
        )
    }

    #[test]
    fn a_header_key_signature_delays_the_line_start() {
        let clef = Atom::at_segment(
            512,
            AtomKind::Clef {
                name: "gClef",
                clef: ClefType::G,
                small: false,
            },
            u16::MAX,
        );
        let key = Atom::at_segment(
            512 + glyph_width("gClef") + 819 + 102,
            AtomKind::KeySig {
                fifths: 4,
                prev_fifths: 4,
                naturals: crate::key_naturals::KeyNaturals::NONE,
                clef: ClefType::G,
            },
            u16::MAX,
        );
        let note = Atom::at_segment(6000, AtomKind::Chord, 0);
        let grid = SharedMeasure {
            bases: alloc::vec![6000],
            xs: alloc::vec![6000, 7000],
            bar: 184,
            lead: 0,
        };
        let (atoms, visible, system, grids, xs) = one_measure(&[clef, key, note], grid, 100);
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        let start = first_note_rest_segment_x(&c, &spec(), true);
        assert!(start > 100 + 512 + glyph_width("gClef"));
        assert!(start <= 100 + 6000);
    }

    #[test]
    fn the_start_is_capped_at_the_first_note() {
        let clef = Atom::at_segment(
            512,
            AtomKind::Clef {
                name: "gClef",
                clef: ClefType::G,
                small: false,
            },
            u16::MAX,
        );
        let note = Atom::at_segment(600, AtomKind::Chord, 0);
        let grid = SharedMeasure {
            bases: alloc::vec![600],
            xs: alloc::vec![600, 1000],
            bar: 184,
            lead: 0,
        };
        let (atoms, visible, system, grids, xs) = one_measure(&[clef, note], grid, 0);
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        assert_eq!(first_note_rest_segment_x(&c, &spec(), true), 600);
    }

    #[test]
    fn a_repeat_start_pushes_the_open_end_after_the_bar_line() {
        let clef = Atom::at_segment(
            512,
            AtomKind::Clef {
                name: "gClef",
                clef: ClefType::G,
                small: false,
            },
            u16::MAX,
        );
        let note = Atom::at_segment(10000, AtomKind::Chord, 0);
        let mut atoms = alloc::vec![alloc::vec![measure(0, alloc::vec![clef, note], 4)]];
        atoms[0][0].start_bar = BarCode(4);
        let visible = alloc::vec![0];
        let system = SystemPlan {
            first: 0,
            count: 1,
            first_system: true,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 0,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: alloc::vec![0],
            visible_staves: alloc::vec![0],
        };
        let grids = alloc::vec![SharedMeasure {
            bases: alloc::vec![10000],
            xs: alloc::vec![10000, 11000],
            bar: 184,
            lead: 0,
        }];
        let xs = alloc::vec![0];
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        let start = first_note_rest_segment_x(&c, &spec(), true);
        let atom = &atoms[0][0];
        let placed: Vec<(i32, &Atom)> = atom.events.iter().map(|event| (event.x, event)).collect();
        let header = crate::layout::measure_header_end(atom, &placed, 0, 0);
        let expected = header - THICK_BARLINE_WIDTH / 2
            + crate::barline_width::width(BarCode(4))
            + spec().line_end_to_barline_distance;
        assert_eq!(start, expected);
    }

    #[test]
    fn the_open_end_stops_before_the_last_bar_line() {
        let grid = SharedMeasure {
            bases: alloc::vec![100],
            xs: alloc::vec![100, 900],
            bar: 184,
            lead: 0,
        };
        let (atoms, visible, system, grids, xs) = one_measure(&[], grid, 50);
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        assert_eq!(
            ending_x_for_open_ended_lines(&c, &spec()),
            50 + 900 + 184 - 184 - SP / 4
        );
    }

    #[test]
    fn the_open_end_stops_before_the_bar_line_even_with_a_courtesy_trailer() {
        let grid = SharedMeasure {
            bases: alloc::vec![100],
            xs: alloc::vec![100, 900],
            bar: 184 + 1500,
            lead: 0,
        };
        // The system starts at a measure whose global index is not 0: the
        // atoms are indexed by global measure while grids/measure_xs are
        // local to the system.
        let mut last = measure(0, Vec::new(), 1);
        last.trailer = Some(crate::courtesy::Trailer {
            width: 1500,
            ..Default::default()
        });
        let atoms = alloc::vec![alloc::vec![measure(0, Vec::new(), 1), last]];
        let visible = alloc::vec![0];
        let system = SystemPlan {
            first: 1,
            count: 1,
            first_system: false,
            scale: 1024,
            min_scale: 1024,
            justify_to: None,
            y: 0,
            page: 0,
            height: 0,
            min_bottom: 0,
            min_top: 0,
            page_break: false,
            staff_offsets: alloc::vec![0],
            visible_staves: alloc::vec![0],
        };
        let grids = alloc::vec![grid];
        let xs = alloc::vec![50];
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        // `grid.end()` includes the trailer; the bar line is drawn before it
        // (`layout.rs:2483-2484`), so only the bar line's left edge counts.
        assert_eq!(
            ending_x_for_open_ended_lines(&c, &spec()),
            50 + 900 - SP / 4
        );
    }

    #[test]
    fn a_small_header_clef_uses_the_courtesy_magnitude() {
        let clef = Atom::at_segment(
            512,
            AtomKind::Clef {
                name: "gClef",
                clef: ClefType::G,
                small: true,
            },
            u16::MAX,
        );
        let note = Atom::at_segment(6000, AtomKind::Chord, 0);
        let grid = SharedMeasure {
            bases: alloc::vec![6000],
            xs: alloc::vec![6000, 7000],
            bar: 184,
            lead: 0,
        };
        let (atoms, visible, system, grids, xs) = one_measure(&[clef, note], grid, 0);
        let c = ctx(&atoms, &visible, &system, &grids, &xs);
        assert_eq!(
            first_note_rest_segment_x(&c, &spec(), true),
            512 + glyph_width("gClef") * crate::courtesy::clef_mag(true) / 1024
                + spec().header_to_line_start_distance
        );
    }
}
