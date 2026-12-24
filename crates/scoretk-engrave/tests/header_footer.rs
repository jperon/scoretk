// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of page headers and footers.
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

//! Page headers and footers (`headerfooterlayout.cpp`): page selection,
//! three columns, macros, witness footers and the reserved bottom space.

use scoretk_core::model::{
    ChordRest, Duration, Fraction, Measure, Part, Score, Segment, SegmentItem, SegmentType, Staff,
    Track,
};
use scoretk_engrave::display::{DisplayList, Geometry};
use scoretk_engrave::{EngraveOptions, Engraver, ItemKind, PageSpec, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};
use scoretk_smufl::{text_glyph, UPEM};

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read witness")
}

fn options() -> EngraveOptions {
    EngraveOptions {
        header_footer: true,
        ..EngraveOptions::default()
    }
}

/// One run of text below the bottom of the page content area, in ink
/// coordinates (1/1024 staff space).
struct InkRun {
    text: String,
    left: i32,
    right: i32,
    bottom: i32,
}

fn footer_chars(list: &DisplayList, spec: &PageSpec) -> Vec<(i32, i32, i32, i32, i32, char)> {
    let limit = spec.page_height - spec.margin_bottom;
    let mut chars = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Text {
            continue;
        }
        if let Geometry::Text {
            codepoint,
            x,
            y,
            size,
            bold,
            italic,
        } = item.geometry
        {
            let Some(character) = char::from_u32(u32::from(codepoint)) else {
                continue;
            };
            let (left, right, bottom) = match text_glyph(codepoint, bold, italic) {
                Some(glyph) => {
                    let scale = |value: i16| i32::from(value) * size / i32::from(UPEM);
                    (
                        x + scale(glyph.bbox[0]),
                        x + scale(glyph.bbox[2]),
                        y - scale(glyph.bbox[1]),
                    )
                }
                None => (x, x, y),
            };
            if bottom < limit - 4 * SP {
                continue;
            }
            chars.push((y, x, left, right, bottom, character));
        }
    }
    chars
}

fn ink_runs(list: &DisplayList, spec: &PageSpec) -> Vec<InkRun> {
    let mut chars = footer_chars(list, spec);
    chars.sort_by_key(|&(y, x, _, _, _, _)| (y, x));
    let mut runs: Vec<InkRun> = Vec::new();
    let mut last_x: Option<i32> = None;
    let mut last_y: Option<i32> = None;
    for (y, x, left, right, bottom, character) in chars {
        let new_run = match (last_x, last_y) {
            (Some(lx), Some(ly)) => y != ly || x < lx || x - lx > 2 * SP,
            _ => true,
        };
        if new_run {
            runs.push(InkRun {
                text: String::new(),
                left,
                right,
                bottom,
            });
        }
        if let Some(run) = runs.last_mut() {
            run.text.push(character);
            run.left = run.left.min(left);
            run.right = run.right.max(right);
            run.bottom = run.bottom.max(bottom);
        }
        last_x = Some(x);
        last_y = Some(y);
    }
    runs
}

fn raw_text(list: &DisplayList, spec: &PageSpec) -> String {
    let mut chars = footer_chars(list, spec);
    chars.sort_by_key(|&(_, x, _, _, _, _)| x);
    chars
        .into_iter()
        .map(|(_, _, _, _, _, character)| character)
        .collect()
}

