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

//! Guard on the engraved corpus: browsers reject `<rect>` elements whose
//! width or height is negative. `SVG 1.1 §9.2` defines both lengths as
//! non-negative; a negative stem was previously emitted when a beam crossed
//! an inner notehead (`beamtremololayout.cpp:102-212`). Rendering every page
//! of every corpus score checks the *serialised* geometry, not just the
//! display list.

#![cfg(all(feature = "engrave", feature = "musescore-import"))]

use std::path::{Path, PathBuf};

use scoretk::{engrave, engrave_page_svg, read, EngraveOptions, Format};

fn corpus_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    let mut files = Vec::new();
    for version in ["v3", "v4"] {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(root.join(version))
            .unwrap_or_else(|error| panic!("{}: {error}", version))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "mscx"))
            .collect();
        entries.sort();
        files.extend(entries);
    }
    assert!(!files.is_empty(), "the engraving corpus must not be empty");
    files
}

/// Every `<rect>` attribute is an integer number of 1/1024 staff spaces in
/// our SVG backend. A non-positive extent is an invalid SVG rectangle even
/// when the browser merely ignores it.
fn check_rects(svg: &str, context: &str) {
    for tag in svg.split("<rect").skip(1) {
        let tag = tag.split('>').next().expect("unclosed rect");
        for attribute in ["width", "height"] {
            let marker = format!("{attribute}=\"");
            let Some(value) = tag
                .split(&marker)
                .nth(1)
                .and_then(|tail| tail.split('"').next())
            else {
                panic!("{context}: <rect> without {attribute}: {tag}");
            };
            let extent: i32 = value
                .parse()
                .unwrap_or_else(|error| panic!("{context}: invalid {attribute} {value}: {error}"));
            assert!(
                extent > 0,
                "{context}: <rect {attribute}=\"{extent}\"> is not positive: {tag}"
            );
        }
    }
}

#[test]
fn every_engraved_corpus_page_has_positive_rect_extents() {
    let mut pages = 0;
    for path in corpus_files() {
        let bytes =
            std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let score = read(&bytes, Format::Mscx)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let engraver = engrave(score, &EngraveOptions::default())
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        for page in 0..engraver.page_count() {
            let svg = String::from_utf8(engrave_page_svg(&engraver, page)).expect("UTF-8");
            check_rects(&svg, &format!("{} page {page}", path.display()));
            pages += 1;
        }
    }
    assert!(
        pages > 56,
        "every engraved page must be checked, got {pages}"
    );
}
