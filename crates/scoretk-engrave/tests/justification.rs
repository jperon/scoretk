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
    let mut edges = Vec::new();
    for page in 0..engraver.page_count() {
        let list = engraver.page(page);
        edges.extend(
            list.items
                .iter()
                .filter(|item| item.kind == ItemKind::StaffLine)
                .filter_map(|item| item.bbox(&list))
                .map(|bbox| bbox.2),
        );
    }
    assert!(edges.len() > 100, "{}", edges.len());
    let (min, max) = (edges.iter().min(), edges.iter().max());
    assert_eq!(min, max);
}
