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

//! Size of expression texts (`expressionFontSize`, `styledef.cpp:1129`; 11 pt
//! in `legacy-style-defaults-v{1,2,3}.mss`).

#![cfg(feature = "engrave")]

use scoretk::{read, write, Format, Options};

/// Em of an expression text and of a staff text engraved from one score.
fn ems(version: &str, style: &str) -> (f64, f64) {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="{version}"><Score><Division>480</Division>{style}
<Part><Staff id="1"/><trackName>V</trackName><Instrument/></Part>
<Staff id="1"><Measure><voice>
<TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>
<Expression><text>dolce</text></Expression>
<StaffText><text>pizz</text></StaffText>
<Chord><durationType>whole</durationType><Note><pitch>72</pitch><tpc>14</tpc></Note></Chord>
</voice></Measure></Staff></Score></museScore>"#
    );
    let score = read(xml.as_bytes(), Format::Mscx).unwrap();
    let svg = String::from_utf8(write(&score, Format::Svg, &Options::default()).unwrap()).unwrap();
    let em = |italic: bool| -> f64 {
        let tag = svg
            .split('<')
            .find(|tag| {
                tag.starts_with("text class=\"StaffText\"")
                    && tag.contains("font-style=\"italic\"") == italic
            })
            .expect("text run");
        let value = tag.split("font-size=\"").nth(1).unwrap();
        value.split('"').next().unwrap().parse().unwrap()
    };
    (em(true), em(false))
}

#[test]
fn expression_text_size_follows_the_file_version_and_style() {
    let near = |(expression, staff): (f64, f64), ratio: f64| {
        assert!(
            (expression / staff - ratio).abs() < 0.002,
            "{expression} / {staff} != {ratio}"
        );
    };
    near(ems("4.00", ""), 1.0);
    near(ems("3.01", ""), 1.1);
    near(
        ems(
            "4.00",
            "<Style><expressionFontSize>15</expressionFontSize></Style>",
        ),
        1.5,
    );
}
