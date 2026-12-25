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

//! A start repeat opening a system sits after the header, with the
//! `HorizontalSpacing` header exceptions (`horizontalspacing.cpp:1348-1362`);
//! the reservation of the first note and the drawn bar line use the same
//! left edge. Mid-system repeats and measures without repeats are unchanged.

use scoretk_core::model::{
    BarLineType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Key, KeySig,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Slur, Spanner, SpannerAnchor,
    SpannerNotation, SpannerType, Staff, TimeSig, Track,
};
use scoretk_engrave::style::{
    BARLINE_SEPARATION, REPEAT_DOT_SEPARATION, SP, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

fn header(measure: &mut Measure, key: Option<Key>, with_time: bool) {
    let mut clef = Segment::new(SegmentType::HeaderClef, measure.start_tick, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    if let Some(key) = key {
        let mut seg = Segment::new(SegmentType::KeySig, measure.start_tick, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
        measure.add_segment(seg);
    }
    if with_time {
        let mut seg = Segment::new(SegmentType::TimeSig, measure.start_tick, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
        measure.add_segment(seg);
    }
}

fn note_measure(
    score: &mut Score,
    number: usize,
    key: Option<Key>,
    with_time: bool,
    start_repeat: bool,
) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::new(1, 1));
    header(&mut measure, key, with_time);
    let mut chord = Chord::default();
    let note = score.add_note(Note::new(60, 14));
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::whole());
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, measure.start_tick, 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    measure.add_segment(seg);
    if start_repeat {
        measure.start_bar_line = BarLineType::StartRepeat;
    }
    measure
}

fn new_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    score
}

fn engrave(score: &Score) -> (Engraver, DisplayList) {
    let spec = PageSpec::from_score(score);
    let engraver = Engraver::new(score, spec).expect("engrave");
    let page = engraver.page(0);
    (engraver, page)
}

fn thick_lefts(list: &DisplayList) -> Vec<i32> {
    let mut xs: Vec<i32> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. }
                if item.kind == ItemKind::BarLine && w == THICK_BARLINE_WIDTH =>
            {
                Some(x)
            }
            _ => None,
        })
        .collect();
    xs.sort_unstable();
    xs
}

fn first_note_x(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .map(|(x, _, _, _)| x)
        .min()
        .expect("notehead")
}

fn first_note_after(list: &DisplayList, left: i32) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(list))
        .map(|(x, _, _, _)| x)
        .filter(|&x| x > left)
        .min()
        .expect("notehead after bar")
}

fn style_gap(style: &scoretk_core::model::StyleSettings, time_sig: bool) -> i32 {
    let fixed = |value: f64| (value * SP as f64).round() as i32;
    let dist = if time_sig {
        fixed(style.system_header_time_sig_distance_sp)
    } else {
        fixed(style.system_header_distance_sp)
    };
    let thick = fixed(style.end_bar_width_sp);
    let gap = fixed(style.end_bar_distance_sp);
    (dist - (thick + gap)).max(3 * SP / 2)
}

fn repeat_bar_width() -> i32 {
    let dot = scoretk_smufl::glyph("repeatDot").expect("repeatDot");
    THICK_BARLINE_WIDTH
        + THIN_BARLINE_WIDTH
        + BARLINE_SEPARATION
        + REPEAT_DOT_SEPARATION
        + scoretk_smufl::units_to_fixed(dot.bbox[2] - dot.bbox[0])
}

fn near(actual: i32, expected: i32, what: &str) {
    assert!(
        (actual - expected).abs() <= SP / 10,
        "{what}: got {actual}, expected {expected} ({} sp)",
        (actual - expected) as f64 / SP as f64
    );
}

#[test]
fn start_repeat_after_a_time_signature_header() {
    let mut score = new_score();
    let measure = note_measure(&mut score, 0, None, true, true);
    score.add_measure(measure);
    let (_, list) = engrave(&score);
    let style = &score.engraving.style;

    let thick = thick_lefts(&list)[0];
    let time_sig_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, right, _)| right)
        .max()
        .expect("time signature");
    // The atom header edge uses the glyph width; the display bbox adds the
    // small left side bearing of `timeSig4`, hence the 0.1 sp tolerance.
    near(
        thick - time_sig_right,
        style_gap(style, true),
        "thick bar line after time signature",
    );
    // The first note reserves the full repeat bar width plus barNoteDistance.
    let note = first_note_x(&list);
    let bar_note = (style.bar_note_distance_sp * SP as f64) as i32;
    near(
        note - thick,
        repeat_bar_width() + bar_note,
        "first note after start repeat",
    );
}

