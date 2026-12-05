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
// this program. If not, see <https://www.gnu.org/licenses/gpl-3.0.html>.

//! Lyric width reservation at a *large* text size: across an encoded break
//! that the caller ignores (cantus `breaks: auto`) and at the end of a system,
//! where the last syllable must clear the bar line. Both defects are visible
//! on `LaMouetteGrise_EtBerceDansLaBrise.ly` at `lyricSize = 7` and predate
//! the chord-symbol work.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Rest, Segment, SegmentItem, SegmentType, Staff, StaffId, TimeSig, Track,
};
use scoretk_engrave::{DisplayList, EngraveOptions, Engraver, Geometry, ItemKind};

fn options() -> EngraveOptions {
    EngraveOptions {
        // Verovio `breaks: auto`, as cantus sends.
        ignore_encoded_breaks: true,
        lyric_size: 7.0,
        lyric_size_mei: Some(7.0),
        ..EngraveOptions::default()
    }
}

fn add_chord(
    score: &mut scoretk_core::model::Score,
    measure: &mut Measure,
    staff: StaffId,
    tick: i64,
    text: Option<&str>,
) {
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut cr = ChordRest::chord(Duration::eighth());
    cr.kind = ChordRestKind::Chord(chord);
    if let Some(text) = text {
        cr.lyrics.push(Lyrics::new(0, LyricsSyllabic::Single, text));
    }
    let mut segment = Segment::new(
        SegmentType::ChordRest,
        measure.start_tick + Fraction::new(tick, 4),
        1,
    );
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(cr));
    measure.add_segment(segment);
}

fn score_with_two_measures() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    for measure_index in 0..2 {
        let mut measure = Measure::new(
            measure_index,
            Fraction::new(measure_index as i64, 2),
            Fraction::new(1, 2),
        );
        if measure_index == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                Track::new(staff, 0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
            let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
            time.set_element(
                Track::new(staff, 0),
                SegmentItem::TimeSig(TimeSig::new(4, 4)),
            );
            measure.add_segment(time);
        }
        for tick in 0..1 {
            let text = match (measure_index, tick) {
                (0, 0) => Some("Tiens"),
                (1, 0) => Some("bon"),
                _ => None,
            };
            add_chord(&mut score, &mut measure, staff, tick, text);
        }
        let mut rest = ChordRest::chord(Duration::eighth());
        rest.kind = ChordRestKind::Rest(Rest::default());
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 8), 1);
        segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        // LilyPond's `\break` at measure 6 of La Mouette: ignored by the
        // caller, so both syllables are engraved on the same system.
        measure.line_break = measure_index == 1;
        score.add_measure(measure);
    }
    score
}

fn lyric_ink(page: &DisplayList, measure: usize) -> Vec<(i32, i32)> {
    page.items
        .iter()
        .filter(|item| {
            item.kind == ItemKind::Lyrics && item.source.measure_ordinal() == Some(measure)
        })
        .filter_map(|item| item.bbox(page))
        .map(|(left, _, right, _)| (left, right))
        .collect()
}

#[test]
fn lyrics_across_an_ignored_break_keep_their_distance() {
    let score = score_with_two_measures();
    let engraver = Engraver::from_score_with_options(&score, &options()).expect("engrave");
    let page = engraver.page(0);
    let before = lyric_ink(&page, 0);
    let after = lyric_ink(&page, 1);
    assert!(
        !before.is_empty() && !after.is_empty(),
        "both syllables drawn"
    );
    let system = |measure: usize| {
        page.items
            .iter()
            .find(|item| {
                item.kind == ItemKind::Lyrics && item.source.measure_ordinal() == Some(measure)
            })
            .and_then(|item| item.source.system_index())
            .expect("system")
    };
    assert_eq!(system(0), system(1), "the encoded break is ignored");
    let right = before.iter().map(|(_, right)| *right).max().unwrap();
    let left = after.iter().map(|(left, _)| *left).min().unwrap();
    assert!(
        left > right,
        "'Tiens' and 'bon' overlap at lyricSize 7: {right} >= {left}"
    );
}

fn score_with_trailing_lyric() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(staff, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(
        Track::new(staff, 0),
        SegmentItem::TimeSig(TimeSig::new(4, 4)),
    );
    measure.add_segment(time);
    for tick in 0..4 {
        add_chord(
            &mut score,
            &mut measure,
            staff,
            tick,
            (tick == 3).then_some("mouette grise"),
        );
    }
    score.add_measure(measure);
    score
}

#[test]
fn last_syllable_clears_the_end_bar_line() {
    let score = score_with_trailing_lyric();
    let engraver = Engraver::from_score_with_options(&score, &options()).expect("engrave");
    let page = engraver.page(0);
    let bar = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, .. } => Some(x),
            _ => None,
        })
        .max()
        .expect("end bar line");
    let right = lyric_ink(&page, 0)
        .iter()
        .map(|(_, right)| *right)
        .max()
        .expect("trailing syllable");
    assert!(
        right <= bar,
        "the last syllable overflows past the bar line: {right} > {bar}"
    );
}
