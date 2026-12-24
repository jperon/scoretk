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

//! The title frame drawn apart from the systems.

#![cfg(all(feature = "engrave", feature = "lilypond-import"))]

use scoretk::{engrave, engrave_title_svg, EngraveOptions, Format, SvgOptions};

fn title_of(source: &str, render: &SvgOptions) -> Option<scoretk::TitleSvg> {
    let score = scoretk::read(source.as_bytes(), Format::Ly).expect("source read");
    let engraver = engrave(score, &EngraveOptions::default()).expect("engraved");
    engrave_title_svg(&engraver, render)
}

/// Value of `name="…mm"` in the `<svg>` tag.
fn millimetres(svg: &str, name: &str) -> f64 {
    let tail = svg.split(&format!(" {name}=\"")).nth(1).expect("attribute");
    tail.split("mm\"")
        .next()
        .expect("unit")
        .parse()
        .expect("number")
}

#[test]
fn title_is_cropped_to_its_ink() {
    let source = "\\header { title = \"Title\" composer = \"Composer\" }\n{ c'1 }\n";
    let render = SvgOptions {
        text_outlines: true,
        background: false,
    };
    let title = title_of(source, &render).expect("title");
    // One path per letter, nothing from the staff.
    assert_eq!(title.svg.matches("<path ").count(), "TitleComposer".len());
    assert!(!title.svg.contains("<rect"), "{}", title.svg);
    let view = format!(
        "viewBox=\"{} {} {} {}\"",
        title.x, title.y, title.width, title.height
    );
    assert!(title.svg.contains(&view), "{}", title.svg);
    // Every outline point lies in the box, and reaches its four sides.
    let mut ink = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for path in title.svg.split("<path ").skip(1) {
        let numbers = |text: &str| -> Vec<i32> {
            text.split(|c: char| !(c.is_ascii_digit() || c == '-'))
                .filter_map(|n| n.parse().ok())
                .collect()
        };
        let place = numbers(
            path.split("translate(")
                .nth(1)
                .unwrap()
                .split(')')
                .next()
                .unwrap(),
        );
        let data = path
            .split(" d=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        for pair in numbers(data).chunks(2) {
            let (x, y) = (place[0] + pair[0], place[1] + pair[1]);
            ink = (ink.0.min(x), ink.1.min(y), ink.2.max(x), ink.3.max(y));
        }
    }
    assert_eq!(
        ink,
        (
            title.x,
            title.y,
            title.x + title.width,
            title.y + title.height
        )
    );
    // Millimetres at the page's staff space, like the systems.
    let ratio = millimetres(&title.svg, "width") / millimetres(&title.svg, "height");
    assert!((ratio - f64::from(title.width) / f64::from(title.height)).abs() < 1e-2);
    let score = scoretk::read(source.as_bytes(), Format::Ly).expect("source read");
    let engraver = engrave(score, &EngraveOptions::default()).expect("engraved");
    let expected = engraver.spec().fixed_to_mm(title.width);
    assert!((millimetres(&title.svg, "width") - expected).abs() < 1e-3);
    // The background, when asked for, covers the box only.
    let painted = title_of(source, &SvgOptions::default()).expect("title");
    assert!(painted.svg.contains("<rect class=\"Page\""));
    assert!(painted.svg.contains("<text"));
}

#[test]
fn no_title_gives_no_drawing() {
    assert_eq!(title_of("{ c'1 }\n", &SvgOptions::default()), None);
}