#[test]
fn moonlight_page_numbers_are_at_the_bottom() {
    let score = witness(include_bytes!("../../../tests/corpus/v3/moonlight.mscx"));
    let engraver =
        Engraver::from_score_with_options(&score, &options()).expect("engrave moonlight");
    assert!(engraver.page_count() >= 5, "moonlight has at least 5 pages");
    // Page 1 has no page number (the legacy footer uses `$p`).
    assert!(raw_text(&engraver.page(0), engraver.spec()).is_empty());
    for page in 1..engraver.page_count() {
        // 0-based page 1 is page 2 (even): number at the left margin;
        // 0-based page 2 is page 3 (odd): number at the right margin.
        let runs = ink_runs(&engraver.page(page), engraver.spec());
        assert_eq!(runs.len(), 1, "one footer number on page {}", page + 1);
        assert_eq!(runs[0].text, (page + 1).to_string());
        let spec = engraver.spec();
        if page % 2 == 1 {
            assert!(
                runs[0].left - spec.margin_left < 2 * SP / 10,
                "even page number at the left margin: {:?}",
                (runs[0].left, spec.margin_left)
            );
        } else {
            let right = spec.margin_left + spec.printable_width;
            assert!(
                right - runs[0].right < 2 * SP / 10,
                "odd page number at the right margin: {:?}",
                (runs[0].right, right)
            );
        }
        // Offset y = 5 mm in the legacy style, under the content bottom.
        let offset = (5.0 / spec.spatium_mm * f64::from(SP)).round() as i32;
        let expected = spec.page_height - spec.margin_bottom + offset;
        assert!(
            (runs[0].bottom - expected).abs() <= SP / 10,
            "footer bottom {} vs {} on page {}",
            runs[0].bottom,
            expected,
            page + 1
        );
    }
}

#[test]
fn test_tbox_words_draws_the_copyright_and_page_numbers() {
    let score = witness(include_bytes!(
        "../../../tests/corpus/v3/testTboxWords1.mscx"
    ));
    let engraver = Engraver::from_score_with_options(&score, &options()).expect("engrave witness");
    let spec = engraver.spec();

    // Page 1: copyright centred, no page number.
    let runs = ink_runs(&engraver.page(0), spec);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "Copyright");
    let centre = (runs[0].left + runs[0].right) / 2;
    let page_centre = spec.margin_left + spec.printable_width / 2;
    assert!(
        (centre - page_centre).abs() <= SP / 2,
        "{centre} vs {page_centre}"
    );

    // Page 2: number on the left, copyright in the centre.
    let runs = ink_runs(&engraver.page(1), spec);
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert!(texts.contains(&"2"), "{texts:?}");
    assert!(texts.contains(&"Copyright"), "{texts:?}");
    let number = runs.iter().find(|run| run.text == "2").expect("number");
    assert!(number.left - spec.margin_left < 2 * SP / 10);

    // Page 3: number on the right, copyright in the centre.
    let runs = ink_runs(&engraver.page(2), spec);
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert!(texts.contains(&"3"), "{texts:?}");
    assert!(texts.contains(&"Copyright"), "{texts:?}");
    let number = runs.iter().find(|run| run.text == "3").expect("number");
    let right = spec.margin_left + spec.printable_width;
    assert!(right - number.right < 2 * SP / 10);
}

fn two_page_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let track = Track::new(staff, 0);
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::new(index as i64, 1), Fraction::ONE);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(segment);
        if index == 0 {
            measure.page_break = true;
        }
        score.add_measure(measure);
    }
    score.engraving.style.set_value("showHeader", "0");
    score.engraving.style.set_value("showFooter", "1");
    score.engraving.style.set_value("footerFirstPage", "1");
    score.engraving.style.set_value("footerOddEven", "1");
    score.engraving.style.set_value("oddFooterL", "");
    score.engraving.style.set_value("oddFooterC", "");
    score.engraving.style.set_value("oddFooterR", "");
    score.engraving.style.set_value("evenFooterL", "");
    score.engraving.style.set_value("evenFooterC", "");
    score.engraving.style.set_value("evenFooterR", "");
    // One size and face for every macro: the text reads as a single run.
    for (name, value) in [
        ("footerFontSize", "9"),
        ("footerFontStyle", "0"),
        ("pageNumberFontSize", "9"),
        ("pageNumberFontStyle", "0"),
        ("copyrightFontSize", "9"),
        ("copyrightFontStyle", "0"),
        ("footerOffset", "0,0"),
    ] {
        score.engraving.style.set_value(name, value);
    }
    score.metadata.copyright = "(c)".to_owned();
    score.metadata.creation_date = "2019-12-26".to_owned();
    score.metadata.work_title = "Titre".to_owned();
    score
}

