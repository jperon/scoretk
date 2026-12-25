// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of the title-frame margins and credit anchors.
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

//! `TextLayout::layoutBaseTextBase1` (`textlayout.cpp:80-135`) places each
//! text of a `VBox` inside the frame's margins, with the style offset of the
//! subtitle; screen and host page sizes keep the historical layout.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Credit, CreditStyle, Duration, Fraction,
    Measure, Note, Part, RichText, Score, Segment, SegmentItem, SegmentType, Staff, Track,
    VerticalFrame, VerticalFrameKind,
};
use scoretk_engrave::display::{DisplayList, Geometry, ItemKind};
use scoretk_engrave::{EngraveOptions, Engraver, PageSpec, SP};

fn score_with(margins: f64, credits: &[(&str, CreditStyle)]) -> Score {
    let mut score = Score::new();
    score.engraving.style.show_measure_number = false;
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(staff, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    for (text, style) in credits {
        let mut credit = Credit::new(RichText::new(*text), style.clone());
        credit.page = 1;
        credit.vbox_height = 10.0;
        score.add_credit(credit);
    }
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 0,
        kind: VerticalFrameKind::Vertical,
        height: 10.0,
        left_margin: margins,
        right_margin: margins,
        top_margin: margins,
        bottom_margin: margins,
        credit_count: credits.len(),
        ..VerticalFrame::default()
    });
    score
}

/// Text runs of the page: grouped by baseline and horizontal proximity.
fn text_runs(list: &DisplayList) -> Vec<(String, [i32; 4])> {
    let mut glyphs: Vec<(i32, i32, char, [i32; 4])> = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Text {
            continue;
        }
        let Geometry::Text { codepoint, y, .. } = item.geometry else {
            continue;
        };
        let Some(character) = char::from_u32(u32::from(codepoint)) else {
            continue;
        };
        let Some((x0, y0, x1, y1)) = item.bbox(list) else {
            continue;
        };
        glyphs.push((y, x0, character, [x0, y0, x1, y1]));
    }
    glyphs.sort_by_key(|&(y, x, ..)| (y, x));
    let mut runs: Vec<(String, [i32; 4], i32)> = Vec::new();
    for (y, x, character, box_) in glyphs {
        let joins = runs
            .last()
            .is_some_and(|(_, last, baseline)| *baseline == y && x - last[2] <= 2 * SP);
        if joins {
            let (text, last, _) = runs.last_mut().expect("just checked");
            text.push(character);
            last[0] = last[0].min(box_[0]);
            last[1] = last[1].min(box_[1]);
            last[2] = last[2].max(box_[2]);
            last[3] = last[3].max(box_[3]);
        } else {
            runs.push((character.to_string(), box_, y));
        }
    }
    runs.into_iter()
        .map(|(text, box_, _)| (text, box_))
        .collect()
}

fn run_box(runs: &[(String, [i32; 4])], text: &str) -> [i32; 4] {
    runs.iter()
        .find(|(value, _)| value == text)
        .map_or_else(|| panic!("missing text {text:?} in {runs:?}"), |(_, b)| *b)
}

fn mm(spec: &PageSpec, value: f64) -> i32 {
    (value / spec.spatium_mm * SP as f64 + 0.5) as i32
}

#[test]
fn print_margins_move_the_credit_anchors() {
    let credits = [
        ("Title", CreditStyle::Title),
        ("Subtitle", CreditStyle::Subtitle),
        ("Composer", CreditStyle::Composer),
        ("Lyricist", CreditStyle::Lyricist),
    ];
    let plain = score_with(0.0, &credits);
    let marged = score_with(5.0, &credits);
    let plain_engraver = Engraver::from_score(&plain).expect("plain");
    let marged_engraver = Engraver::from_score(&marged).expect("marged");
    let plain_spec = plain_engraver.spec();
    let marged_spec = marged_engraver.spec();
    assert!(plain_spec.title_frame_margins.is_some());
    assert_eq!(
        marged_spec
            .title_frame_margins
            .map(|m| (m.left, m.right, m.top, m.bottom)),
        Some((5.0, 5.0, 5.0, 5.0))
    );
    let a = text_runs(&plain_engraver.page(0));
    let b = text_runs(&marged_engraver.page(0));
    let five = mm(marged_spec, 5.0);
    let ten = mm(marged_spec, 10.0);

    let (ta, tb) = (run_box(&a, "Title"), run_box(&b, "Title"));
    assert_eq!(tb[1] - ta[1], five, "title top moves down by topMargin");
    // Equal left and right margins leave a centred title's centre in place.
    assert!(
        (tb[0] - ta[0]).abs() <= 2,
        "centred title keeps its left edge"
    );
    assert!(
        (tb[2] - ta[2]).abs() <= 2,
        "centred title keeps its right edge"
    );

    let (sa, sb) = (run_box(&a, "Subtitle"), run_box(&b, "Subtitle"));
    assert_eq!(sb[1] - sa[1], five, "subtitle also moves down by topMargin");
    // The subtitle style anchor is 10 mm below the frame content top
    // (`styledef.cpp:850-851`).
    assert!(
        (sb[1] - (marged_spec.margin_top + five + ten)).abs() <= 2,
        "subtitle top {} vs content top + 10 mm {}",
        sb[1],
        marged_spec.margin_top + five + ten
    );

    let (ca, cb) = (run_box(&a, "Composer"), run_box(&b, "Composer"));
    assert!(
        (cb[2] - (ca[2] - five)).abs() <= 2,
        "composer right edge moves left by rightMargin: {} -> {}",
        ca[2],
        cb[2]
    );
    assert_eq!(cb[1] - ca[1], -five, "composer moves up by bottomMargin");

    let (la, lb) = (run_box(&a, "Lyricist"), run_box(&b, "Lyricist"));
    assert!(
        (lb[0] - (la[0] + five)).abs() <= 2,
        "lyricist left edge moves right by leftMargin"
    );
    assert_eq!(lb[1] - la[1], -five, "lyricist moves up by bottomMargin");
}

