// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test réduit des numéros de mesure de la vue CMN
// dérivée du chant grégorien, gravés par Verovio depuis `@n`. Rédigé en Rust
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

use scoretk_gabc_import::read_gabc;
use scoretk_mei_export::write_mei;

const CHANT: &str = "name: Test;\n%%\n(c3)Ky(g)ri(g)e(g) (,) Ky(g)ri(g)e(g) (;)\n";

#[test]
fn derived_cmn_measures_are_numbered() {
    let score = read_gabc(CHANT).expect("GABC import");
    assert!(score.measures.len() > 1, "the chant needs two measures");
    let mei = write_mei(&score).expect("CMN MEI export");
    let numbers: Vec<&str> = mei
        .match_indices("<measure ")
        .map(|(index, _)| {
            let tag = &mei[index..index + 160];
            tag.split('>')
                .next()
                .and_then(|tag| tag.split(" n=\"").nth(1))
                .and_then(|rest| rest.split('"').next())
                .unwrap_or("<none>")
        })
        .collect();
    assert_eq!(numbers, ["1", "2"], "Verovio engraves mNum from @n: {mei}");
}
