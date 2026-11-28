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
//! Two runs on the same line must keep one em of horizontal clearance: merely
//! disjoint ink boxes let "Adolphe Adam" and "Arrangement : John Rutter" read
//! as a single word.

#![cfg(feature = "engrave")]

use std::path::Path;

use scoretk::Format;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

/// Ink box of one drawn credit line `(left, top, right, bottom)`.
type Bbox = (i32, i32, i32, i32);

/// Ink box and font em of one drawn credit line.
type Run = (Bbox, i32);

fn fixture_score() -> scoretk_core::model::Score {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/credits_minuit.xml");
    let bytes = std::fs::read(&path).expect("fixture lisible");
    scoretk::read(&bytes, Format::MusicXml).expect("fixture MusicXML valide")
}

/// Splits the text drawn inside the title frame into one box per line.
fn credit_runs(list: &DisplayList, frame_bottom: i32) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut current: Option<(i32, i32, Bbox, i32)> = None;
    for item in &list.items {
        if item.kind != ItemKind::Text {
            continue;
        }
        let Geometry::Text { x, y, size, .. } = item.geometry else {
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
            Some((baseline, last_x, (l, t, r, b), em)) if y == baseline && x >= last_x => {
                current = Some((
                    baseline,
                    x,
                    (l.min(left), t.min(top), r.max(right), b.max(bottom)),
                    em.max(size),
                ));
            }
            _ => {
                if let Some((_, _, bbox, em)) = current.take() {
                    runs.push((bbox, em));
                }
                current = Some((y, x, (left, top, right, bottom), size));
            }
        }
    }
    if let Some((_, _, bbox, em)) = current {
        runs.push((bbox, em));
    }
    runs
}

/// True when the two boxes share at least one page row.
fn same_line(a: Bbox, b: Bbox) -> bool {
    a.1 < b.3 && b.1 < a.3
}

/// Horizontal clearance between two boxes; negative when they overlap.
fn clearance(a: Bbox, b: Bbox) -> i32 {
    (b.0 - a.2).max(a.0 - b.2)
}

#[test]
fn credit_text_boxes_stay_disjoint_at_every_text_scale() {
    let score = fixture_score();
    // The last setting is the near fit where the composer and the lyricist
    // still fit on one line, but with less than one em between them.
    for (scale, text) in [(0.35, 0.7), (1.0, 1.0), (1.0, 2.0), (1.0, 0.69)] {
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
        for (index, (a, a_em)) in runs.iter().enumerate() {
            // Wrapping keeps every line inside the printable width; the
            // tolerance absorbs glyph side bearings.
            assert!(
                a.0 >= spec.margin_left - 2 * SP
                    && a.2 <= spec.margin_left + spec.printable_width + 2 * SP,
                "scale {scale}, text {text}: run {index} {a:?} leaves the printable width"
            );
            for (other_index, (b, b_em)) in runs.iter().enumerate().skip(index + 1) {
                if same_line(*a, *b) {
                    let gap = clearance(*a, *b);
                    let needed = (*a_em).max(*b_em);
                    assert!(
                        gap >= needed,
                        "scale {scale}, text {text}: credit runs {index} {a:?} and \
                         {other_index} {b:?} are {gap} apart, less than one em ({needed})"
                    );
                }
            }
        }
    }
}
