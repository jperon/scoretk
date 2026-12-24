// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Port of `src/engraving/rendering/score/horizontalspacing.cpp` of MuseScore
// Studio 4.7.4 (tag v4.7.4), Copyright (C) MuseScore Limited and others,
// modified (rewritten in Rust) in 2026.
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

//! Justified systems end at one x (`HorizontalSpacing::justifySystem`,
//! `horizontalspacing.cpp:185-212`).

use scoretk_engrave::{Engraver, ItemKind, PageSpec};
use scoretk_musescore_import::{read::read_score, MsczContainer};

#[test]
fn every_justified_system_ends_at_the_same_x() {
    let mscx = include_bytes!("../../../tests/corpus/v3/moonlight.mscx");
    let score = read_score(&MsczContainer::from_bytes(mscx).expect("container")).expect("score");
    let engraver = Engraver::new(&score, PageSpec::from_score(&score)).expect("engrave");
    let last_page = engraver.page_count() - 1;
    // The final system of the last page is short and left at its natural
    // width, as MuseScore does (`lastSystemFillLimit`, `systemlayout.cpp:459-489`);
    // its vertical extent identifies it without a hard-coded coordinate.
    let last_system = engraver
        .systems()
        .iter()
        .filter(|system| system.page == last_page)
        .max_by_key(|system| system.y)
        .expect("a system on the last page");
    let last_top = last_system.y;
    let last_bottom = last_system.y + last_system.height;
    let mut edges = Vec::new();
    let mut last_edges = Vec::new();
    for page in 0..engraver.page_count() {
        let list = engraver.page(page);
        for item in &list.items {
            if item.kind != ItemKind::StaffLine {
                continue;
            }
            let Some(bbox) = item.bbox(&list) else {
                continue;
            };
            let centre_y = (bbox.1 + bbox.3) / 2;
            if page == last_page && centre_y >= last_top && centre_y <= last_bottom {
                last_edges.push(bbox.2);
            } else {
                edges.push(bbox.2);
            }
        }
    }
    assert!(edges.len() > 100, "{}", edges.len());
    assert!(!last_edges.is_empty());
    let (min, max) = (edges.iter().min(), edges.iter().max());
    assert_eq!(min, max);
    let margin = engraver.spec().margin_left + engraver.spec().printable_width;
    assert!(
        last_edges.iter().all(|&right| right < margin),
        "the short last system ends before the margin: {last_edges:?} vs {margin}"
    );
}
