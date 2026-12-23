// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License version 3 as published by
// the Free Software Foundation.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.
//! Grace notes written before their main note: placed as MuseScore 4.7.4
//! does, with their own room after a bar line or the previous note.

use scoretk_engrave::{
    DisplayItem, DisplayList, EngraveOptions, Engraver, Geometry, ItemKind, PageSpec, SP,
};

/// Head of one note: measure, staff, grace flag and origin x.
#[derive(Debug, Clone, Copy)]
struct Head {
    measure: u32,
    staff: u32,
    grace: bool,
    x: i32,
}

fn engrave(source: &str) -> DisplayList {
    let score = scoretk_lilypond_import::read_lilypond(source).expect("lecture");
    Engraver::new(&score, PageSpec::default()).unwrap().page(0)
}

fn heads(list: &DisplayList) -> Vec<Head> {
    let mut heads: Vec<Head> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| {
            let id = item.source.xml_id(&list.sources)?;
            let Geometry::Path { x, .. } = item.geometry else {
                return None;
            };
            Some(Head {
                measure: item.source.measure_ordinal()? as u32,
                staff: item.source.staff()? as u32,
                // `m0-s0-v0-c3-g0bn0`: grace 0, before, note 0.
                grace: id.contains("-g"),
                x,
            })
        })
        .collect();
    heads.sort_by_key(|head| (head.staff, head.measure, head.x));
    heads
}

/// Right edge of the last bar line drawn left of `x`.
fn bar_before(list: &DisplayList, x: i32) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| item.bbox(list))
        .map(|bbox| bbox.2)
        .filter(|&right| right <= x)
        .max()
        .expect("a bar line")
}

/// `value` is within 0.03 sp of `hundredths / 100` sp.
#[track_caller]
fn assert_sp(value: i32, hundredths: i32) {
    let expected = hundredths * SP / 100;
    assert!(
        (value - expected).abs() <= 3 * SP / 100,
        "{value} is not {expected}, {hundredths}/100 sp"
    );
}

#[test]
fn grace_after_a_bar_line_keeps_the_bar_padding() {
    let graced = engrave(r"{ c''1 \grace d''8 g''1 }");
    let plain = engrave(r"{ c''1 g''1 }");
    let graced_heads = heads(&graced);
    let plain_heads = heads(&plain);
    let grace = graced_heads[1];
    assert!(grace.grace);
    let grace_gap = grace.x - bar_before(&graced, graced_heads[2].x);
    let plain_gap = plain_heads[1].x - bar_before(&plain, plain_heads[1].x);
    // `barNoteDistance` 1.25 sp becomes 1.25 * 0.85 before a grace note.
    assert_sp(plain_gap - grace_gap, 19);
    // Hook of the grace note, then `HOOK -> NOTE`: MuseScore's 1.95 sp.
    assert_sp(graced_heads[2].x - grace.x, 195);
}

#[test]
fn a_hook_passing_over_the_main_note_does_not_push_it() {
    let heads = heads(&engrave(r"{ c''1 \grace d''8 c'1 }"));
    // `graceToMainNoteDist` 0.45 sp after the 0.91 sp grace head.
    assert_sp(heads[2].x - heads[1].x, 136);
}

#[test]
fn two_grace_notes_are_stacked() {
    let heads = heads(&engrave(r"{ c''1 \grace { d''16 e''16 } c''1 }"));
    assert!(heads[1].grace && heads[2].grace && !heads[3].grace);
    // Grace head 0.91 sp, then `graceToGraceNoteDist` 0.3 sp and
    // `graceToMainNoteDist` 0.45 sp. Grace notes are not beamed here, so
    // the last hook is drawn and pushes the main note to `HOOK -> NOTE`
    // (MuseScore beams the pair: 1.36 sp).
    assert_sp(heads[2].x - heads[1].x, 121);
    assert_sp(heads[3].x - heads[2].x, 192);
}

#[test]
fn grace_inside_a_measure_clears_the_previous_note() {
    let graced = heads(&engrave(r"{ c''16 \grace d''8 g''16 c''8 c''4 c''2 }"));
    let plain = heads(&engrave(r"{ c''16 g''16 c''8 c''4 c''2 }"));
    assert!(graced[1].grace);
    assert_sp(graced[2].x - graced[1].x, 195);
    // The main note moves right to make the room.
    assert!(graced[2].x - graced[0].x > plain[1].x - plain[0].x);
    // Head of the previous note (1.18 sp) and `graceToMainNoteDist` at least.
    assert!(graced[1].x - graced[0].x >= 163 * SP / 100);
}

#[test]
fn measures_without_grace_notes_are_unchanged() {
    let graced = heads(&engrave(r"{ \time 2/4 \grace d''8 c''2 c''4 e''8 f''8 }"));
    let plain = heads(&engrave(r"{ \time 2/4 c''2 c''4 e''8 f''8 }"));
    let second = |heads: &[Head]| {
        let xs: Vec<i32> = heads
            .iter()
            .filter(|head| head.measure == 1)
            .map(|head| head.x)
            .collect();
        xs.iter().map(|x| x - xs[0]).collect::<Vec<_>>()
    };
    assert_eq!(second(&graced), second(&plain));
}