#[test]
fn subtitle_uses_the_style_offset_even_without_margins() {
    let score = score_with(
        0.0,
        &[
            ("Title", CreditStyle::Title),
            ("Subtitle", CreditStyle::Subtitle),
        ],
    );
    let engraver = Engraver::from_score(&score).expect("engrave");
    let spec = engraver.spec();
    let runs = text_runs(&engraver.page(0));
    let title = run_box(&runs, "Title");
    let subtitle = run_box(&runs, "Subtitle");
    assert!((title[1] - spec.margin_top).abs() <= 2);
    assert_eq!(
        subtitle[1] - spec.margin_top,
        mm(spec, 10.0),
        "subTitleOffset y = 10 mm (styledef.cpp:850-851)"
    );
}

#[test]
fn screen_and_host_sizes_ignore_the_frame_margins() {
    let credits = [
        ("Title", CreditStyle::Title),
        ("Subtitle", CreditStyle::Subtitle),
        ("Composer", CreditStyle::Composer),
        ("Lyricist", CreditStyle::Lyricist),
    ];
    let plain = score_with(0.0, &credits);
    let marged = score_with(5.0, &credits);
    let screen = PageSpec::for_screen_with_score(600, 800, &marged);
    assert!(screen.title_frame_margins.is_none());
    let a = Engraver::new(&plain, screen.clone()).expect("plain screen");
    let b = Engraver::new(&marged, screen).expect("marged screen");
    assert_eq!(a.page(0).items, b.page(0).items, "screen keeps its layout");

    let options = EngraveOptions {
        page_width_px: Some(800),
        page_height_px: Some(600),
        ..EngraveOptions::default()
    };
    let host_plain = PageSpec::from_score_with_options(&plain, &options);
    let host_marged = PageSpec::from_score_with_options(&marged, &options);
    assert!(host_marged.title_frame_margins.is_none());
    let a = Engraver::from_score_with_options(&plain, &options).expect("plain host");
    let b = Engraver::from_score_with_options(&marged, &options).expect("marged host");
    assert_eq!(
        a.page(0).items,
        b.page(0).items,
        "host page sizes keep their layout (spec coordinates {host_plain:?} / {host_marged:?})"
    );
}

#[test]
fn zero_margins_without_overlap_keep_the_previous_rendering() {
    let score = score_with(
        0.0,
        &[
            ("Title", CreditStyle::Title),
            ("Composer", CreditStyle::Composer),
            ("Lyricist", CreditStyle::Lyricist),
        ],
    );
    let paper = PageSpec::from_score(&score);
    assert!(paper.title_frame_margins.is_some());
    let old = PageSpec {
        title_frame_margins: None,
        ..paper.clone()
    };
    let a = Engraver::new(&score, old).expect("old").page(0);
    let b = Engraver::new(&score, paper).expect("paper").page(0);
    assert_eq!(a.items, b.items);
}

fn baseline_count(score: &Score, spec: PageSpec) -> usize {
    let list = Engraver::new(score, spec).expect("engrave").page(0);
    let mut baselines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Text)
        .filter_map(|item| match item.geometry {
            Geometry::Text { y, .. } => Some(y),
            _ => None,
        })
        .collect();
    baselines.sort_unstable();
    let mut count = 0;
    let mut last: Option<i32> = None;
    for y in baselines {
        if last.is_none_or(|previous| y - previous > SP / 2) {
            count += 1;
            last = Some(y);
        }
    }
    count
}

#[test]
fn paper_collision_stops_only_when_the_inks_really_overlap() {
    let score = score_with(
        0.0,
        &[("A", CreditStyle::Lyricist), ("B", CreditStyle::Composer)],
    );
    let base = PageSpec::from_score(&score);
    // Measure each glyph's ink span from the left and right printable edges.
    let wide = Engraver::new(&score, base.clone()).expect("wide");
    let spec = wide.spec();
    let runs = text_runs(&wide.page(0));
    let a = run_box(&runs, "A");
    let b = run_box(&runs, "B");
    let left = spec.margin_left;
    let right = spec.margin_left + spec.printable_width;
    let span_a = a[2] - left;
    let span_b = right - b[0];
    let gap = 500; // positive, but below half an em of the 10 pt text

    let touching = PageSpec {
        printable_width: span_a + span_b + gap,
        ..base.clone()
    };
    let overlap = PageSpec {
        printable_width: span_a + span_b - 100,
        ..base.clone()
    };
    assert_eq!(
        baseline_count(&score, touching.clone()),
        1,
        "a positive ink gap is not a collision on paper"
    );
    let old = PageSpec {
        title_frame_margins: None,
        ..touching
    };
    assert_eq!(
        baseline_count(&score, old),
        2,
        "the old clearance rule stacked that positive gap"
    );
    assert_eq!(
        baseline_count(&score, overlap),
        2,
        "real ink overlap still stacks the credits"
    );
}
