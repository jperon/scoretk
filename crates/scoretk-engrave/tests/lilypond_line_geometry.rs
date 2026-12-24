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

//! Line geometry of a LilyPond source (`line-width`, `indent`,
//! `ragged-right`, `ragged-last`). The expected values are those measured on
//! LilyPond 2.27's own output; see `docs/agents/lilypond.md`.

use std::collections::BTreeMap;

use scoretk_core::model::Score;
use scoretk_engrave::{Engraver, ItemKind};
use scoretk_lilypond_import::read_lilypond_reporting;
use scoretk_musescore_import::{read::read_score, MsczContainer};

/// A score of `bars` 4/4 measures, with `paper` in `\paper` and `layout` in
/// the `\score`'s `\layout`.
fn source(bars: usize, paper: &str, layout: &str) -> String {
    format!(
        "\\version \"2.24.0\"\n\\paper {{ {paper} }}\n\
         \\score {{ {{ \\repeat unfold {bars} {{ c'4 d' e' f' }} }} \\layout {{ {layout} }} }}\n"
    )
}

fn read(source: &str) -> Score {
    read_lilypond_reporting(source).expect("readable").0
}

/// `(line_width, left_margin, right_margin)` of the style, in millimetres.
fn horizontal(score: &Score) -> (f64, f64, f64) {
    let style = &score.engraving.style;
    let round = |inches: f64| (inches * 25.4 * 100.0).round() / 100.0;
    (
        round(style.page_printable_width_in),
        round(style.page_odd_left_margin_in),
        round(style.page_odd_right_margin_in),
    )
}

/// `(start, width)` of the staff lines of every system, in millimetres.
fn systems(score: &Score) -> Vec<(f64, f64)> {
    let engraver = Engraver::from_score(score).expect("engraves");
    let mut systems = BTreeMap::new();
    for page in 0..engraver.page_count() {
        let list = engraver.page(page);
        for item in &list.items {
            if item.kind != ItemKind::StaffLine {
                continue;
            }
            let (Some(system), Some(bbox)) = (item.source.system_index(), item.bbox(&list)) else {
                continue;
            };
            let spec = engraver.spec();
            systems.insert(
                system,
                (spec.fixed_to_mm(bbox.0), spec.fixed_to_mm(bbox.2 - bbox.0)),
            );
        }
    }
    systems.into_values().collect()
}

fn close(value: f64, expected: f64) -> bool {
    (value - expected).abs() < 1.0
}

/// Which systems fill `width` millimetres (the first one `width - indent`).
fn filled(score: &Score, width: f64, indent: f64) -> Vec<bool> {
    systems(score)
        .iter()
        .enumerate()
        .map(|(index, &(_, extent))| close(extent, if index == 0 { width - indent } else { width }))
        .collect()
}

#[test]
fn line_width_is_centred_or_completes_the_missing_margin() {
    let resolved = |paper: &str| {
        horizontal(&read(&source(
            1,
            &format!("paper-width = 200\\mm {paper}"),
            "",
        )))
    };
    assert_eq!(resolved("line-width = 100\\mm"), (100.0, 50.0, 50.0));
    assert_eq!(
        resolved("line-width = 10\\cm left-margin = 20"),
        (100.0, 20.0, 80.0)
    );
    assert_eq!(
        resolved("line-width = 100 right-margin = 20"),
        (100.0, 80.0, 20.0)
    );
    assert_eq!(
        resolved("left-margin = 20 right-margin = 30"),
        (150.0, 20.0, 30.0)
    );
    // Inconsistent, or running off the page: LilyPond takes its defaults.
    let inconsistent = "line-width = 100 left-margin = 20 right-margin = 20";
    assert_eq!(resolved(inconsistent), (170.0, 15.0, 15.0));
    assert_eq!(
        resolved(&format!("{inconsistent} check-consistency = ##f")),
        (100.0, 20.0, 20.0)
    );
    assert_eq!(resolved("line-width = 250"), (170.0, 15.0, 15.0));

    let score = read(&source(
        40,
        "paper-width = 200\\mm line-width = 4\\in indent = 0",
        "",
    ));
    let lines = systems(&score);
    assert!(lines.len() > 1);
    assert!(
        lines.iter().all(|&(_, width)| close(width, 101.6)),
        "{lines:?}"
    );
}

