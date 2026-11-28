// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: it pins the title-frame credit layout.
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

//! The title-frame credits must never overlap, whatever the text scale.
//!
//! The fixture is a reduced copy of the private "Minuit chrétien" credits: a
//! centred title, a right-aligned composer and a left-aligned lyricist, both
//! longer than half the printable width. On the unfixed tree the two
//! bottom-aligned credits shared one baseline and their runs crossed; at
//! larger text scales the title also ran into them.
//!
//! A text run is one line of one credit: the display list emits its glyphs
//! consecutively, so a new run starts when the baseline changes or the pen
//! moves back to the left (next line, or next credit's left-aligned run).

#![cfg(feature = "engrave")]

use std::path::Path;

use scoretk::Format;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

/// Ink box of one drawn credit line `(left, top, right, bottom)`.
type Bbox = (i32, i32, i32, i32);

fn fixture_score() -> scoretk_core::model::Score {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/credits_minuit.xml");
    let bytes = std::fs::read(&path).expect("fixture lisible");
    scoretk::read(&bytes, Format::MusicXml).expect("fixture MusicXML valide")
}

/// Splits the text drawn inside the title frame into one box per line.
fn credit_runs(list: &DisplayList, frame_bottom: i32) -> Vec<Bbox> {
    let mut runs = Vec::new();
    let mut current: Option<(i32, i32, Bbox)> = None;
    for item in &list.items {
        if item.kind != ItemKind::Text {
            continue;
        }
        let Geometry::Text { x, y, .. } = item.geometry else {
            continue;
        };
        let Some((left, top, right, bottom)) = item.bbox(list) else {
            continue;
        };
        // Only the credits sit above the first system; instrument names start
        // at the frame's bottom edge.
        if bottom > frame_bottom {
            continue;
        }
        match current {
            Some((baseline, last_x, (l, t, r, b))) if y == baseline && x >= last_x => {
                current = Some((
                    baseline,
                    x,
                    (l.min(left), t.min(top), r.max(right), b.max(bottom)),
                ));
            }
            _ => {
                if let Some((_, _, bbox)) = current.take() {
                    runs.push(bbox);
                }
                current = Some((y, x, (left, top, right, bottom)));
            }
        }
    }
    if let Some((_, _, bbox)) = current {
        runs.push(bbox);
    }
    runs
}

fn disjoint(a: Bbox, b: Bbox) -> bool {
    a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1
}

#[test]
fn credit_text_boxes_stay_disjoint_at_every_text_scale() {
    let score = fixture_score();
    for (scale, text) in [(0.35, 0.7), (1.0, 1.0), (1.0, 2.0)] {
        let spec = PageSpec::for_screen_with_score_at(600, 800, &score, scale, text);
        let engraver = Engraver::new(&score, spec).expect("gravure");
        let spec = engraver.spec();
        let frame_bottom = spec.margin_top + spec.title_frame_height;
        let runs = credit_runs(&engraver.page(0), frame_bottom);
        assert!(
            runs.len() >= 3,
            "scale {scale}, text {text}: expected title plus wrapped credits, got {} runs",
            runs.len()
        );
        for (index, a) in runs.iter().enumerate() {
            // Wrapping keeps every line inside the printable width; the
            // tolerance absorbs glyph side bearings.
            assert!(
                a.0 >= spec.margin_left - 2 * SP
                    && a.2 <= spec.margin_left + spec.printable_width + 2 * SP,
                "scale {scale}, text {text}: run {index} {a:?} leaves the printable width"
            );
            for (other_index, b) in runs.iter().enumerate().skip(index + 1) {
                assert!(
                    disjoint(*a, *b),
                    "scale {scale}, text {text}: credit runs {index} {a:?} and {other_index} {b:?} overlap"
                );
            }
        }
    }
}
