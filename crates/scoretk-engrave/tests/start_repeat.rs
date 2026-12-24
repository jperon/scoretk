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
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::style::{
    BARLINE_SEPARATION, KEYSIG_ACCIDENTAL_DISTANCE, REPEAT_DOT_SEPARATION, SP, THICK_BARLINE_WIDTH,
    THIN_BARLINE_WIDTH,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

fn header(measure: &mut Measure, key: Option<Key>, with_time: bool) {
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    if let Some(key) = key {
        let mut seg = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
        seg.set_element(Track::from_raw(0), SegmentItem::KeySig(KeySig::new(key)));
        measure.add_segment(seg);
    }
    if with_time {
        let mut seg = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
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
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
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
    let key_width =
        scoretk_smufl::units_to_fixed(glyph.bbox[2] - glyph.bbox[0]) + KEYSIG_ACCIDENTAL_DISTANCE;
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
    let thick = thick_lefts(&list)[0];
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
