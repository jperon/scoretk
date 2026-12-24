// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `engraving/rendering/score/horizontalspacing.cpp:1320-1417`
// (`HorizontalSpacing::minHorizontalDistance(const Segment*, const Segment*,
// double)`, `needsHeaderSpacingExceptions`) and
// `rendering/score/measurelayout.cpp:1102-1117` of MuseScore Studio 4.7.4
// (tag v4.7.4), Copyright (C) MuseScore Limited and others, modified
// (rewritten in Rust) in 2026.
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

//! Left edge of a start-repeat bar line following a system header.
//!
//! MuseScore builds the start-repeat bar line as a segment of its own
//! (`measurelayout.cpp:1102-1117`): the header segments come first, then
//! `StartRepeatBarLine`, then the first chord/rest. `HorizontalSpacing`
//! places it with `minHorizontalDistance(header, startRepeat)`
//! (`horizontalspacing.cpp:1320-1371`) when `needsHeaderSpacingExceptions`
//! holds (`:1404-1417`): the header segment is at tick 0, the measure opens
//! the system (or follows an HBox) and the next segment is the start repeat.
//! The reservation of the first note and the drawing of the bar line must use
//! this one function so they cannot diverge.

use alloc::vec::Vec;

use scoretk_core::model::StyleSettings;

use crate::atoms::{Atom, AtomKind, MeasureAtom};
use crate::layout::PageSpec;
use crate::style::{KEYSIG_ACCIDENTAL_DISTANCE, SP};

/// Style values used by `HorizontalSpacing::minHorizontalDistance` for a
/// start-repeat bar line after a system header, in 1/1024 staff spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StartRepeatStyle {
    /// `Sid::systemHeaderDistance` (`styledef.cpp:185`, 2.5 sp).
    pub system_header_distance: i32,
    /// `Sid::systemHeaderTimeSigDistance` (`styledef.cpp:186`, 2 sp).
    pub system_header_time_sig_distance: i32,
    /// `Sid::endBarWidth` (`styledef.cpp:147`, 0.55 sp).
    pub end_bar_width: i32,
    /// `Sid::endBarDistance` (`styledef.cpp:149`, 0.37 sp).
    pub end_bar_distance: i32,
}

impl StartRepeatStyle {
    fn fixed(value: f64) -> i32 {
        (value * SP as f64).round() as i32
    }

    /// Reads the four style values from a score's [`StyleSettings`].
    pub(crate) fn from_style(style: &StyleSettings) -> Self {
        Self {
            system_header_distance: Self::fixed(style.system_header_distance_sp),
            system_header_time_sig_distance: Self::fixed(style.system_header_time_sig_distance_sp),
            end_bar_width: Self::fixed(style.end_bar_width_sp),
            end_bar_distance: Self::fixed(style.end_bar_distance_sp),
        }
    }

    /// Reads the same values from a [`PageSpec`].
    pub(crate) fn from_page(spec: &PageSpec) -> Self {
        Self {
            system_header_distance: spec.system_header_distance,
            system_header_time_sig_distance: spec.system_header_time_sig_distance,
            end_bar_width: spec.end_bar_width,
            end_bar_distance: spec.end_bar_distance,
        }
    }
}

fn is_chord_rest(kind: &AtomKind) -> bool {
    matches!(
        kind,
        AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
    )
}

/// Ink width of one header atom, matching `Segment::minRight` for the
/// segments `needsHeaderSpacingExceptions` accepts.
pub(crate) fn event_width(kind: &AtomKind) -> i32 {
    match kind {
        AtomKind::Clef { name, small, .. } => {
            let width = crate::atoms::glyph_width(name);
            width * crate::courtesy::clef_mag(*small) / 1024
        }
        AtomKind::KeySig {
            fifths, naturals, ..
        } => {
            let width = crate::key_naturals::key_width(*fifths, *naturals);
            if width > 0 {
                width + KEYSIG_ACCIDENTAL_DISTANCE
            } else {
                0
            }
        }
        AtomKind::TimeSig {
            numerator,
            denominator,
            time_type,
        } => crate::timesig::symbol_width(*time_type).unwrap_or_else(|| {
            crate::layout::time_sig_rect(u32::from(*numerator))
                .0
                .max(crate::layout::time_sig_rect(u32::from(*denominator)).0)
        }),
        _ => 0,
    }
}

