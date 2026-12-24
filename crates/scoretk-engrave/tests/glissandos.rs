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
//! Glissandos (`TLayout::layoutNoteAnchoredLine`,
//! `TDraw::draw(const GlissandoSegment*)`). The rules are those of the C++;
//! the ends against the heads and ledger lines, and the cut at a system
//! break, were also checked on MuseScore 4.7.4 SVG (`signe-arpeges`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Duration, DurationType, Fraction, Glissando, GlissandoType,
    LineStyle, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Spanner,
    SpannerAnchor, SpannerNotation, SpannerType, Staff, Track,
};
use scoretk_engrave::display::Geometry;
use scoretk_engrave::style::SP;
use scoretk_engrave::{DisplayList, Engraver, ItemKind};

type Box4 = (i32, i32, i32, i32);

/// 0.06 sp.
const EPS: i32 = SP * 6 / 100;

const C4: (u8, i8) = (60, 14);
const C5: (u8, i8) = (72, 14);
const CSHARP5: (u8, i8) = (73, 21);

const WAVY: GlissandoType = GlissandoType::Wavy;
const SOLID: GlissandoType = GlissandoType::Straight(LineStyle::Solid);

/// Two half notes in one measure, or a whole note in each of two measures
/// broken by a system break.
fn score(pitches: [(u8, i8); 2], broken: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Flute", "Fl."));
    score.add_staff_with(part, Staff::new(part));
    let (length, duration) = if broken {
        (Fraction::new(1, 1), DurationType::Whole)
    } else {
        (Fraction::new(1, 2), DurationType::Half)
    };
    let mut measure = Measure::new(0, Fraction::new(0, 1), Fraction::new(1, 1));
    for (index, pitch) in pitches.into_iter().enumerate() {
        let tick = Fraction::new(length.numerator() * index as i64, length.denominator());
        if broken && index == 1 {
            measure.line_break = true;
            score.add_measure(measure);
            measure = Measure::new(1, tick, Fraction::new(1, 1));
        }
        let mut chord = Chord::default();
        chord
            .notes
            .push(score.add_note(Note::new(pitch.0, pitch.1)));
        let mut rest = ChordRest::chord(Duration::new(duration));
        rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn with(mut score: Score, glissando: Glissando, broken: bool) -> Score {
    let end = if broken {
        Fraction::new(1, 1)
    } else {
        Fraction::new(1, 2)
    };
    let mut spanner = Spanner::new(
        SpannerType::Glissando,
        SpannerAnchor::new(Fraction::new(0, 1), Track::from_raw(0)),
        SpannerAnchor::new(end, Track::from_raw(0)),
    );
    spanner.notation = Some(SpannerNotation::Glissando(glissando));
    score.add_spanner(spanner);
    score
}

fn page(score: &Score) -> DisplayList {
    Engraver::from_score(score).expect("engrave").page(0)
}

fn glissando(pitches: [(u8, i8); 2], glissando: Glissando, broken: bool) -> DisplayList {
    page(&with(score(pitches, broken), glissando, broken))
}

fn untexted(kind: GlissandoType) -> Glissando {
    let mut glissando = Glissando::new(kind);
    glissando.show_text = false;
    glissando
}

fn bounds(page: &DisplayList, kind: ItemKind) -> Vec<Box4> {
    let mut boxes: Vec<Box4> = page
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(page))
        .collect();
    boxes.sort_unstable();
    boxes
}

/// The straight segments, as `(x1, y1, x2, y2, thickness)` of their middle.
fn lines(page: &DisplayList) -> Vec<(i32, i32, i32, i32, i32)> {
    page.items
        .iter()
        .filter(|item| item.kind == ItemKind::GlissandoSegment)
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } => Some((x1, y1 + width / 2, x2, y2 + width / 2, width)),
            _ => None,
        })
        .collect()
}

fn near(value: i32, expected: i32) {
    assert!((value - expected).abs() <= EPS, "{value} != {expected}");
}

/// Left, right and vertical centre of the two heads.
fn heads(page: &DisplayList) -> [(i32, i32, i32); 2] {
    let heads: Vec<_> = bounds(page, ItemKind::Notehead)
        .iter()
        .map(|b| (b.0, b.2, (b.1 + b.3) / 2))
        .collect();
    heads.try_into().expect("two heads")
}

/// Height of the line joining the two head centres at `x`.
fn on_centres(page: &DisplayList, x: i32) -> i32 {
    let [a, b] = heads(page);
    let (ax, bx) = ((a.0 + a.1) / 2, (b.0 + b.1) / 2);
    a.2 + (i64::from(b.2 - a.2) * i64::from(x - ax) / i64::from(bx - ax)) as i32
}

