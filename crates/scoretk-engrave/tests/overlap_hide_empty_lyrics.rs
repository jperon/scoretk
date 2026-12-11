// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// Ce fichier est original : test de la pagination avec recouvrement et
// portées vides masquées.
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

//! `overlap` repeats the last system of a page at the top of the next one.
//! When `hide_empty_staves` condensed that system to one staff, the lyrics
//! hang far below it; the following system must clear that ink instead of
//! being placed at `minSystemDistance` from the staff alone. Before the fix
//! the repeated system's lyrics were drawn over the next system's staff.

use scoretk_core::model::{
    Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Lyrics, LyricsSyllabic,
    Measure, Note, Part, Score, Segment, SegmentItem, SegmentType, Staff, Track,
};
use scoretk_engrave::{EngraveOptions, Engraver, ItemKind};

fn note(score: &mut Score, staff: usize, measure: &mut Measure, lyrics: bool) {
    let id = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(id);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    if lyrics {
        for verse in 0..3 {
            rest.lyrics.push(Lyrics::new(
                verse,
                LyricsSyllabic::Single,
                ["pom", "ga", "py"][verse],
            ));
        }
    }
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::new(staff_id(staff), 0), SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
}

fn staff_id(staff: usize) -> scoretk_core::model::StaffId {
    scoretk_core::model::StaffId::from_raw(staff as u32)
}

/// Two staves, one measure per system (line breaks), a page break after the
/// second measure. Staff 1 sounds only in measure 0, so every system from
/// the second on hides it; staff 0 sings three verses in every measure.
fn score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Chœur", "Ch."));
    let first = score.add_staff_with(part, Staff::new(part));
    let second = score.add_staff(part);
    for number in 0..4 {
        let mut measure = Measure::new(number, Fraction::ZERO, Fraction::ONE);
        if number == 0 {
            for staff in [first, second] {
                let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
                clef.set_element(
                    Track::new(staff, 0),
                    SegmentItem::Clef(Clef::new(ClefType::G)),
                );
                measure.add_segment(clef);
            }
        }
        note(&mut score, first.index(), &mut measure, true);
        if number == 0 {
            note(&mut score, second.index(), &mut measure, false);
        }
        measure.line_break = true;
        if number == 1 {
            measure.set_page_break();
        }
        score.add_measure(measure);
    }
    score
}

/// Extent of one drawn system: top of its staff lines and bottom of its
/// lyrics (1/1024 staff space).
#[derive(Clone, Copy, Default)]
struct Extent {
    staff_top: Option<i32>,
    lyrics_bottom: Option<i32>,
}

#[test]
fn overlap_places_the_next_system_below_a_condensed_system_lyrics() {
    let score = score();
    let options = EngraveOptions {
        overlap: 1,
        hide_empty_staves: true,
        // The reader doubles spatium-dependent text when the staff is zoomed
        // out (`notation_text_scale` in the serve path); two verses' worth
        // of extra ink is what puts the lyrics past `minSystemDistance`.
        text_scale: 2.0,
        ..EngraveOptions::default()
    };
    let engraver = Engraver::from_score_with_options(&score, &options).expect("engraving");
    assert!(
        engraver.systems().len() >= 3,
        "at least three systems, one per measure"
    );
    assert_eq!(
        engraver.systems()[1].visible_staves,
        vec![0],
        "the second system hides the silent staff"
    );
    assert!(
        engraver.page_count() >= 2,
        "the page break gives a second page to overlap"
    );

    let mut repeated = 0;
    for page in 0..engraver.page_count() {
        let list = engraver.page(page);
        let mut extents: Vec<Extent> = Vec::new();
        for item in &list.items {
            let Some(system) = item.source.system_index() else {
                continue;
            };
            if extents.len() <= system {
                extents.resize(system + 1, Extent::default());
            }
            let Some((_, top, _, bottom)) = item.bbox(&list) else {
                continue;
            };
            let extent = &mut extents[system];
            match item.kind {
                ItemKind::StaffLine => {
                    extent.staff_top =
                        Some(extent.staff_top.map_or(top, |current| current.min(top)));
                }
                ItemKind::Lyrics => {
                    extent.lyrics_bottom =
                        Some(extent.lyrics_bottom.map_or(bottom, |c| c.max(bottom)));
                }
                _ => {}
            }
        }
        for pair in extents.windows(2) {
            let (upper, lower) = (pair[0], pair[1]);
            let (Some(lyrics), Some(staff)) = (upper.lyrics_bottom, lower.staff_top) else {
                continue;
            };
            assert!(
                lyrics <= staff,
                "page {page}: lyrics at {lyrics} overlap the next system's staff at {staff}"
            );
        }
        if page == 1 {
            repeated = extents.len();
        }
    }
    assert!(
        repeated >= 2,
        "the second page repeats a system and draws another one"
    );
}
