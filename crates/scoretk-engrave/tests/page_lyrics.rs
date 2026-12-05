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

//! Lyrics below the last staff of a system are part of the system's bottom
//! extent: page filling (`pagelayout.cpp:257,394`) must not clip them.

use scoretk_core::model::{
    Chord, ChordRest, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic, Measure, Note,
    Part, Segment, SegmentItem, SegmentType, Staff,
};
use scoretk_engrave::{Engraver, EngraveOptions, ItemKind};

/// Two systems of two four-quarter measures, one long syllable per note.
fn score() -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("V", "V."));
    score.add_staff_with(part, Staff::new(part));
    for m in 0..4 {
        let mut measure = Measure::new(m, Fraction::ZERO, Fraction::new(1, 1));
        if m == 0 {
            let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
            clef.set_element(
                scoretk_core::model::Track::from_raw(0),
                SegmentItem::Clef(Clef::new(ClefType::G)),
            );
            measure.add_segment(clef);
        }
        for i in 0..4 {
            let note = score.add_note(Note::new(67, 14));
            let mut chord = Chord::default();
            chord.notes.push(note);
            let mut cr = ChordRest::chord(Duration::quarter());
            cr.kind = scoretk_core::model::ChordRestKind::Chord(chord);
            cr.lyrics.push(Lyrics::new(
                0,
                LyricsSyllabic::Single,
                ["char-mant", "em-bar-quement", "est", "ve-nant"][i],
            ));
            let mut seg = Segment::new(SegmentType::ChordRest, Fraction::new(i as i64, 4), 1);
            seg.set_element(
                scoretk_core::model::Track::from_raw(0),
                SegmentItem::ChordRest(cr),
            );
            measure.add_segment(seg);
        }
        measure.line_break = m == 1;
        score.add_measure(measure);
    }
    score
}

#[test]
fn lyrics_below_the_last_staff_stay_inside_the_page() {
    let score = score();
    let options = EngraveOptions {
        scale: 0.5,
        page_width_px: Some(800),
        page_height_px: Some(150),
        lyric_size: 6.0,
        lyric_size_mei: Some(6.0),
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).expect("engraving");
    let page_height = engraver.spec().page_height;
    let mut worst = i32::MIN;
    for page in 0..engraver.page_count() {
        let list = engraver.page(page);
        for item in &list.items {
            if item.kind != ItemKind::Lyrics {
                continue;
            }
            let Some((_, _, _, bottom)) = item.bbox(&list) else {
                continue;
            };
            worst = worst.max(bottom);
            assert!(
                bottom <= page_height,
                "lyrics at y={bottom} on page {page} are below the page bottom {page_height}"
            );
        }
    }
    assert!(worst > 0, "the reduced score must draw lyrics");
}