#[test]
fn macros_cover_page_count_metadata_and_missing_values() {
    let mut score = two_page_score();
    let text = "$P/$n/$N/$c/$D/$$/$:workTitle:/$t/$f";
    score.engraving.style.set_value("oddFooterL", text);
    score.engraving.style.set_value("evenFooterL", text);
    let engraver = Engraver::from_score_with_options(&score, &options()).expect("engrave");
    assert_eq!(engraver.page_count(), 2);
    assert_eq!(
        raw_text(&engraver.page(0), engraver.spec()),
        "1/2/1/(c)/2019-12-26/$/Titre/$t/"
    );
    assert_eq!(
        raw_text(&engraver.page(1), engraver.spec()),
        "2/2/2/(c)/2019-12-26/$/Titre/$t/"
    );

    // `$C` is only on page 1; `$p` is only after page 1.
    let mut score = two_page_score();
    score.engraving.style.set_value("oddFooterC", "$C");
    score.engraving.style.set_value("evenFooterC", "$C");
    score.engraving.style.set_value("oddFooterL", "$p");
    score.engraving.style.set_value("evenFooterL", "$p");
    let engraver = Engraver::from_score_with_options(&score, &options()).expect("engrave");
    assert_eq!(raw_text(&engraver.page(0), engraver.spec()), "(c)");
    assert_eq!(raw_text(&engraver.page(1), engraver.spec()), "2");
}

fn two_system_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let track = Track::new(staff, 0);
    for index in 0..2 {
        let mut measure = Measure::new(index, Fraction::new(index as i64, 1), Fraction::ONE);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
        segment.set_element(
            track,
            SegmentItem::ChordRest(ChordRest::rest(Duration::whole())),
        );
        measure.add_segment(segment);
        if index == 0 {
            measure.line_break = true;
        }
        score.add_measure(measure);
    }
    score.engraving.style.set_value("enableVerticalSpread", "0");
    score.engraving.style.set_value("showHeader", "0");
    score.engraving.style.set_value("showFooter", "1");
    score.engraving.style.set_value("footerFirstPage", "1");
    score.engraving.style.set_value("oddFooterC", "$C");
    score.engraving.style.set_value("evenFooterC", "$C");
    score.metadata.copyright = "Copyright".to_owned();
    score
}

#[test]
fn the_footer_reservation_moves_a_system_to_the_next_page() {
    let score = two_system_score();
    let mut spec = PageSpec::from_score(&score);
    let plain = Engraver::new_with_options(&score, spec.clone(), &EngraveOptions::default())
        .expect("plain");
    assert_eq!(plain.page_count(), 1, "both systems fit without the footer");
    let first = plain.systems()[0].clone();
    let last = plain.systems().last().expect("a system");
    let clearance = last.min_bottom.max(spec.staff_lower_border);
    // Minimum packing (the measured gap is `minSystemDistance`): just enough
    // room for both systems, far less than the copyright footer extension
    // (9 pt text plus `staffHeaderFooterPadding`, 1 sp).
    let last_bottom = first.y + first.height + spec.min_system_distance + last.height + clearance;
    spec.page_height = last_bottom + spec.margin_bottom + 64;
    let plain = Engraver::new_with_options(&score, spec.clone(), &EngraveOptions::default())
        .expect("plain");
    assert_eq!(plain.page_count(), 1);
    let with_footer =
        Engraver::new_with_options(&score, spec.clone(), &options()).expect("with footer");
    assert_eq!(
        with_footer.page_count(),
        2,
        "the reserved footer height pushes the second system to page 2"
    );
    assert!(raw_text(&with_footer.page(0), with_footer.spec()).contains("Copyright"));
}

#[test]
fn header_and_footer_are_ignored_in_screen_mode() {
    let mut score = two_system_score();
    score.engraving.style.set_value("showHeader", "1");
    score.engraving.style.set_value("oddHeaderR", "Header");
    let spec = PageSpec::for_screen(800, 600);
    let engraver = Engraver::new_with_options(&score, spec, &options()).expect("screen");
    let spec = engraver.spec();
    let header_text = raw_text(&engraver.page(0), spec);
    assert!(!header_text.contains("Header"));
}
