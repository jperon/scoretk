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

//! Falls, doits, plops and scoops (`TLayout::layoutChordLine`,
//! `tlayout.cpp:1511-1612`, `TDraw::draw(const ChordLine*)`,
//! `tdraw.cpp:1161-1179`). Reference coordinates were read from the MuseScore
//! 4.7.4 SVG of a synthetic four-sign score.

use scoretk_core::model::{
    Chord, ChordLineType, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Measure,
    Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind};

type Box4 = (i32, i32, i32, i32);

/// 0.05 sp.
const EPS: i32 = SP / 20;

type ChordSpec = (Vec<(u8, i8)>, DurationType, u8, Option<ChordLineType>);

fn score(measures: &[Vec<ChordSpec>]) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let mut tick = Fraction::new(0, 1);
    for (index, chords) in measures.iter().enumerate() {
        let start = tick;
        let mut measure = Measure::new(index, start, Fraction::new(1, 1));
        let mut local = Fraction::new(0, 1);
        for (pitches, kind, dots, chord_line) in chords {
            let mut chord = Chord {
                chord_line: *chord_line,
                ..Chord::default()
            };
            for &(pitch, tpc) in pitches {
                chord.notes.push(score.add_note(Note::new(pitch, tpc)));
            }
            let mut rest = ChordRest::chord(Duration::with_dots(*kind, *dots));
            rest.kind = ChordRestKind::Chord(chord);
            let mut segment = Segment::new(SegmentType::ChordRest, start + local, 1);
            segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
            measure.add_segment(segment);
            local += kind.ticks() * Fraction::from_integer(*dots as i64 + 1);
        }
        tick = start + Fraction::new(1, 1);
        score.add_measure(measure);
    }
    score
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    page.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect()
}

fn top_line(page: &DisplayList) -> i32 {
    bounds(page, ItemKind::StaffLine)
        .iter()
        .map(|b| (b.1 + b.3) / 2)
        .min()
        .expect("staff")
}

fn near(value: i32, expected: i32, label: &str) {
    assert!(
        (value - expected).abs() <= EPS,
        "{label}: {value} != {expected} (diff {})",
        value - expected
    );
}

type Point = (i32, i32);
type Stroke = (Point, Point, Point, Point, i32);

/// The single chord line of a one-note page, as `(start, c1, c2, end, width)`.
fn chord_line(page: &DisplayList) -> Stroke {
    let items: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::ChordLine)
        .collect();
    assert_eq!(items.len(), 1, "one chord line");
    match items[0].geometry {
        Geometry::Stroke {
            start,
            c1,
            c2,
            end,
            width,
        } => (start, c1, c2, end, width),
        geometry => panic!("a chord line is a stroke, got {geometry:?}"),
    }
}

fn head(page: &DisplayList) -> Box4 {
    bounds(page, ItemKind::Notehead)[0]
}

fn sign_score(kind: ChordLineType) -> Score {
    score(&[vec![(vec![(71, 19)], DurationType::Quarter, 0, Some(kind))]])
}

#[test]
fn the_four_curves_start_beside_the_head_and_bend_their_own_way() {
    // B4: middle line, 2 sp below the top line.
    let fall = page(&sign_score(ChordLineType::Fall));
    let top = top_line(&fall);
    let note_y = top + 4 * (SP / 2);
    let h = head(&fall);
    let (start, c1, c2, end, width) = chord_line(&fall);
    near(h.2 - h.0, 1331, "head width");
    near(start.0, h.2 + 338, "fall start x");
    near(start.1, note_y + 256, "fall start y");
    near(end.0 - start.0, 1229, "fall dx");
    near(end.1 - start.1, SP, "fall dy");
    near(c1.0 - start.0, 614, "fall c1 x");
    near(c1.1, start.1, "fall c1 y");
    near(c2.0, end.0, "fall c2 x");
    near(c2.1 - start.1, 512, "fall c2 y");
    assert_eq!(width, 164);

    let doit = page(&sign_score(ChordLineType::Doit));
    let h = head(&doit);
    let (start, c1, c2, end, _) = chord_line(&doit);
    near(start.0, h.2 + 338, "doit start x");
    near(start.1, note_y - 256, "doit start y");
    near(end.0 - start.0, 1229, "doit dx");
    near(end.1 - start.1, -SP, "doit dy");
    near(c1.0 - start.0, 614, "doit c1 x");
    near(c1.1, start.1, "doit c1 y");
    near(c2.0, end.0, "doit c2 x");
    near(c2.1 - start.1, -512, "doit c2 y");

    let plop = page(&sign_score(ChordLineType::Plop));
    let h = head(&plop);
    let (start, c1, c2, end, _) = chord_line(&plop);
    near(start.0, h.0 - 338, "plop start x");
    near(start.1, note_y - 256, "plop start y");
    near(end.0 - start.0, -1229, "plop dx");
    near(end.1 - start.1, -SP, "plop dy");
    near(c1.0, start.0, "plop c1 x");
    near(c1.1 - start.1, -512, "plop c1 y");
    near(c2.0 - start.0, -614, "plop c2 x");
    near(c2.1, end.1, "plop c2 y");

    let scoop = page(&sign_score(ChordLineType::Scoop));
    let h = head(&scoop);
    let (start, c1, c2, end, _) = chord_line(&scoop);
    near(start.0, h.0 - 338, "scoop start x");
    near(start.1, note_y + 256, "scoop start y");
    near(end.0 - start.0, -1229, "scoop dx");
    near(end.1 - start.1, SP, "scoop dy");
    near(c1.0, start.0, "scoop c1 x");
    near(c1.1 - start.1, 512, "scoop c1 y");
    near(c2.0 - start.0, -614, "scoop c2 x");
    near(c2.1, end.1, "scoop c2 y");
}

