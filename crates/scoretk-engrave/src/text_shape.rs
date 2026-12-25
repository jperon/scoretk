// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Portage de `engraving/rendering/score/textlayout.cpp:300-373`
// (`TextLayout::layoutTextBlock`) et de
// `engraving/rendering/score/autoplace.cpp:75,101-119` de MuseScore Studio
// 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others, modifié
// (réécrit en Rust) en 2026.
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

//! Boxes of the shape measured by autoplace.
//!
//! `TextLayout::layoutTextBlock` (`textlayout.cpp:300-373`) adds one
//! `tightBoundingRect(f.text)` per `TextFragment` — a run of characters with
//! the same format — to the text block shape; the rest of the engraving keeps
//! the ordinary item box. `computeTextHighResShape`
//! (`textlayout.cpp:139-172`), one box per character, is reserved for lyrics
//! (`lyricslayout.cpp:665,716,732`) and masking, so `ItemKind::Lyrics` keeps
//! its per-character boxes here.

use alloc::vec::Vec;

use crate::display::{DisplayItem, DisplayList, Geometry, ItemKind};

/// One box of the shape, with the kind of its source item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub kind: ItemKind,
    pub bbox: (i32, i32, i32, i32),
}

fn union(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Shape frames of `items`, keeping only the items accepted by `keep`.
///
/// A `Geometry::Text` item other than `ItemKind::Lyrics` joins the open
/// frame of the same kind unless it is marked `text_fragment_start`; that
/// flag is set by every text emitter on the first glyph of each run, so two
/// separate texts drawn one after the other on the same baseline cannot be
/// merged. Any other item breaks the open frame and contributes its own
/// ordinary box.
pub(crate) fn frames_where(
    items: &[DisplayItem],
    list: &DisplayList,
    mut keep: impl FnMut(&DisplayItem) -> bool,
) -> Vec<Frame> {
    let mut frames = Vec::new();
    let mut open: Option<Frame> = None;
    for item in items {
        if !keep(item) {
            if let Some(frame) = open.take() {
                frames.push(frame);
            }
            continue;
        }
        let merged_text =
            matches!(item.geometry, Geometry::Text { .. }) && item.kind != ItemKind::Lyrics;
        if merged_text {
            let Some(bbox) = item.bbox(list) else {
                continue;
            };
            if let Some(frame) = open.as_mut() {
                if !item.text_fragment_start && frame.kind == item.kind {
                    frame.bbox = union(frame.bbox, bbox);
                    continue;
                }
                frames.push(*frame);
            }
            open = Some(Frame {
                kind: item.kind,
                bbox,
            });
        } else {
            if let Some(frame) = open.take() {
                frames.push(frame);
            }
            if let Some(bbox) = item.bbox(list) {
                frames.push(Frame {
                    kind: item.kind,
                    bbox,
                });
            }
        }
    }
    if let Some(frame) = open {
        frames.push(frame);
    }
    frames
}

/// Shape boxes of every item of `items`.
pub fn boxes(items: &[DisplayItem], list: &DisplayList) -> Vec<(i32, i32, i32, i32)> {
    frames_where(items, list, |_| true)
        .into_iter()
        .map(|frame| frame.bbox)
        .collect()
}