/// Right edge of the header events before the first chord/rest of an atom,
/// and whether the last header segment is a time signature. The x values are
/// in the atom's own coordinate space (measure-relative before layout).
pub(crate) fn header_end_of_events(events: &[Atom]) -> (i32, bool) {
    let mut end = 0;
    let mut time_sig = false;
    for event in events {
        if is_chord_rest(&event.kind) {
            break;
        }
        if matches!(event.kind, AtomKind::TimeSig { .. }) {
            time_sig = true;
        }
        end = end.max(event.x + event_width(&event.kind));
    }
    (end, time_sig)
}

/// Same, from a completed [`MeasureAtom`].
pub(crate) fn header_end(atom: &MeasureAtom) -> (i32, bool) {
    header_end_of_events(&atom.events)
}

/// Left edge of a start-repeat bar line whose preceding header segment ends at
/// `header_right` and is a time signature iff `header_is_time_sig`.
///
/// // Port of `HorizontalSpacing::minHorizontalDistance(Segment*, Segment*)`
/// (`horizontalspacing.cpp:1320-1371`) under `needsHeaderSpacingExceptions`
/// (`:1404-1417`), for `ns` = `StartRepeatBarLine` and `f` = one of its
/// `HEADER_SEGMENT_TYPES`:
/// - `w = max(w, f->minRight() + dist)` with `systemHeaderTimeSigDistance`
///   for a time signature and `systemHeaderDistance` otherwise
///   (`:1348-1354`). The shape-distance term (`:1330`, padding from
///   `paddingtable.cpp:145,156`) is smaller than these distances for every
///   header element (`keyBarlineDistance` 1 sp, `clefBarlineDistance` and
///   `timesigBarlineDistance` 0.5 sp, `styledef.cpp:184,190-191`).
/// - `w -= endBarWidth + endBarDistance`: the thin bar line of `|:` aligns
///   with the header (`:1355-1358`).
/// - `diff = w - f->minRight() - ns->minLeft()`; below `1.5 * spatium`
///   (`absoluteMinHeaderDist`, `:1346`), raise `w` to that minimum
///   (`:1359-1362`). The start-repeat bar line's shape starts at its segment
///   x (`tlayout.cpp:1070-1101`, `updateBarlineShape`), so `ns->minLeft()` is
///   zero.
///
/// The returned left edge is the segment x, which is also the left edge of
/// the thick stroke (`tdraw.cpp:797-808`).
pub(crate) fn start_repeat_x(
    header_right: i32,
    header_is_time_sig: bool,
    style: StartRepeatStyle,
) -> i32 {
    let header_distance = if header_is_time_sig {
        style.system_header_time_sig_distance
    } else {
        style.system_header_distance
    };
    let mut w = header_distance - (style.end_bar_width + style.end_bar_distance);
    let minimum = 3 * SP / 2;
    if w < minimum {
        w = minimum;
    }
    header_right + w
}

fn shift_first_content(atom: &mut MeasureAtom, delta: i32) {
    let Some(first) = atom
        .events
        .iter()
        .position(|event| is_chord_rest(&event.kind))
    else {
        return;
    };
    let first_segment = atom.events[first].segment;
    for event in &mut atom.events[first..] {
        event.x += delta;
    }
    for direction in &mut atom.directions {
        direction.x += delta;
    }
    let start = usize::from(first_segment);
    for base in atom.segment_bases.iter_mut().skip(start) {
        *base += delta;
    }
    atom.width += delta;
}