#[test]
fn later_system_starting_with_a_repeat_uses_generated_clef_header() {
    let mut score = new_score();
    let mut first = note_measure(&mut score, 0, None, true, false);
    first.line_break = true;
    let second = note_measure(&mut score, 1, None, false, true);
    score.add_measure(first);
    score.add_measure(second);
    let (engraver, list) = engrave(&score);
    let style = &score.engraving.style;

    let atom = &engraver.atoms(0)[1];
    let clef = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::Clef { .. }))
        .expect("generated clef");
    let glyph = scoretk_smufl::glyph("gClef").expect("gClef");
    let header_right = clef.x + scoretk_smufl::units_to_fixed(glyph.bbox[2] - glyph.bbox[0]);
    let first_chord = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::Chord))
        .expect("chord");
    let bar_note = (style.bar_note_distance_sp * SP as f64) as i32;
    let bar_left = first_chord.x - repeat_bar_width() - bar_note;
    near(
        bar_left - header_right,
        style_gap(style, false),
        "thick bar line after generated clef header",
    );
    // The drawn repeat bar line is on the same edge as the reserved first
    // note on the second system.
    let system_y = engraver.systems()[1].y;
    let thick = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, .. }
                if item.kind == ItemKind::BarLine
                    && w == THICK_BARLINE_WIDTH
                    && (y - system_y).abs() < 6 * SP =>
            {
                Some(x)
            }
            _ => None,
        })
        .min()
        .expect("second-system repeat thick stroke");
    let note = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list).map(|(x, top, _, bottom)| (x, top, bottom)))
        .filter(|&(_, top, bottom)| top < system_y + 6 * SP && bottom > system_y - 2 * SP)
        .map(|(x, _, _)| x)
        .min()
        .expect("second-system note");
    near(
        note - thick,
        repeat_bar_width() + bar_note,
        "drawn note after drawn repeat bar",
    );
}

#[test]
fn later_system_starting_with_a_repeat_uses_generated_key_header() {
    let mut score = new_score();
    let mut first = note_measure(&mut score, 0, Some(Key::G), true, false);
    first.line_break = true;
    let second = note_measure(&mut score, 1, Some(Key::G), false, true);
    score.add_measure(first);
    score.add_measure(second);
    let (engraver, _) = engrave(&score);
    let style = &score.engraving.style;
    let atom = &engraver.atoms(0)[1];
    let key = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::KeySig { .. }))
        .expect("generated key signature");
    let glyph = scoretk_smufl::glyph("accidentalSharp").expect("sharp");
    // The key signature segment's shape right edge is the last glyph's bbox
    // right (`TLayout::layoutKeySig`, `tlayout.cpp:3599-3606`); there is no
    // trailing `keysigAccidentalDistance` after the run. The previous
    // expectation added it, which overstated the header edge by 0.3 sp.
    let key_width = scoretk_smufl::units_to_fixed(glyph.bbox[2] - glyph.bbox[0]);
    let header_right = key.x + key_width;
    let first_chord = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::Chord))
        .expect("chord");
    let bar_left =
        first_chord.x - repeat_bar_width() - (style.bar_note_distance_sp * SP as f64) as i32;
    near(
        bar_left - header_right,
        style_gap(style, false),
        "thick bar line after generated key header",
    );
}

#[test]
fn mid_system_repeat_keeps_its_spacing() {
    let mut score = new_score();
    let first = note_measure(&mut score, 0, None, true, false);
    let second = note_measure(&mut score, 1, None, false, true);
    score.add_measure(first);
    score.add_measure(second);
    let (_, list) = engrave(&score);
    let style = &score.engraving.style;
    let thick = thick_lefts(&list)[0];
    let note = first_note_after(&list, thick);
    let bar_note = (style.bar_note_distance_sp * SP as f64) as i32;
    near(
        note - thick,
        repeat_bar_width() + bar_note,
        "mid-system repeat spacing",
    );
}

