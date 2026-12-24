// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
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

//! Offsets `<p1>`/`<p2>` and `<autoplace>` of a n-olet survive a `.mscx`
//! round trip (`TRead::read(Tuplet*)`, `rw/read400/tread.cpp:1469-1472`;
//! `TWrite::write(const Tuplet*)`, `rw/write/twrite.cpp:3328-3329`).

use std::fs;
use std::path::Path;

use scoretk_core::model::Score;
use scoretk_musescore_import::MsczContainer;

fn lire(mscx: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(mscx).expect("conteneur");
    scoretk_musescore_import::read::read_score(&container).expect("lecture")
}

#[test]
fn tuplet_offsets_autoplace_round_trip() {
    let source = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("corpus")
            .join("v3")
            .join("testTuplets8.mscx"),
    )
    .expect("corpus");
    let mut partition = lire(&source);
    assert!(partition.tuplets.len() >= 2);
    // The first n-olet of testTuplets8 has `<autoplace>0</autoplace>` and
    // `<p1 x="0.559223" y="-3.49515"/>`, `<p2 x="-0.139806" y="-1.53786"/>`.
    let outer = &partition.tuplets[0];
    assert!(!outer.autoplace);
    assert!((outer.user_p1.x - 0.559223).abs() < 1e-6);
    assert!((outer.user_p1.y + 3.49515).abs() < 1e-6);
    assert!((outer.user_p2.x + 0.139806).abs() < 1e-6);
    assert!((outer.user_p2.y + 1.53786).abs() < 1e-6);
    // The nested n-olet carries neither tag: default autoplace and zero point.
    let inner = &partition.tuplets[1];
    assert!(inner.autoplace);
    assert_eq!((inner.user_p1.x, inner.user_p1.y), (0.0, 0.0));
    assert_eq!((inner.user_p2.x, inner.user_p2.y), (0.0, 0.0));

    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    assert!(ecrit.contains("<autoplace>0</autoplace>"));
    assert!(ecrit.contains("<p1 x=\"0.559223\" y=\"-3.49515\"/>"));
    assert!(ecrit.contains("<p2 x=\"-0.139806\" y=\"-1.53786\"/>"));
    // Defaults are omitted, not written as zeros.
    assert!(!ecrit.contains("<p1 x=\"0\""));
    assert!(!ecrit.contains("<p2 x=\"0\""));

    let relu = lire(ecrit.as_bytes());
    assert_eq!(relu.tuplets.len(), partition.tuplets.len());
    for (avant, apres) in partition.tuplets.iter().zip(&relu.tuplets) {
        assert_eq!(avant.autoplace, apres.autoplace);
        assert!((avant.user_p1.x - apres.user_p1.x).abs() < 1e-9);
        assert!((avant.user_p1.y - apres.user_p1.y).abs() < 1e-9);
        assert!((avant.user_p2.x - apres.user_p2.x).abs() < 1e-9);
        assert!((avant.user_p2.y - apres.user_p2.y).abs() < 1e-9);
    }

    // A changed value is written and read back as well.
    partition.tuplets[1].autoplace = false;
    partition.tuplets[1].user_p1.x = 1.25;
    partition.tuplets[1].user_p2.y = 2.5;
    let ecrit = scoretk_musescore_export::write_mscx(&partition).expect("écriture");
    let relu = lire(ecrit.as_bytes());
    assert!(!relu.tuplets[1].autoplace);
    assert!((relu.tuplets[1].user_p1.x - 1.25).abs() < 1e-9);
    assert!((relu.tuplets[1].user_p2.y - 2.5).abs() < 1e-9);
}
