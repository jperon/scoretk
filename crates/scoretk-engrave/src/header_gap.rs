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

use scoretk_core::model::StyleSettings;

use crate::atoms::Atom;
use crate::header_layout::HeaderStyle;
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
    pub spatium_mm: f64,
    pub strokes: Strokes,
}

impl ShapeStyle {
    pub(crate) fn from_style(style: &StyleSettings) -> Self {
        Self {
            bracket_padding: (style.bracketed_accidental_padding_sp * SP as f64) as i32,
            dot_note_distance: (style.dot_note_distance_sp * SP as f64) as i32,
            dot_dot_distance: (style.dot_dot_distance_sp * SP as f64) as i32,
            spatium_mm: style.spatium_mm,
            strokes: Strokes::from_style(style),
        }
    }

    pub(crate) fn from_page(spec: &PageSpec) -> Self {
        Self {
            bracket_padding: spec.bracketed_accidental_padding,
            dot_note_distance: spec.dot_note_distance,
            dot_dot_distance: spec.dot_dot_distance,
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
    let parts = crate::clef_spacing::following_left_parts(events, origin, bracket_padding, strokes);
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
        if let Some(extent) = crate::arpeggios::extent(event, bracket_padding, strokes) {
            min_left = min_left.max(extent - (event.x - origin));
        }
        let params = crate::chord_lines::Params {
            up: event.chord.as_ref().is_some_and(|chord| chord.stem_up),
            bracket_padding,
            dot_note_distance,
            dot_dot_distance,
            spatium_mm: shape_style.spatium_mm,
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