#[test]
fn a_straight_line_is_cut_a_quarter_space_from_each_chord() {
    // C4 has a ledger line, which reaches further than its head.
    let page = glissando([C4, C5], untexted(SOLID), false);
    let lines = lines(&page);
    assert_eq!(lines.len(), 1);
    let (x1, y1, x2, y2, _) = lines[0];
    let ledger = bounds(&page, ItemKind::LedgerLine)[0];
    assert!(ledger.2 > heads(&page)[0].1);
    near(x1, ledger.2 + SP / 4);
    near(x2, heads(&page)[1].0 - SP / 4);
    near(y1, on_centres(&page, x1));
    near(y2, on_centres(&page, x2));
}

#[test]
fn notes_on_one_line_slant_it_by_a_quarter_space() {
    let page = glissando([C5, CSHARP5], untexted(SOLID), false);
    let (x1, y1, x2, y2, _) = lines(&page)[0];
    let [a, b] = heads(&page);
    assert_eq!(a.2, b.2);
    let centres = (b.0 + b.1) / 2 - (a.0 + a.1) / 2;
    let slope = |x: i32| a.2 + SP / 4 - (x - (a.0 + a.1) / 2) * (SP / 2) / centres;
    near(y1, slope(x1));
    near(y2, slope(x2));
}

#[test]
fn a_dashed_line_spreads_its_dashes_from_end_to_end() {
    let solid = glissando([C4, C5], untexted(SOLID), false);
    let dashed = glissando(
        [C4, C5],
        untexted(GlissandoType::Straight(LineStyle::Dashed)),
        false,
    );
    let (whole, dashes) = (lines(&solid)[0], lines(&dashed));
    assert!(dashes.len() > 1);
    near(dashes[0].0, whole.0);
    near(dashes[dashes.len() - 1].2, whole.2);
}

#[test]
fn a_wavy_line_is_filled_with_whole_wiggles() {
    let straight = glissando([C4, C5], untexted(SOLID), false);
    let wavy = glissando([C4, C5], untexted(WAVY), false);
    let (x1, y1, x2, y2, _) = lines(&straight)[0];
    let wiggle = scoretk_smufl::glyph("wiggleTrill").expect("glyph");
    let advance = scoretk_smufl::units_to_fixed(wiggle.advance);
    let length = f64::from(x2 - x1).hypot(f64::from(y2 - y1)) as i32;
    let count = bounds(&wavy, ItemKind::GlissandoSegment).len();
    assert_eq!(count, (length / advance) as usize);
}

#[test]
fn the_text_is_drawn_above_the_line() {
    // A system break stretches the measure enough for the text.
    let page = glissando([C4, C5], Glissando::new(SOLID), true);
    let plain = glissando([C4, C5], untexted(SOLID), true);
    let count = |page: &DisplayList| bounds(page, ItemKind::GlissandoSegment).len();
    // "gliss." on the segment long enough to hold it.
    assert!(count(&page) >= count(&plain) + "gliss.".len());
    let mut other = Glissando::new(SOLID);
    other.text = "port.".into();
    assert_ne!(count(&glissando([C4, C5], other, true)), count(&page));
}

#[test]
fn a_text_longer_than_the_line_is_left_out() {
    let mut long = Glissando::new(SOLID);
    long.text = "a very very long text that no line of this page holds".repeat(4);
    let page = glissando([C4, C5], long, false);
    assert_eq!(bounds(&page, ItemKind::GlissandoSegment).len(), 1);
}

#[test]
fn a_system_break_cuts_it_in_two() {
    let page = glissando([C4, C5], untexted(SOLID), true);
    let lines = lines(&page);
    assert_eq!(lines.len(), 2);
    // By system, the lower one second.
    let mut by_system = heads(&page);
    by_system.sort_unstable_by_key(|head| head.2);
    let [first, second] = by_system;
    let (start, end) = (lines[0], lines[1]);
    // The first segment leaves the first chord and stops short of the
    // barline; the second starts left of the second note.
    assert!(start.0 > first.1 && start.2 > second.1);
    assert!(end.0 < end.2);
    near(end.2, second.0 - SP / 4);
    // Both climb, sharing the rise.
    assert!(start.3 < start.1 && end.3 < end.1);
}

#[test]
fn an_invisible_glissando_changes_nothing() {
    let mut hidden = Glissando::new(SOLID);
    hidden.visible = false;
    let plain = page(&score([C4, C5], false));
    assert_eq!(glissando([C4, C5], hidden, false).items, plain.items);
    assert!(bounds(&plain, ItemKind::GlissandoSegment).is_empty());
}

#[test]
fn a_small_staff_thins_the_line() {
    let thickness = |small: bool| {
        let mut score = with(score([C4, C5], false), untexted(SOLID), false);
        score.staves[0].small = small;
        lines(&page(&score))[0].4
    };
    assert!(thickness(true) < thickness(false));
}
