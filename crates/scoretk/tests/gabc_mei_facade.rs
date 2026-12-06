// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : mesure de l'aller-retour GABC → MEI → GABC par la
// façade, avec les porteurs MEI 5.1 additionnels, sur les neuf exemples Gregorio.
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

use std::fs;
use std::path::{Path, PathBuf};

use scoretk::model::inventory::{compare, inventory};
use scoretk::model::Layers;
use scoretk::{read, write, Format, Options};

#[test]
fn gregorio_examples_round_trip_through_mei() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("corpus")
        .join("gabc");
    let mut paths: Vec<PathBuf> = fs::read_dir(root)
        .expect("GABC corpus directory")
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "gabc"))
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 9);

    let mut total = scoretk::model::inventory::Coverage::default();
    for path in paths {
        let source = fs::read(&path).expect("GABC source");
        let score = read(&source, Format::Gabc).expect("GABC import");
        let mei = write(
            &score,
            Format::Mei,
            &Options {
                mei_gabc_neumes: true,
                ..Options::default()
            },
        )
        .expect("MEI export");
        let text = String::from_utf8(mei).expect("UTF-8 MEI");
        assert!(
            !text.contains("<annot type=\"gabc-"),
            "private token dumps must stay off: {}",
            path.display()
        );
        assert!(
            text.contains("gabc:layout:") || !text.contains("<syllable"),
            "the exact source layout must survive MEI export: {}",
            path.display()
        );
        if path
            .file_name()
            .is_some_and(|name| name == "gregorio_FactusEst.gabc")
        {
            assert!(
                text.contains("type=\"gabc-nabc\""),
                "the manuscript carrier must not be disabled by full support"
            );
        }
        let from_mei = read(text.as_bytes(), Format::Mei).expect("MEI import");
        let gabc = write(&from_mei, Format::Gabc, &Options::default()).expect("GABC export");
        let candidate = read(&gabc, Format::Gabc).expect("GABC re-import");
        let before = inventory(&score);
        let after = inventory(&candidate);
        assert!(!before.items.is_empty(), "{}", path.display());
        let coverage = compare(&before, &after, Layers::ALL);
        assert_eq!(
            coverage.total.reference,
            coverage.total.matched,
            "MEI round trip lost items from {}: {:?}",
            path.display(),
            coverage.missing_kinds
        );
        total.total.reference += coverage.total.reference;
        total.total.matched += coverage.total.matched;
    }
    assert_eq!(total.total.reference, total.total.matched);
}