#[test]
fn indent_moves_the_first_system_only() {
    for (written, millimetres) in [
        ("indent = 0", 0.0),
        ("indent = 30", 30.0),
        ("indent = 2\\cm", 20.0),
        ("indent = 1\\in", 25.4),
        ("indent = 72.27\\pt", 25.4),
    ] {
        let lines = systems(&read(&source(40, written, "")));
        assert!(lines.len() > 1);
        let shift = lines[0].0 - lines[1].0;
        assert!(close(shift, millimetres), "{written}: {shift}");
    }
    let style = read(&source(1, "indent = 0", "")).engraving.style;
    assert!(style.enable_indentation_on_first_system);
    assert_eq!(style.first_system_indentation_sp, 0.0);
}

#[test]
fn ragged_right_and_ragged_last_follow_lilypond() {
    let single = |layout: &str| {
        let score = read(&source(1, "indent = 0", layout));
        filled(&score, 180.0, 0.0)
    };
    assert_eq!(single(""), [false]);
    assert_eq!(single("ragged-right = ##f"), [true]);
    assert_eq!(single("ragged-last = ##f"), [true]);
    assert_eq!(single("ragged-last = ##t"), [false]);
    assert_eq!(single("ragged-right = ##t ragged-last = ##f"), [false]);
    assert_eq!(single("ragged-right = ##f ragged-last = ##t"), [false]);

    let several = |layout: &str| {
        let score = read(&source(21, "indent = 0", layout));
        filled(&score, 180.0, 0.0)
    };
    let justified = several("");
    assert!(justified.len() > 1);
    assert!(justified.iter().all(|&full| full), "{justified:?}");
    let ragged = several("ragged-right = ##t");
    assert!(ragged.iter().all(|&full| !full), "{ragged:?}");
    let last = several("ragged-last = ##t");
    let (end, others) = last.split_last().expect("systems");
    assert!(!end && others.iter().all(|&full| full), "{last:?}");
}

#[test]
fn the_score_layout_wins_over_paper_and_the_global_layout() {
    let score = read(
        "\\version \"2.24.0\"\n\
         \\paper { paper-width = 200\\mm line-width = 100 indent = 30 ragged-right = ##f }\n\
         \\layout { indent = 0 line-width = 90 }\n\
         \\score { { c'1 } \\layout { line-width = 60 ragged-right = ##t \
         \\context { \\Score indent = 50 } } }\n",
    );
    // The margins stay those of `\paper`.
    assert_eq!(horizontal(&score), (60.0, 50.0, 50.0));
    let style = &score.engraving.style;
    assert_eq!(style.first_system_indentation_sp, 0.0);
    assert_eq!(style.ragged_lines.and_then(|lines| lines.right), Some(true));
}

#[test]
fn ignored_layout_settings_are_reported() {
    let (_, warnings) = read_lilypond_reporting(&source(
        1,
        "system-count = 2 line-width = #(* 8 1)",
        "system-count = 3 \\context { \\Score \\remove \"Bar_number_engraver\" } \
         \\context { \\Staff \\omit TimeSignature }",
    ))
    .expect("readable");
    let messages: Vec<&str> = warnings.iter().map(|w| w.message.as_str()).collect();
    for expected in [
        "valeur de line-width non lue",
        "retrait du graveur Bar_number_engraver ignoré",
        "\\omit dans un bloc de sortie ignoré",
    ] {
        assert!(messages.contains(&expected), "{expected}: {messages:?}");
    }
    let counted = messages.iter().filter(|m| **m == "system-count ignoré");
    assert_eq!(counted.count(), 2, "{messages:?}");
}

#[test]
fn an_mscx_source_keeps_the_musescore_rule() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/v4");
    let file = std::fs::read_dir(path)
        .expect("corpus")
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "mscx"))
        .min()
        .expect("a .mscx");
    let bytes = std::fs::read(file).expect("read");
    let container = MsczContainer::from_bytes(&bytes).expect("container");
    let score = read_score(&container).expect("parse");
    assert_eq!(score.engraving.style.ragged_lines, None);
    let engraver = Engraver::from_score(&score).expect("engraves");
    assert_eq!(engraver.spec().ragged_lines, None);
}
