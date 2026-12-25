// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the last-measure squeeze on paper.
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

//! `SystemLayout::collectSystem` (`systemlayout.cpp:206`) cuts as soon as the
//! width exceeds; the historical squeeze of the final measure stays for
//! screen and host-size pages only.

use scoretk_engrave::atoms::{Atom, BarCode, MeasureAtom};
use scoretk_engrave::breaking::compute;
use scoretk_engrave::{Engraver, PageSpec, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn measure(width: i32) -> MeasureAtom {
    MeasureAtom {
        width,
        spring: 1024,
        events: vec![Atom::default()],
        segment_bases: vec![0, width],
        segment_minima: vec![0],
        start_bar: BarCode(1),
        end_bar: BarCode(1),
        ..MeasureAtom::default()
    }
}

#[test]
fn paper_cuts_the_last_measure_instead_of_squeezing_it() {
    let atoms = [measure(20 * SP), measure(20 * SP), measure(20 * SP)];
    let screen = PageSpec {
        printable_width: 38 * SP,
        ..PageSpec::default()
    };
    let screen_systems = compute(&atoms, &screen);
    assert_eq!(screen_systems.len(), 2);
    assert_eq!(
        screen_systems.iter().map(|s| s.count).collect::<Vec<_>>(),
        vec![1, 2],
        "screen keeps the squeezed last measure"
    );
    assert!(screen_systems[1].scale < 1024);

    let paper = PageSpec {
        printable_width: 38 * SP,
        squeeze_last_measure: false,
        ..PageSpec::default()
    };
    let paper_systems = compute(&atoms, &paper);
    assert_eq!(
        paper_systems.iter().map(|s| s.count).collect::<Vec<_>>(),
        vec![1, 1, 1],
        "paper cuts as soon as the width exceeds"
    );
    assert!(paper_systems.iter().all(|system| system.scale >= 1024));
}

#[test]
fn change_page_one_has_seven_measures_then_one() {
    let path = format!(
        "{}/../../tests/corpus/v3/change.mscx",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(path).expect("corpus");
    let score = read_score(&MsczContainer::from_bytes(&bytes).expect("container")).expect("score");
    let engraver = Engraver::from_score(&score).expect("engrave");
    let counts: Vec<usize> = engraver
        .systems()
        .iter()
        .filter(|system| system.page == 0)
        .map(|system| system.count)
        .collect();
    assert_eq!(counts, vec![7, 1]);
}
