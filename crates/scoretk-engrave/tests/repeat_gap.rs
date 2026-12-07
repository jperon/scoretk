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

//! Spacing after a repeat bar line: the first symbol must clear the full
//! drawn width of `|:` / `:|`, not just a thin bar.

use scoretk_core::model::{
    BarLine, BarLineType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction,
    KeySig, Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};

fn header_segments(measure: &mut Measure) {
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(
        Track::from_raw(0),
        SegmentItem::KeySig(KeySig::new(scoretk_core::model::Key::C)),
    );
    measure.add_segment(key);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
}

/// A single measure: header, then an optional mid-measure bar line of `bar_kind`,
/// then a quarter note. `bar_kind = None` means no mid-measure bar.
fn bar_then_note_score(bar_kind: Option<BarLineType>) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    header_segments(&mut measure);
    if let Some(kind) = bar_kind {
        let mut bar = Segment::new(SegmentType::BarLine, Fraction::new(2, 4), 1);
        bar.set_element(Track::from_raw(0), SegmentItem::BarLine(BarLine::new(kind)));
        measure.add_segment(bar);
    }
    let note = score.add_note(Note::new(60, 4));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(2, 4), 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    measure.add_segment(seg);
    score.add_measure(measure);
    score
}

#[test]
fn start_repeat_clears_its_dots() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    header_segments(&mut measure);
    let note = score.add_note(Note::new(60, 4));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::quarter());
    cr.kind = ChordRestKind::Chord(chord);
    let mut seg = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    seg.set_element(Track::from_raw(0), SegmentItem::ChordRest(cr));
    measure.add_segment(seg);
    measure.start_bar_line = BarLineType::StartRepeat;
    score.add_measure(measure);

    let list: DisplayList = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
    let dot_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter(|item| list.glyph_name(item) == Some("repeatDot"))
        .filter_map(|item| item.bbox(&list))
        .map(|b| b.2)
        .max()
        .expect("repeat dots");
    let note_x = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list))
        .map(|b| b.0)
        .min()
        .expect("notehead");
    assert!(note_x - dot_right >= scoretk_engrave::SP / 2);
}

#[test]
fn end_repeat_clears_before_following_symbol() {
    let score = bar_then_note_score(Some(BarLineType::EndRepeat));
    let list: DisplayList = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
    let thick_right = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. }
                if item.kind == ItemKind::BarLine
                    && w == scoretk_engrave::style::THICK_BARLINE_WIDTH =>
            {
                Some(x + w)
            }
            _ => None,
        })
        // The mid-measure end-repeat's thick stroke is the leftmost thick bar
        // (the final bar line of the measure is further right).
        .min()
        .expect("thick stroke");
    let note_x = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list))
        .map(|b| b.0)
        .min()
        .expect("notehead");
    // note follows the bar
    assert!(note_x > thick_right);
    assert!(note_x - thick_right >= scoretk_engrave::SP / 2);
}

#[test]
fn simple_bar_unchanged() {
    let score = bar_then_note_score(Some(BarLineType::Normal));
    let list: DisplayList = Engraver::new(&score, PageSpec::default()).unwrap().page(0);
    let thin_right = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. }
                if item.kind == ItemKind::BarLine
                    && w == scoretk_engrave::style::THIN_BARLINE_WIDTH =>
            {
                Some(x + w)
            }
            _ => None,
        })
        .min()
        .expect("thin stroke");
    let note_x = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Notehead)
        .filter_map(|item| item.bbox(&list))
        .map(|b| b.0)
        .min()
        .expect("notehead");
    assert!(note_x > thin_right);
}
