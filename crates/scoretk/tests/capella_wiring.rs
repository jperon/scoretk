// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test du branchement CapXML dans la façade.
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

//! Test de la paire `capella-import` / `capella-export` de la façade.
//!
//! `cargo test -p scoretk --features capella-import,capella-export \
//!     --test capella_wiring`

#![cfg(all(feature = "capella-import", feature = "capella-export"))]

use std::io::Cursor;

use scoretk::{read, write, Format, Options};
use zip::{write::SimpleFileOptions, ZipWriter};

#[test]
fn facade_reads_and_writes_capx() {
    let mut bytes = Vec::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut bytes));
        zip.start_file("score.xml", SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut zip,
            include_bytes!("../../scoretk-capella-import/tests/data/minimal.score.xml"),
        )
        .unwrap();
        zip.finish().unwrap();
    }
    assert_eq!(Format::detect(&bytes), Some(Format::Capx));
    let score = read(&bytes, Format::Capx).expect("lecture via la façade");
    assert_eq!(score.notes.len(), 4);
    assert_eq!(score.measures.len(), 2);
    let output = write(&score, Format::Capx, &Options::default()).expect("écriture via la façade");
    assert!(output.starts_with(b"PK"));
    let again = read(&output, Format::Capx).expect("relecture via la façade");
    assert_eq!(again.notes.len(), 4);
}