#[test]
fn main_notes_stay_aligned_across_staves() {
    for source in [
        r"<< \new Staff { c''1 \grace d''8 c''1 } \new Staff { c''1 c''1 } >>",
        r"<< \new Staff { c''2 \grace d''8 c''2 } \new Staff { c''2 c''2 } >>",
    ] {
        let heads = heads(&engrave(source));
        let main = |staff| {
            heads
                .iter()
                .filter(|head| head.staff == staff && !head.grace)
                .map(|head| head.x)
                .collect::<Vec<_>>()
        };
        assert_eq!(main(0), main(1), "{source}");
    }
}

/// Items of one kind, split into grace and ordinary ones.
fn items(list: &DisplayList, grace: bool) -> Vec<&DisplayItem> {
    list.items
        .iter()
        .filter(|item| {
            item.source
                .xml_id(&list.sources)
                .is_some_and(|id| id.contains("-g") == grace)
        })
        .collect()
}

#[test]
fn grace_chords_are_drawn_at_grace_size() {
    // A ledger line and a hooked eighth.
    let source = r"{ cis''1 \grace c'''8 g''1 }";
    for (small, staff_mag) in [(false, 1024), (true, EngraveOptions::mag_fixed(70))] {
        let mut score = scoretk_lilypond_import::read_lilypond(source).expect("lecture");
        score.staves[0].small = small;
        let list = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
        let mag = EngraveOptions::mag_fixed(70) * staff_mag / 1024;
        let grace = items(&list, true);
        for kind in [
            ItemKind::Notehead,
            ItemKind::Stem,
            ItemKind::Flag,
            ItemKind::LedgerLine,
        ] {
            assert!(grace.iter().any(|item| item.kind == kind), "{kind:?}");
        }
        for item in grace {
            match item.geometry {
                Geometry::Glyph { mag: m, .. } | Geometry::Path { mag: m, .. } => {
                    assert!((m - mag).abs() <= 1, "{:?} {m} {mag}", item.kind);
                }
                // `stemWidth` 0.1 sp and `ledgerLineWidth` 0.16 sp.
                Geometry::Rect { w, h, .. } => {
                    let (thickness, style) = if item.kind == ItemKind::Stem {
                        (w, 102)
                    } else {
                        (h, 164)
                    };
                    assert!(
                        (thickness - style * mag / 1024).abs() <= 1,
                        "{:?}",
                        item.kind
                    );
                }
                _ => {}
            }
        }
    }
}

#[test]
fn grace_ink_stays_between_the_bar_line_and_the_main_note() {
    for source in [
        r"{ c''1 \grace d''8 g''1 }",
        r"{ c''1 \grace fis''8 fis''1 }",
        r"{ c''1 \grace a''8 a''1 }",
        r"{ c''1 \grace { d''16 e''16 } c''1 }",
    ] {
        let list = engrave(source);
        let boxes = |grace| -> Vec<(i32, i32, i32, i32)> {
            items(&list, grace)
                .iter()
                .filter(|item| {
                    item.source.measure_ordinal() == Some(1) && item.kind != ItemKind::LedgerLine
                })
                .filter_map(|item| item.bbox(&list))
                .collect()
        };
        let (grace, main) = (boxes(true), boxes(false));
        let bar = bar_before(&list, heads(&list)[1].x);
        for a in &grace {
            assert!(a.0 >= bar, "{source}: {a:?} crosses the bar line at {bar}");
            for b in &main {
                let overlap = a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
                assert!(!overlap, "{source}: {a:?} overlaps {b:?}");
            }
        }
    }
}

#[test]
fn ordinary_chords_keep_their_geometry() {
    let graced = engrave(r"{ \time 2/4 \grace d''8 c''2 cis'''4. e''8 }");
    let plain = engrave(r"{ \time 2/4 c''2 cis'''4. e''8 }");
    let second = |list: &DisplayList| {
        let origin = heads(list)
            .iter()
            .find(|head| head.measure == 1)
            .map(|head| head.x)
            .unwrap();
        items(list, false)
            .iter()
            .filter(|item| item.source.measure_ordinal() == Some(1))
            .map(|item| {
                let (x0, y0, x1, y1) = item.bbox(list).unwrap();
                (x0 - origin, y0, x1 - origin, y1)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(second(&graced), second(&plain));
    for item in items(&graced, false) {
        match item.geometry {
            Geometry::Glyph { mag, .. } | Geometry::Path { mag, .. } => assert_eq!(mag, 1024),
            Geometry::Rect { w, .. } if item.kind == ItemKind::Stem => assert_eq!(w, 102),
            _ => {}
        }
    }
}