#[test]
fn a_chord_line_anchors_on_the_top_note_and_clears_its_ledger_line() {
    // C4 (ledger line below the staff) and E4 (bottom line): the top note is
    // E4, whose fall must clear C4's ledger line, extending 0.33 sp right of
    // the head (`tlayout.cpp:1573-1612`).
    let page = page(&score(&[vec![(
        vec![(60, 14), (64, 18)],
        DurationType::Quarter,
        0,
        Some(ChordLineType::Fall),
    )]]));
    let heads = bounds(&page, ItemKind::Notehead);
    let e4 = *heads.iter().min_by_key(|b| b.1).expect("top head");
    let ledger = bounds(&page, ItemKind::LedgerLine)[0];
    let (start, _, _, _, _) = chord_line(&page);
    near(start.0, ledger.2 + 338, "right of the ledger line");
    assert!(
        start.0 > e4.2 + 338,
        "the ledger line reaches past the head"
    );
    let top = top_line(&page);
    let e4_y = top + 8 * (SP / 2);
    near(start.1, e4_y + 256, "anchored on the top note E4");
}

#[test]
fn a_right_chord_line_starts_after_the_dots() {
    let page = page(&score(&[vec![(
        vec![(71, 19)],
        DurationType::Quarter,
        1,
        Some(ChordLineType::Fall),
    )]]));
    let dot = bounds(&page, ItemKind::Dot)[0];
    let (start, _, _, _, _) = chord_line(&page);
    near(start.0, dot.2 + 338, "gap after the dot");
}

#[test]
fn a_left_chord_line_stays_left_of_the_dots() {
    let page = page(&score(&[vec![(
        vec![(71, 19)],
        DurationType::Quarter,
        1,
        Some(ChordLineType::Plop),
    )]]));
    let h = head(&page);
    let dot = bounds(&page, ItemKind::Dot)[0];
    let (start, _, _, _, _) = chord_line(&page);
    near(start.0, h.0 - 338, "left of the head");
    assert!(start.0 < dot.0);
}

#[test]
fn a_chord_line_reserves_its_room_in_the_spacing() {
    // A chord line to the right pushes the following sixteenth; one to the
    // left moves the first chord away from the header/bar line
    // (`chordlayout.cpp:299-310`; `horizontalspacing.cpp:1250-1270`).
    let x = |page: &DisplayList| {
        let mut xs: Vec<i32> = bounds(page, ItemKind::Notehead)
            .iter()
            .map(|b| b.0)
            .collect();
        xs.sort_unstable();
        xs
    };
    let narrow = |mut score: Score| {
        score.engraving.style.page_printable_width_in = 30.0 / 25.4;
        score
    };
    let plain = page(&narrow(score(&[vec![
        (vec![(71, 19)], DurationType::Sixteenth, 0, None),
        (vec![(71, 19)], DurationType::Sixteenth, 0, None),
    ]])));
    let with_fall = page(&narrow(score(&[vec![
        (
            vec![(71, 19)],
            DurationType::Sixteenth,
            0,
            Some(ChordLineType::Fall),
        ),
        (vec![(71, 19)], DurationType::Sixteenth, 0, None),
    ]])));
    assert!(
        x(&with_fall)[1] > x(&plain)[1] + SP / 4,
        "fall: {:?} vs {:?}",
        x(&plain),
        x(&with_fall)
    );

    let plain = page(&score(&[vec![
        (vec![(71, 19)], DurationType::Quarter, 0, None),
        (vec![(71, 19)], DurationType::Quarter, 0, None),
    ]]));
    let with_plop = page(&score(&[vec![
        (
            vec![(71, 19)],
            DurationType::Quarter,
            0,
            Some(ChordLineType::Plop),
        ),
        (vec![(71, 19)], DurationType::Quarter, 0, None),
    ]]));
    assert!(
        x(&with_plop)[0] > x(&plain)[0] + SP / 2,
        "plop: {:?} vs {:?}",
        x(&plain),
        x(&with_plop)
    );
}

#[test]
fn a_score_without_a_chord_line_draws_none() {
    let plain = page(&score(&[vec![(
        vec![(71, 19)],
        DurationType::Quarter,
        0,
        None,
    )]]));
    assert_eq!(plain.count(ItemKind::ChordLine), 0);
}