#[test]
fn opening_measure_without_repeat_keeps_its_note_position() {
    let mut score = new_score();
    let first = note_measure(&mut score, 0, None, true, false);
    score.add_measure(first);
    let (_, list) = engrave(&score);
    let style = &score.engraving.style;
    assert!(thick_lefts(&list).len() <= 1, "only the final bar is thick");
    let time_sig_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, right, _)| right)
        .max()
        .expect("time signature");
    let note = first_note_x(&list);
    let distance = (style.system_header_time_sig_distance_sp * SP as f64) as i32;
    near(
        note - time_sig_right,
        distance,
        "first note after a plain time-signature header",
    );
}

#[test]
fn style_values_drive_the_header_gap() {
    let mut score = new_score();
    let measure = note_measure(&mut score, 0, None, true, true);
    score.add_measure(measure);
    score.engraving.style.system_header_time_sig_distance_sp = 3.0;
    score.engraving.style.end_bar_width_sp = 0.4;
    score.engraving.style.end_bar_distance_sp = 0.2;
    let (_, list) = engrave(&score);
    let style = &score.engraving.style;
    // The strokes are as wide as the style says (`tdraw.cpp:803-813`), so the
    // thick one is not `THICK_BARLINE_WIDTH` wide here.
    let width = (style.end_bar_width_sp * SP as f64).round() as i32;
    let thick = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } if item.kind == ItemKind::BarLine && w == width => Some(x),
            _ => None,
        })
        .min()
        .expect("thick stroke");
    let time_sig_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, right, _)| right)
        .max()
        .expect("time signature");
    near(
        thick - time_sig_right,
        style_gap(style, true),
        "style-driven gap",
    );
}

#[test]
fn a_slur_reentering_after_a_system_start_repeat_starts_right_of_the_bar() {
    let mut score = new_score();
    let first_note = score.add_note(Note::new(64, 18));
    let second_note = score.add_note(Note::new(64, 18));
    let track = Track::from_raw(0);
    for (index, note) in [(0usize, first_note), (1usize, second_note)] {
        let start = Fraction::new(index as i64, 1);
        let mut measure = Measure::new(index, start, Fraction::new(1, 1));
        if index == 0 {
            measure.line_break = true;
            header(&mut measure, Some(Key::E), false);
        } else {
            measure.start_bar_line = BarLineType::StartRepeat;
        }
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::whole());
        cr.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, start, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
        score.add_measure(measure);
    }
    let mut slur = Spanner::new(
        SpannerType::Slur,
        SpannerAnchor::new(Fraction::ZERO, track),
        SpannerAnchor::new(Fraction::new(1, 1), track),
    );
    slur.notation = Some(SpannerNotation::Slur(Slur {
        placement: None,
        visible: true,
    }));
    score.add_spanner(slur);

    let (_, list) = engrave(&score);
    let first_note_x = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead && item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list))
        .map(|(x, _, _, _)| x)
        .min()
        .expect("notehead on the repeated system");
    // Right edge of all repeat ink (thick, thin, dots) on the second system.
    let repeat_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine && item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list))
        .filter(|(_, _, right, _)| *right < first_note_x)
        .map(|(_, _, right, _)| right)
        .max()
        .expect("repeat bar on the second system");
    let slur_start = list
        .items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Curve(path)
                if item.kind == ItemKind::Slur && item.source.system_index() == Some(1) =>
            {
                Some(path.start.0)
            }
            _ => None,
        })
        .expect("slur segment on the second system");
    assert!(
        (slur_start - (repeat_right + SP / 4)).abs() <= 4,
        "slur start {slur_start} vs repeat right {repeat_right} + 0.25 sp"
    );
}

fn system_thick_left(list: &DisplayList, system_y: i32) -> i32 {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, y, w, .. }
                if item.kind == ItemKind::BarLine
                    && w == THICK_BARLINE_WIDTH
                    && (y - system_y).abs() < 6 * SP =>
            {
                Some(x)
            }
            _ => None,
        })
        .min()
        .expect("repeat thick stroke")
}

fn chord_x(engraver: &Engraver, measure: usize) -> i32 {
    engraver.atoms(0)[measure]
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::Chord))
        .expect("chord")
        .x
}

