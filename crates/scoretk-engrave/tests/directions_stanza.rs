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

//! `\set stanza = "1."` is kept in the model as `Lyrics::verse` (0-based);
//! the number printed by LilyPond is `verse + 1`
//! (`lilypond-export/src/writer.rs:427-431`), as in MusicXML's `<lyric
//! number>` (`musicxml-export/src/exportmusicxml.rs:3440`). Each verse line
//! gets its number once, immediately left of that verse's first syllable,
//! on the verse's own baseline and at the lyric font size
//! (`LyricsLayout::setDefaultPositions`, `lyricslayout.cpp:602-613`).

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

fn score_with_two_stanzas() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 2));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(2, 4)));
    measure.add_segment(time);
    for (tick, verse, text) in [
        (Fraction::ZERO, 0usize, "Cou"),
        (Fraction::new(1, 4), 2usize, "Cet"),
    ] {
        let note = score.add_note(Note::new(67, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(Duration::quarter());
        cr.kind = ChordRestKind::Chord(chord);
        cr.lyrics
            .push(Lyrics::new(verse, LyricsSyllabic::Begin, text));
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
fn each_verse_line_gets_its_stanza_number_left_of_the_first_syllable() {
    let score = score_with_two_stanzas();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let stanzas: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Stanza")
        .collect();
    assert!(
        !stanzas.is_empty(),
        "stanza numbers must be engraved, no Stanza item in the SVG classes"
    );
    let chars = characters(&page, "Stanza");
    assert!(
        chars.contains(&'1') && chars.contains(&'3') && chars.contains(&'.'),
        "the model's verse 0 and 2 must print as '1.' and '3.', got {chars:?}"
    );
    // One number per verse line, not one per syllable: each stanza run has
    // exactly two glyphs ('1' or '3', then '.').
    assert_eq!(chars.len(), 4, "one stanza number per verse, got {chars:?}");

    let lyrics: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Lyrics)
        .filter_map(|item| item.bbox(&page))
        .collect();
    assert!(!lyrics.is_empty(), "the syllables must be drawn");
    for item in &stanzas {
        let (x0, _, x1, y1) = item.bbox(&page).expect("stanza box");
        assert!(x1 > x0, "a stanza number must have ink");
        // Its baseline is the first syllable's baseline, so its bottom is
        // close to that syllable's bottom.
        let syllable = lyrics
            .iter()
            .filter(|box_| box_.0 > x1)
            .min_by_key(|box_| box_.0 - x1)
            .expect("a syllable to the right of the stanza number");
        assert!(
            x1 < syllable.0,
            "stanza number must stand left of its syllable: right={x1}, syllable={}",
            syllable.0
        );
        assert!(
            (y1 - syllable.3).abs() <= 256,
            "stanza number must share the verse baseline: stanza={y1}, syllable={}",
            syllable.3
        );
    }
}
