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

//! Default texts and height of hairpins: `Hairpin::propertyDefault` and
//! `styleDefaultByMscVersion` (MuseScore 4.7.4).

use scoretk_core::model::{HairpinPositions, Score};
use scoretk_musescore_import::MsczContainer;

fn read(mscx: &str) -> Score {
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    scoretk_musescore_import::read::read_score(&container).expect("read")
}

/// One measure with the start and the end of a hairpin of `subtype`.
fn file(version: &str, subtype: u8, payload: &str) -> String {
    let chord = "<Chord><durationType>half</durationType>\
                 <Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>";
    format!(
        "<museScore version=\"{version}\"><Score><Division>480</Division>\
         <Part><Staff id=\"1\"/><Instrument id=\"flute\"/></Part>\
         <Staff id=\"1\"><Measure><voice>\
         <Spanner type=\"HairPin\"><HairPin><subtype>{subtype}</subtype>{payload}</HairPin>\
         <next><location><fractions>1/2</fractions></location></next></Spanner>{chord}\
         <Spanner type=\"HairPin\">\
         <prev><location><fractions>-1/2</fractions></location></prev></Spanner>{chord}\
         </voice></Measure></Staff></Score></museScore>"
    )
}

fn text(score: &Score) -> (bool, &str) {
    let hairpin = score.spanners[0].hairpin.as_ref().expect("hairpin");
    (hairpin.line, &hairpin.begin_text)
}

#[test]
fn a_line_hairpin_without_text_has_the_style_text() {
    for version in ["3.01", "4.60"] {
        for (subtype, line, begin) in [
            (0, false, ""),
            (1, false, ""),
            (2, true, "cresc."),
            (3, true, "dim."),
        ] {
            assert_eq!(text(&read(&file(version, subtype, ""))), (line, begin));
        }
        let empty = read(&file(version, 2, "<beginText></beginText>"));
        assert_eq!(text(&empty), (true, ""));
    }
}

#[test]
fn only_a_text_other_than_the_default_is_written() {
    for (payload, written) in [
        ("", None),
        ("<beginText></beginText>", Some("<beginText></beginText>")),
        (
            "<beginText>poco</beginText>",
            Some("<beginText>poco</beginText>"),
        ),
    ] {
        let score = read(&file("4.60", 2, payload));
        let out = scoretk_musescore_export::write_mscx(&score).expect("write");
        match written {
            Some(tag) => assert!(out.contains(tag), "{out}"),
            None => assert!(!out.contains("<beginText"), "{out}"),
        }
        assert_eq!(text(&read(&out)), text(&score));
    }
}

#[test]
fn hairpins_keep_the_height_of_their_file_version() {
    for (version, number) in [("2.06", 206), ("3.01", 301), ("3.02", 302), ("4.60", 460)] {
        let score = read(&file(version, 0, ""));
        assert_eq!(
            score.engraving.style.hairpin_positions,
            HairpinPositions::for_msc_version(number),
            "{version}"
        );
    }
}
