// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Fichier de test original.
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

mod common;

use common::musx_from_xml;
use scoretk_finale_import::{decode_score_dat, read_enigma_xml, recode_buffer};
use scoretk_xml_common::parse;

#[test]
fn decodes_score_dat_and_lists_root_elements() {
    let original = b"<?xml version=\"1.0\"?><finale version=\"27.0\"><header/></finale>";
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, original).unwrap();
    let gzip = encoder.finish().unwrap();
    let mut obfuscated = gzip.clone();
    recode_buffer(&mut obfuscated, 0x2800_6D45);
    assert_eq!(decode_score_dat(&obfuscated).unwrap(), original);

    let musx = musx_from_xml(common::fixture_xml().as_str());
    let xml = read_enigma_xml(&musx).unwrap();
    let root = parse(&xml).unwrap();
    assert_eq!(root.name, "finale");
    let names: Vec<&str> = root
        .children
        .iter()
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["header", "options", "others", "details", "entries", "texts"]
    );
}

/// Jalon 1 sur le vrai corpus : lire le fichier fourni en environnement, sans
/// le versionner. Affiche les éléments racine pour le rapport.
#[test]
fn decodes_corpus_score_dat_when_available() {
    let Ok(path) = std::env::var("SCORETK_FINALE_CORPUS") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let xml = read_enigma_xml(&bytes).unwrap();
    let root = parse(&xml).unwrap();
    let names: Vec<String> = root
        .children
        .iter()
        .map(|child| child.name.clone())
        .collect();
    println!(
        "root={} version={:?} children={:?}",
        root.name,
        root.attribute("version"),
        names
    );
    assert_eq!(root.name, "finale");
    assert_eq!(
        names,
        ["mappings", "header", "options", "others", "details", "entries", "texts"]
    );
}