/// Makes every staff of a measure that opens a system with a generated header
/// agree on the start-repeat bar position and on the first note after it.
///
/// `atoms` are the augmented atoms after `with_system_header` and header
/// alignment; `atoms[..][measure].header_width` is the common generated header
/// width. The original source measure already reserved the bar's own width
/// after its origin; adding `bar_left - header_width` moves that content to
/// the header-derived left edge while keeping header events before the bar.
///
/// // Port of `horizontalspacing.cpp:1348-1362` through
/// `needsHeaderSpacingExceptions` (`:1404-1417`): the first chord/rest is
/// placed after the start-repeat segment and its width plus
/// `barNoteDistance` (`paddingtable.cpp:127,131`).
pub(crate) fn adjust_system_opening(
    atoms: &mut [Vec<MeasureAtom>],
    measure: usize,
    style: StartRepeatStyle,
) {
    let has_repeat = atoms
        .iter()
        .any(|all| all.get(measure).is_some_and(|atom| atom.start_bar.0 == 4));
    if !has_repeat {
        return;
    }
    let mut common_header = 0;
    let mut header_right = 0;
    let mut time_sig = false;
    for all in atoms.iter() {
        let Some(atom) = all.get(measure) else {
            continue;
        };
        common_header = common_header.max(atom.header_width);
        let (end, is_time) = header_end(atom);
        header_right = header_right.max(end);
        time_sig |= is_time;
    }
    let bar_left = start_repeat_x(header_right, time_sig, style);
    let delta = bar_left - common_header;
    if delta == 0 {
        return;
    }
    for all in atoms.iter_mut() {
        if let Some(atom) = all.get_mut(measure) {
            shift_first_content(atom, delta);
        }
    }
}

/// Width a measure adds when it opens a system with a generated header, when
/// that measure carries a start repeat: the header is generated after the
/// source atoms were measured, and the start-repeat bar line sits after the
/// widest header of every staff.
///
/// // Port of `horizontalspacing.cpp:1348-1362` with
/// `measurelayout.cpp:1102-1117` (`StartRepeatBarLine` segment).
pub(crate) fn opening_width(
    all: &[Vec<MeasureAtom>],
    measure: usize,
    style: StartRepeatStyle,
) -> Option<i32> {
    if !all
        .iter()
        .any(|atoms| atoms.get(measure).is_some_and(|atom| atom.start_bar.0 == 4))
    {
        return None;
    }
    let start_key = all
        .iter()
        .find_map(|atoms| atoms.get(measure).and_then(|atom| atom.start_key))
        .map(|key| key.segment);
    let mut augmented: Vec<MeasureAtom> = Vec::new();
    for atoms in all {
        let Some(source) = atoms.get(measure) else {
            continue;
        };
        let mut source = source.clone();
        if let Some(segment) = start_key {
            crate::system_header::drop_start_key(&mut source, segment);
        }
        augmented.push(source.with_system_header());
    }
    let common = augmented
        .iter()
        .map(|atom| atom.header_width)
        .max()
        .unwrap_or(0);
    for atom in &mut augmented {
        let delta = common - atom.header_width;
        if delta == 0 {
            continue;
        }
        atom.header_width = common;
        atom.width += delta;
        for base in &mut atom.segment_bases {
            *base += delta;
        }
        for event in &mut atom.events {
            if event.segment != u16::MAX {
                event.x += delta;
            }
        }
    }
    let mut header_right = 0;
    let mut time_sig = false;
    for atom in &augmented {
        let (end, is_time) = header_end(atom);
        header_right = header_right.max(end);
        time_sig |= is_time;
    }
    Some(start_repeat_x(header_right, time_sig, style))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_distances_follow_the_style_and_the_floor() {
        let style = StartRepeatStyle::from_style(&StyleSettings::for_version(4));
        assert_eq!(style.system_header_distance, 5 * SP / 2);
        assert_eq!(style.system_header_time_sig_distance, 2 * SP);
        assert_eq!(style.end_bar_width + style.end_bar_distance, 942);
        // A time signature uses systemHeaderTimeSigDistance, minus the
        // repeat's thick stroke and gap (2 - 0.92 = 1.08 sp), raised to the
        // 1.5 sp absolute minimum (`horizontalspacing.cpp:1346-1362`).
        assert_eq!(start_repeat_x(10_000, true, style), 10_000 + 3 * SP / 2);
        // Any other header uses systemHeaderDistance (2.5 - 0.92 = 1.58 sp).
        assert_eq!(start_repeat_x(10_000, false, style), 10_000 + 1_618);
    }

    #[test]
    fn legacy_end_bar_values_change_the_gap() {
        let style = StartRepeatStyle::from_style(&StyleSettings::for_msc_version(302));
        assert_eq!(style.end_bar_width, 563);
        assert_eq!(style.end_bar_distance, 717); // 0.7 sp
                                                 // 2.5 - (0.55 + 0.7) = 1.25 sp, below the 1.5 sp floor.
        assert_eq!(start_repeat_x(0, false, style), 3 * SP / 2);
    }
}
