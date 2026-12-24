// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/dom/engravingitem.cpp:273`,
// `engraving/dom/segment.cpp:1360-1398` (`Segment::allElementsInvisible`)
// de MuseScore Studio,
// Copyright (C) MuseScore Limited and others, modifié (réécrit en Rust)
// en 2026.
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

//! Elements carrying `<visible>0</visible>`: not printed
//! (`engravingitem.cpp:273`, printing or `showInvisible` off).

use scoretk_core::model::{Annotation, Score, Segment, SegmentItem};

/// A hidden point d'orgue. `Annotation::visible` answers `true` for it because
/// the exporters rely on that, so the engraver asks `Fermata::visible` itself.
pub(crate) fn hidden_fermata(annotation: &Annotation) -> bool {
    matches!(annotation, Annotation::Fermata(fermata) if !fermata.visible)
}

/// Whether a key or time signature segment takes no room: none of its
/// signatures on a shown staff is visible.
///
/// // Port of `Segment::allElementsInvisible` (`dom/segment.cpp:1360-1398`);
/// `HorizontalSpacing::ignoreSegmentForSpacing`
/// (`horizontalspacing.cpp:330`) then skips the segment. Courtesy signatures
/// are new elements which do not copy the flag (`measurelayout.cpp:1811-2040`),
/// so they stay drawn.
pub(crate) fn hidden_signature_segment(score: &Score, segment: &Segment) -> bool {
    let mut signatures = segment
        .iter_elements()
        .filter(|(track, _)| {
            score
                .staves
                .get(track.staff().index())
                .is_none_or(|staff| staff.visible)
        })
        .filter_map(|(_, item)| match item {
            SegmentItem::KeySig(key) => Some(key.visible),
            SegmentItem::TimeSig(time) => Some(time.visible),
            _ => None,
        })
        .peekable();
    signatures.peek().is_some() && signatures.all(|visible| !visible)
}
