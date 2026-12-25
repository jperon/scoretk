// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rw/compat/compatutils.cpp` et
// `engraving/dom/expression.cpp` de MuseScore Studio, Copyright (C)
// MuseScore Limited and others, modifié (réécrit en Rust) en 2026.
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

//! Compatibility conversion of old expressions.
//!
//! Before MuseScore 4.10 an expression was stored as a `StaffText` whose
//! `<style>` is `Expression`; `CompatUtils::replaceOldWithNewExpressions`
//! (`rw/compat/compatutils.cpp:370-412`) turns each one into an `Expression`
//! for files whose `mscVersion()` is below 410
//! (`rw/compat/compatutils.cpp:166-168`). The old annotation is removed and
//! the new one is appended at the end of the segment's annotations, so the
//! readers defer converted expressions until the whole score is read.

use scoretk_core::model::{
    Annotation, Score, SegmentAnnotation, SegmentType, Tick, Track, UserOffset,
};

/// One old expression waiting to be appended to its segment.
pub(crate) struct PendingExpression {
    /// Index of the measure in `Score::measures`.
    pub(crate) measure: usize,
    /// Absolute tick of the chord/rest segment that carries it.
    pub(crate) tick: Tick,
    /// Track of the old `StaffText`.
    pub(crate) track: Track,
    /// User offset of the old `StaffText` (`<offset>`), kept by
    /// `mapPropertiesFromOldExpressions` (`dom/expression.cpp:158-163`).
    pub(crate) offset: Option<UserOffset>,
    /// Converted `Annotation::Expression`.
    pub(crate) annotation: Annotation,
}

/// True when a text style name is `TextStyleType::EXPRESSION`
/// (`Expression` in 3.x, `expression` in 4.0 files).
pub(crate) fn is_expression_style(style: &str) -> bool {
    style.trim().eq_ignore_ascii_case("expression")
}

/// Applies `replaceOldWithNewExpressions` (`rw/compat/compatutils.cpp:370-412`)
/// and `Expression::mapPropertiesFromOldExpressions` (`dom/expression.cpp:
/// 148-170`): each converted expression is appended at the end of the
/// segment's annotations (the C++ calls `parentSegment->add(newExpression)`
/// at `:408` before `removeAnnotation(oldExpression)` at `:409`), and an
/// explicit offset disables snapping to dynamics
/// (`setSnapToDynamics(false)`, `dom/expression.cpp:160`).
pub(crate) fn flush(score: &mut Score, pending: Vec<PendingExpression>) {
    for mut item in pending {
        if item.offset.is_some() {
            if let Annotation::Expression(text) = &mut item.annotation {
                text.snap_to_dynamics = false;
            }
        }
        let Some(measure) = score.measures.get_mut(item.measure) else {
            continue;
        };
        let Some(segment) = measure
            .segments
            .iter_mut()
            .find(|segment| segment.kind == SegmentType::ChordRest && segment.tick == item.tick)
        else {
            continue;
        };
        let mut entry = SegmentAnnotation::new(item.track, item.annotation);
        entry.offset = item.offset;
        segment.annotations.push(entry);
    }
}
