// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/horizontalspacing.cpp:1294-1362,
// 1404-1417`, `engraving/dom/segment.cpp:2771-2782` et
// `engraving/infrastructure/shape.cpp:308-318` de MuseScore Studio 4.7.4 (tag
// v4.7.4), Copyright (C) MuseScore Limited and others, modifié (réécrit en
// Rust) en 2026.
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

//! Distance from a system header to the origin of the following segment.
//!
//! `HorizontalSpacing::minHorizontalDistance(Segment*, Segment*)`
//! (`horizontalspacing.cpp:1294-1362`) spaces the last header segment against
//! the first chord/rest or start-repeat bar line. Under
//! `needsHeaderSpacingExceptions` (`:1404-1417`) it raises the distance to
//! `systemHeaderDistance` (`systemHeaderTimeSigDistance` after a time
//! signature), then floors it at `ns->minLeft() + 1.5 sp`. `Segment::minLeft`
//! (`dom/segment.cpp:2771-2782`) is the largest leftward reach of the
//! following segment's shape over all staves: accidentals and their
//! parentheses, shifted or centred heads, ledger lines, arpeggios, chord
//! lines, grace notes and stems.

use alloc::vec::Vec;

use scoretk_core::model::StyleSettings;

use crate::atoms::{Atom, AtomKind, MeasureAtom};
use crate::header_layout::{self, HeaderStyle};
use crate::layout::PageSpec;
use crate::parenthesis::ShapeKind;
use crate::strokes::Strokes;
use crate::style::SP;

/// Shape parameters the spacing pass needs, shared by the score style and the
/// page specification (`crate::header_layout::HeaderStyle` only carries the
/// header distances).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapeStyle {
    pub bracket_padding: i32,
    pub dot_note_distance: i32,
    pub dot_dot_distance: i32,
    pub arpeggio_note_distance: i32,
    pub spatium_mm: f64,
    pub strokes: Strokes,
}

impl ShapeStyle {
    pub(crate) fn from_style(style: &StyleSettings) -> Self {
        Self {
            bracket_padding: (style.bracketed_accidental_padding_sp * SP as f64) as i32,
            dot_note_distance: (style.dot_note_distance_sp * SP as f64) as i32,
            dot_dot_distance: (style.dot_dot_distance_sp * SP as f64) as i32,
            arpeggio_note_distance: (style.arpeggio_note_distance_sp * SP as f64).round() as i32,
            spatium_mm: style.spatium_mm,
            strokes: Strokes::from_style(style),
        }
    }

    pub(crate) fn from_page(spec: &PageSpec) -> Self {
        Self {
            bracket_padding: spec.bracketed_accidental_padding,
            dot_note_distance: spec.dot_note_distance,
            dot_dot_distance: spec.dot_dot_distance,
            arpeggio_note_distance: spec.arpeggio_note_distance,
            spatium_mm: spec.spatium_mm,
            strokes: spec.strokes,
        }
    }
}

/// Left extent of the following segment's shape relative to its origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SegmentLeft {
    /// `Segment::minLeft()` (`dom/segment.cpp:2771-2782`): how far the
    /// shape reaches left of the segment origin, positive leftwards (a shape
    /// that starts at the origin gives zero).
    pub min_left: i32,
    /// Whether an accidental (or its parenthesis) is part of that reach;
    /// selects the `TIMESIG`/`KEYSIG`/`CLEF` → `ACCIDENTAL` padding.
    pub has_accidental: bool,
}

/// Left extent of the first segment's shape, relative to the segment origin,
/// from the shapes the spacing pass already computes.
pub(crate) fn segment_left(events: &[Atom], origin: i32, shape_style: &ShapeStyle) -> SegmentLeft {
    let strokes = shape_style.strokes;
    let bracket_padding = shape_style.bracket_padding;
    let parts = crate::right_aligned::following_left_parts(
        events,
        origin,
        bracket_padding,
        shape_style.arpeggio_note_distance,
        strokes,
    );
    let mut min_left = 0i32;
    let mut has_accidental = false;
    for part in &parts {
        min_left = min_left.max(-part.left);
        if part.kind == ShapeKind::Accidental {
            has_accidental = true;
        }
    }
    let dot_note_distance = shape_style.dot_note_distance;
    let dot_dot_distance = shape_style.dot_dot_distance;
    for event in events {
        if let Some(extent) = crate::arpeggios::extent(
            event,
            bracket_padding,
            shape_style.arpeggio_note_distance,
            strokes,
        ) {
            min_left = min_left.max(extent - (event.x - origin));
        }
        let params = crate::chord_lines::Params {
            up: event.chord.as_ref().is_some_and(|chord| chord.stem_up),
            bracket_padding,
            dot_note_distance,
            dot_dot_distance,
            spatium_mm: shape_style.spatium_mm,
            arpeggio_note_distance: shape_style.arpeggio_note_distance,
            strokes,
        };
        if let Some(rect) = crate::chord_lines::left_rect(event, event.x - origin, &params) {
            min_left = min_left.max(-rect.left);
        }
    }
    SegmentLeft {
        min_left,
        has_accidental,
    }
}

