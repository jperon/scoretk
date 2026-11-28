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

//! Consecutive lyric syllables must stay apart whatever the note and text
//! zoom. Horizontal spacing measures the syllable shapes with the *page's*
//! text em (the staff space actually drawn), not with the print spatium:
//! on a screen zoomed out to 0.35 sp/px the print em is nearly three times
//! too small, so the last syllable of a word overlapped the next one.
//!
//! Regression scene: "Glo-ri-a in ex-cel-sis De" on eight eighth notes, the
//! same words as the `paroles.abc` reproduction, at 600 × 800 px.

use scoretk_core::model::{
    Chord, ChordRest, Clef, ClefType, Duration, Fraction, KeySig, Lyrics, LyricsSyllabic, Measure,
    Note, Part, Segment, SegmentItem, SegmentType, Staff, TimeSig, Track,
};
use scoretk_engrave::{DisplayItem, DisplayList, Engraver, Geometry, ItemKind, PageSpec, SP};

/// The eight syllables of the reproduction, with their model syllabisation.
const SYLLABLES: [(&str, LyricsSyllabic); 8] = [
    ("Glo", LyricsSyllabic::Begin),
    ("ri", LyricsSyllabic::Middle),
    ("a", LyricsSyllabic::End),
    ("in", LyricsSyllabic::Single),
    ("ex", LyricsSyllabic::Begin),
    ("cel", LyricsSyllabic::Middle),
    ("sis", LyricsSyllabic::End),
    ("De", LyricsSyllabic::Single),
];

fn words_are_hyphenated(index: usize) -> bool {
    matches!(
        SYLLABLES[index].1,
        LyricsSyllabic::Begin | LyricsSyllabic::Middle
    )
}

fn paroles_score() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Chœur", "Ch."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut key = Segment::new(SegmentType::KeySig, Fraction::ZERO, 1);
    key.set_element(
        Track::from_raw(0),
        SegmentItem::KeySig(KeySig::new(scoretk_core::model::Key::G)),
    );
    measure.add_segment(key);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    // Eight eighth notes fill the 4/4 measure, one syllable each.
    for (index, (text, syllabic)) in SYLLABLES.iter().enumerate() {
        let note = score.add_note(Note::new(67 + (index % 4) as u8, 14));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(Duration::eighth());
        chord_rest.kind = scoretk_core::model::ChordRestKind::Chord(chord);
        chord_rest.lyrics.push(Lyrics::new(0, *syllabic, *text));
        let tick = Fraction::new(index as i64, 8);
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    score
}

/// Horizontal ink extent `(left, right)` in fixed staff spaces.
type Interval = (i32, i32);

/// One drawn syllable: its text ink and the hyphens emitted for it.
struct Syllable {
    text: String,
    ink: Interval,
    hyphens: Vec<Interval>,
}

fn ink(item: &DisplayItem, list: &DisplayList) -> Option<Interval> {
    item.bbox(list).map(|(left, _, right, _)| (left, right))
}

/// Syllables in emission order, one per chord/rest note identity.
fn syllables(list: &DisplayList) -> Vec<Syllable> {
    let mut syllables: Vec<Syllable> = Vec::new();
    let mut ids: Vec<(String, usize)> = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Lyrics {
            continue;
        }
        let Some(id) = item.source.xml_id(&list.sources) else {
            continue;
        };
        let Some(item_ink) = ink(item, list) else {
            continue;
        };
        let known = ids
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, index)| *index);
        match item.geometry {
            Geometry::Text { .. } => match known {
                Some(index) => {
                    syllables[index].ink.0 = syllables[index].ink.0.min(item_ink.0);
                    syllables[index].ink.1 = syllables[index].ink.1.max(item_ink.1);
                }
                None => {
                    let text = SYLLABLES
                        .get(syllables.len())
                        .map_or_else(String::new, |(text, _)| (*text).to_owned());
                    ids.push((id.clone(), syllables.len()));
                    syllables.push(Syllable {
                        text,
                        ink: item_ink,
                        hyphens: Vec::new(),
                    });
                }
            },
            Geometry::Rect { .. } => {
                if let Some(index) = known {
                    syllables[index].hyphens.push(item_ink);
                }
            }
            _ => {}
        }
    }
    syllables
}

#[test]
fn consecutive_syllables_never_touch_at_any_scale() {
    let score = paroles_score();
    // (staff zoom, text multiplier): the reported pair, the print-size pair,
    // and a zoomed-in staff whose notes are larger than the text.
    for (scale, text) in [(0.35, 0.7), (1.0, 1.0), (1.5, 1.0)] {
        let spec = PageSpec::for_screen_with_score_at(600, 800, &score, scale, text);
        let engraver = Engraver::new(&score, spec).expect("engraving");
        assert!(engraver.page_count() > 0);
        let page = engraver.page(0);
        let mut syllables = syllables(&page);
        assert_eq!(
            syllables.len(),
            SYLLABLES.len(),
            "scale {scale} text {text}: every syllable must be drawn, got {:?}",
            syllables
                .iter()
                .map(|syllable| syllable.text.as_str())
                .collect::<Vec<_>>()
        );
        syllables.sort_by_key(|syllable| syllable.ink.0);
        let expected: Vec<&str> = SYLLABLES.iter().map(|(text, _)| *text).collect();
        assert_eq!(
            syllables
                .iter()
                .map(|syllable| syllable.text.as_str())
                .collect::<Vec<_>>(),
            expected,
            "scale {scale} text {text}: syllables are not in reading order"
        );
        // The smallest gap MuseScore allows between two shapes
        // (`horizontalspacing.cpp:1218`); a word boundary asks for more.
        let minimum = SP / 10;
        for index in 0..syllables.len() - 1 {
            let (previous, current) = (syllables[index].ink, syllables[index + 1].ink);
            let gap = current.0 - previous.1;
            assert!(
                gap >= minimum,
                "scale {scale} text {text}: {:?} and {:?} overlap (gap {gap} fixed units, \
                 minimum {minimum}); boxes {previous:?} and {current:?}",
                syllables[index].text,
                syllables[index + 1].text,
            );
            if words_are_hyphenated(index) {
                let dash = syllables[index]
                    .hyphens
                    .iter()
                    .find(|(left, right)| *left >= previous.1 && *right <= current.0)
                    .unwrap_or_else(|| {
                        panic!(
                            "scale {scale} text {text}: no readable hyphen between {:?} and {:?}; \
                             dashes {:?}, boxes {previous:?} and {current:?}",
                            syllables[index].text,
                            syllables[index + 1].text,
                            syllables[index].hyphens,
                        )
                    });
                assert!(
                    dash.1 - dash.0 >= SP / 4,
                    "scale {scale} text {text}: hyphen between {:?} and {:?} is too short ({} fixed \
                     units)",
                    syllables[index].text,
                    syllables[index + 1].text,
                    dash.1 - dash.0,
                );
            }
        }
    }
}
