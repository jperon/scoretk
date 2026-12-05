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

//! A stanza label is carried by the pivot model as `Lyrics::stanza`, read
//! from LilyPond's `\set stanza` (the MusicXML `<lyric number>` has only a
//! numeric verse). It is printed once, in front of the first syllable of
//! that line, with the source's own text (`"1."`, `"3."`, `"R."`). Lines
//! without a label get none, and a number is not repeated on each system.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{options, DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

fn score_with_stanzas() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    for (tick, verses) in [
        (
            Fraction::ZERO,
            vec![
                Lyrics::new(0, LyricsSyllabic::Begin, "Cou").with_stanza("1."),
                Lyrics::new(2, LyricsSyllabic::Begin, "Cet").with_stanza("3."),
                Lyrics::new(3, LyricsSyllabic::Single, "La").with_stanza("R."),
                Lyrics::new(4, LyricsSyllabic::Single, "sans"),
            ],
        ),
        (
            Fraction::new(1, 2),
            vec![
                Lyrics::new(0, LyricsSyllabic::End, "rons"),
                Lyrics::new(2, LyricsSyllabic::End, "enfant"),
                Lyrics::new(4, LyricsSyllabic::Single, "étiquette"),
            ],
        ),
    ] {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::half());
        cr.kind = ChordRestKind::Chord(chord);
        cr.lyrics = verses;
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

fn characters(list: &scoretk_engrave::DisplayList, class: &str) -> Vec<char> {
    list.items
        .iter()
        .filter(|item| item.kind.as_str() == class)
        .filter_map(|item| match item.geometry {
            Geometry::Text { codepoint, .. } => char::from_u32(u32::from(codepoint)),
            _ => None,
        })
        .collect()
}

#[test]
fn stanza_labels_come_from_the_source_and_are_printed_once() {
    let score = score_with_stanzas();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let chars = characters(&page, "Stanza");
    assert_eq!(
        chars,
        vec!['1', '.', '3', '.', 'R', '.'],
        "only the source labels, once each: {chars:?}"
    );
    let syllables: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Lyrics)
        .filter_map(|item| item.bbox(&page))
        .collect();
    let stanzas: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Stanza")
        .collect();
    assert_eq!(stanzas.len(), 6, "one run per label glyph");
    for item in &stanzas {
        let (_, _, x1, y1) = item.bbox(&page).expect("stanza box");
        // Several verses share the same first note: match by baseline first,
        // then take the nearest syllable to the right on that line.
        let syllable = syllables
            .iter()
            .filter(|box_| box_.0 > x1 && (box_.3 - y1).abs() <= 256)
            .min_by_key(|box_| box_.0 - x1)
            .expect("a syllable on the label's verse line");
        assert!(
            x1 < syllable.0,
            "the label must stand left of its first syllable"
        );
        assert!(
            (y1 - syllable.3).abs() <= 256,
            "the label must share the verse baseline: {y1} vs {}",
            syllable.3
        );
    }
}

/// Morandi's first verse: the last syllable of a stanza is immediately
/// followed by the `R.` label of the refrain (`… mes pas. R. Ber-…`). Both
/// syllables belong to verse 0, so normal syllable spacing applies between
/// them, and the label hangs to the left of `Ber-`.
fn morandi_verse_score() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Soprano", "S."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    for (tick, lyrics) in [
        (
            Fraction::ZERO,
            vec![Lyrics::new(0, LyricsSyllabic::Single, "pas")],
        ),
        (
            Fraction::QUARTER,
            vec![Lyrics::new(0, LyricsSyllabic::Begin, "Ber").with_stanza("R.")],
        ),
    ] {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        cr.lyrics = lyrics;
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

/// Union of the ink boxes of the given characters in one display class.
fn run_box(list: &DisplayList, kind: ItemKind, wanted: &[char]) -> (i32, i32, i32, i32) {
    let mut box_ = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for item in &list.items {
        if item.kind != kind {
            continue;
        }
        let Geometry::Text { codepoint, .. } = item.geometry else {
            continue;
        };
        if !char::from_u32(u32::from(codepoint)).is_some_and(|c| wanted.contains(&c)) {
            continue;
        }
        let (left, top, right, bottom) = item.bbox(list).expect("text box");
        box_.0 = box_.0.min(left);
        box_.1 = box_.1.min(top);
        box_.2 = box_.2.max(right);
        box_.3 = box_.3.max(bottom);
    }
    assert!(box_.0 <= box_.2, "no {wanted:?} run of {kind:?}");
    box_
}

#[test]
fn a_stanza_label_reserves_its_width_against_the_previous_syllable() {
    let score = morandi_verse_score();
    // The private Morandi render is made with cantus' `--verovio-lyric-size 6`,
    // i.e. a 3 sp lyric em; the defect is visible at that size.
    let spec = PageSpec {
        lyric_em_override: Some(options::lyric_em_mei(6.0)),
        ..PageSpec::default()
    };
    let page = Engraver::new(&score, spec).expect("engrave").page(0);
    let previous = run_box(&page, ItemKind::Lyrics, &['p', 'a', 's']);
    let label = run_box(&page, ItemKind::Stanza, &['R', '.']);
    let gap = label.0 - previous.2;
    assert!(
        gap >= SP / 4,
        "the `R.` label must leave the lyric minimum distance after `pas`: \
         gap {gap} (boxes {previous:?} and {label:?}), minimum {}",
        SP / 4
    );
}