/// `HorizontalSpacing::minHorizontalDistance` for a system header followed by
/// `ns` (`horizontalspacing.cpp:1346-1362`): gap from the header's right ink
/// edge to the following segment's origin.
pub(crate) fn header_to_origin_gap(
    previous_is_time: bool,
    previous_is_key: bool,
    left: &SegmentLeft,
    style: &HeaderStyle,
) -> i32 {
    let mut gap = crate::header_layout::header_exception_gap(previous_is_time, style);
    if left.min_left > 0 {
        let padding = if left.has_accidental {
            if previous_is_time {
                4 * SP / 5 // TIMESIG → ACCIDENTAL (`paddingtable.cpp:153`)
            } else if previous_is_key {
                8 * SP / 5 // KEYSIG → ACCIDENTAL (`paddingtable.cpp:146`)
            } else {
                3 * SP / 5 // CLEF → ACCIDENTAL (`paddingtable.cpp:118`)
            }
        } else if previous_is_time {
            27 * SP / 20 // TIMESIG → NOTE/REST (`paddingtable.cpp:150`)
        } else if previous_is_key {
            7 * SP / 4 // KEYSIG → NOTE/REST (`paddingtable.cpp:144`)
        } else {
            style.clef_key_right_margin // CLEF → NOTE/REST (`paddingtable.cpp:116`)
        };
        gap = gap.max(left.min_left + padding);
    }
    // `diff = w - f->minRight() - ns->minLeft()`; below 1.5 sp the distance
    // is raised so that `w - f->minRight() >= minLeft + 1.5 sp`
    // (`horizontalspacing.cpp:1356-1362`).
    gap.max(left.min_left + 3 * SP / 2)
}

/// Generated clef/key header geometry of one staff at a system start.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeaderGeometry {
    /// x of the generated clef segment (`clefLeftMargin`, plus the initial bar
    /// width when one is drawn; `horizontalspacing.cpp:1199-1207`).
    pub clef_x: i32,
    /// x of the generated key signature, when one is written.
    pub key_x: Option<i32>,
    /// Key signature width (`Sid::clefKeyDistance` + signs), zero without key.
    pub key_width: i32,
    /// Right ink edge of the generated header on this staff: last key sign or
    /// clef (`Segment::minRight`, `dom/segment.cpp:2761-2769`).
    pub header_right: i32,
    /// Whether this staff writes a generated key signature.
    pub has_key: bool,
    /// Source time signature x at the measure start, when the measure keeps
    /// one after the generated clef/key.
    pub source_time_x: Option<i32>,
    /// Right ink edge of that source time signature.
    pub source_time_right: i32,
    /// First source chord/rest segment, when the measure has one.
    pub first_segment: Option<u16>,
    /// Origin x of the first source chord/rest segment.
    pub source_origin: i32,
    /// Left extent of the first chord/rest shape.
    pub left: SegmentLeft,
}

/// Header geometry and the shift its source events receive.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PreparedHeader {
    pub geometry: HeaderGeometry,
    pub shift: i32,
    /// Extra shift of the source chord/rest segments when the measure keeps a
    /// source time signature: the system-header gap after that time signature
    /// differs from the source measure's ordinary spacing.
    pub chord_extra: i32,
}