#[test]
fn later_system_changed_key_and_repeat_keep_the_repeat_bar_spacing() {
    let mut score = new_score();
    let mut first = note_measure(&mut score, 0, Some(Key::C), true, false);
    first.line_break = true;
    let second = note_measure(&mut score, 1, Some(Key::D), false, true);
    score.add_measure(first);
    score.add_measure(second);
    let (engraver, list) = engrave(&score);
    let style = &score.engraving.style;

    let atom = &engraver.atoms(0)[1];
    let key = atom
        .events
        .iter()
        .find_map(|event| match event.kind {
            scoretk_engrave::AtomKind::KeySig { fifths, .. } => Some(fifths),
            _ => None,
        })
        .expect("generated key signature");
    assert_eq!(key, 2, "D major system header");

    let system_y = engraver.systems()[1].y;
    let thick = system_thick_left(&list, system_y);
    // The key signature's right ink edge is the right edge of the header.
    let key_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Accidental && item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, right, _)| right)
        .filter(|&right| right < thick)
        .max()
        .expect("drawn key signature");
    near(
        thick - key_right,
        style_gap(style, false),
        "thick bar line after changed key header",
    );
    let note = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead && item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list))
        .map(|(x, _, _, _)| x)
        .min()
        .expect("second-system note");
    let bar_note = (style.bar_note_distance_sp * SP as f64) as i32;
    near(
        note - thick,
        repeat_bar_width() + bar_note,
        "first note after changed key and repeat",
    );
}

#[test]
fn later_system_key_and_time_header_keeps_the_time_signature_in_the_key_place() {
    let build = |with_key: bool| {
        let mut score = new_score();
        let mut first = note_measure(&mut score, 0, Some(Key::D), false, false);
        first.line_break = true;
        let second = note_measure(&mut score, 1, with_key.then_some(Key::D), true, true);
        score.add_measure(first);
        score.add_measure(second);
        let (engraver, list) = engrave(&score);
        (score, engraver, list)
    };
    let (score_key, engraver_key, list_key) = build(true);
    let (_, engraver_nokey, _) = build(false);
    let style = &score_key.engraving.style;
    let fixed = |value: f64| (value * SP as f64).round() as i32;

    let atom = &engraver_key.atoms(0)[1];
    let key = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::KeySig { .. }))
        .expect("generated key signature");
    let time = atom
        .events
        .iter()
        .find(|event| matches!(event.kind, scoretk_engrave::AtomKind::TimeSig { .. }))
        .expect("time signature after the header key");
    assert!(time.x > key.x, "time signature follows the generated key");
    // The removed key signature gives its place to the time signature; the
    // time signature → chord gap is unchanged, so only the left margin
    // difference separates this chord from a measure without a written key.
    let key_left = fixed(style.keysig_left_margin_sp);
    let time_left = fixed(style.timesig_left_margin_sp);
    assert_eq!(
        chord_x(&engraver_nokey, 1) - chord_x(&engraver_key, 1),
        time_left - key_left
    );

    let system_y = engraver_key.systems()[1].y;
    let thick = system_thick_left(&list_key, system_y);
    let time_right = list_key
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig && item.source.system_index() == Some(1))
        .filter_map(|item| item.bbox(&list_key))
        .map(|(_, _, right, _)| right)
        .max()
        .expect("drawn time signature");
    near(
        thick - time_right,
        style_gap(style, true),
        "thick bar line after time signature header",
    );
}

#[test]
fn repeated_key_header_and_generated_key_header_put_the_repeat_chord_at_the_same_x() {
    let build = |written_key: Option<Key>| {
        let mut score = new_score();
        let mut first = note_measure(&mut score, 0, Some(Key::G), true, false);
        first.line_break = true;
        let second = note_measure(&mut score, 1, written_key, false, true);
        score.add_measure(first);
        score.add_measure(second);
        let (engraver, _) = engrave(&score);
        engraver
    };
    let repeated = build(Some(Key::G));
    let generated = build(None);
    let repeated_x = chord_x(&repeated, 1);
    let generated_x = chord_x(&generated, 1);
    assert_eq!(
        repeated_x, generated_x,
        "written repeated key and generated header key must give the same first chord x"
    );
}