/// Geometry of one staff's generated system header (`measurelayout.cpp:
/// 2530-2660`), before the header gap and the cross-staff maximum.
pub(crate) fn header_geometry(
    atom: &MeasureAtom,
    style: &HeaderStyle,
    shape_style: &ShapeStyle,
    begin_bar: bool,
) -> HeaderGeometry {
    let clef_x = style.clef_left_margin + if begin_bar { style.bar_width } else { 0 };
    let clef_right = clef_x + header_layout::glyph_width(atom.clef_name);
    let has_key = (atom.key_fifths != 0 || atom.header_naturals.is_some())
        && !atom.start_key.is_some_and(|key| key.hidden);
    let key_x = clef_right + style.clef_key_distance;
    let key_width = if has_key {
        style.key_width(
            atom.key_fifths,
            atom.header_naturals.unwrap_or(atom.key_fifths),
            atom.header_naturals_plan,
            atom.clef,
        )
    } else {
        0
    };
    let header_right = if has_key {
        key_x + key_width
    } else {
        clef_right
    };
    // A source time signature at the measure start stays after the generated
    // clef/key (`addHeaderKeySig` keeps the tick-0 TimeSig).
    let mut source_time_x = None;
    let mut source_time_right = 0;
    for event in &atom.events {
        if matches!(
            event.kind,
            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
        ) {
            break;
        }
        if matches!(event.kind, AtomKind::TimeSig { .. }) && event.segment != u16::MAX {
            source_time_x = Some(event.x);
            source_time_right = event.x + header_layout::element_width(event, style);
        }
    }
    let first_chord = atom.events.iter().find(|event| {
        matches!(
            event.kind,
            AtomKind::Chord | AtomKind::Rest { .. } | AtomKind::MeasureRepeat
        )
    });
    let mut first_segment = None;
    let (left, source_origin) = first_chord.map_or(
        (
            SegmentLeft {
                min_left: 0,
                has_accidental: false,
            },
            0,
        ),
        |first_chord| {
            let segment = first_chord.segment;
            first_segment = Some(segment);
            let origin = atom
                .segment_bases
                .get(usize::from(segment))
                .copied()
                .unwrap_or(first_chord.x);
            let events: Vec<Atom> = atom
                .events
                .iter()
                .filter(|event| event.segment == segment)
                .cloned()
                .collect();
            (segment_left(&events, origin, shape_style), origin)
        },
    );
    HeaderGeometry {
        clef_x,
        key_x: has_key.then_some(key_x),
        key_width,
        header_right,
        has_key,
        source_time_x,
        source_time_right,
        first_segment,
        source_origin,
        left,
    }
}

/// Shared generated header for all staves of a measure: the widest header
/// (`f->minRight()` over the staves) and the largest `ns->minLeft()` are
/// combined before placing the segment (`horizontalspacing.cpp:1330-1362`,
/// `dom/segment.cpp:2771-2782`).
pub(crate) fn prepare_system_headers(
    sources: &[&MeasureAtom],
    style: &HeaderStyle,
    shape_style: &ShapeStyle,
    begin_bar: bool,
) -> Vec<PreparedHeader> {
    let mut geoms: Vec<HeaderGeometry> = sources
        .iter()
        .map(|atom| header_geometry(atom, style, shape_style, begin_bar))
        .collect();
    let shared_key_x = geoms.iter().filter_map(|geometry| geometry.key_x).max();
    let shared_key_width = geoms
        .iter()
        .filter(|geometry| geometry.has_key)
        .map(|geometry| geometry.key_width)
        .max()
        .unwrap_or(0);
    let any_key = shared_key_x.is_some();
    let shared_header_right = if any_key {
        shared_key_x.unwrap_or(0) + shared_key_width
    } else {
        geoms
            .iter()
            .map(|geometry| geometry.header_right)
            .max()
            .unwrap_or(0)
    };
    let mut left = SegmentLeft {
        min_left: 0,
        has_accidental: false,
    };
    for geometry in &geoms {
        if geometry.left.min_left > left.min_left {
            left = geometry.left;
        } else if geometry.left.min_left == left.min_left && geometry.left.has_accidental {
            left.has_accidental = true;
        }
    }
    let has_source_time = geoms
        .iter()
        .any(|geometry| geometry.source_time_x.is_some());
    let shift = if has_source_time {
        let gap = if any_key {
            style.key_timesig_distance
        } else {
            style.clef_timesig_distance
        };
        let source_x = geoms
            .iter()
            .filter_map(|geometry| geometry.source_time_x)
            .max()
            .unwrap_or(0);
        shared_header_right + gap - source_x
    } else {
        let source_origin = geoms
            .iter()
            .map(|geometry| geometry.source_origin)
            .max()
            .unwrap_or(0);
        shared_header_right + header_to_origin_gap(false, any_key, &left, style) - source_origin
    };
    // A source time signature at the measure start is the last header segment
    // before the chord/rest: the gap after it follows
    // `needsHeaderSpacingExceptions` (`horizontalspacing.cpp:1346-1362,
    // 1404-1417`) just like the first system's source header.
    let time_chord_gap = header_to_origin_gap(true, false, &left, style);
    for geometry in &mut geoms {
        if geometry.has_key {
            geometry.key_x = shared_key_x;
        }
    }
    geoms
        .into_iter()
        .map(|geometry| {
            let chord_extra = if has_source_time && geometry.first_segment.is_some() {
                geometry.source_time_right + time_chord_gap - geometry.source_origin
            } else {
                0
            };
            PreparedHeader {
                geometry,
                shift,
                chord_extra,
            }
        })
        .collect()
}
