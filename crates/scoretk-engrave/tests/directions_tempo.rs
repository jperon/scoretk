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

//! A `<metronome>` (or a tempo `<words>`) direction must be engraved:
//! MuseScore's `tempoPlacement` is ABOVE, its `tempoPosAbove` offset is
//! -2 sp, its text is 12 pt bold and its metronome symbol is a 20 pt `<sym>`
//! drawn with `Leland Text` (`musicalTextFont`), the text-metric variant of
//! the music font, so its ink is smaller than a notation glyph at the same
//! point size (`engraving/style/styledef.cpp:591,1149,1156-1157,2181`).
//! The LilyPond reader writes the metronome note as U+ECA5
//! (`events.rs::tempo_text`, `:3025-3029`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note,
    Part, RehearsalMark, Segment, SegmentItem, SegmentType, Staff, Tempo, TimeSig, Track,
};
use scoretk_engrave::{Engraver, Geometry, ItemKind, PageSpec};

fn score_with_tempo(text: &str) -> scoretk_core::model::Score {
    let mut score = scoretk_core::model::Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    let track = Track::from_raw(0);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(track, SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::quarter());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(track, SegmentItem::ChordRest(rest));
    let mut tempo = Tempo::new(text);
    tempo.beats_per_second = Some(150.0 / 60.0);
    segment.add_annotation(track, Annotation::Tempo(tempo));
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

fn staff_top(list: &scoretk_engrave::DisplayList) -> i32 {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, .. } => Some(y),
            _ => None,
        })
        .min()
        .expect("staff lines")
}

/// A global `\tempo` is attached to every staff by the LilyPond reader, but
/// `tempoSystemFlag` makes it one system text above the top staff.
fn score_with_tempo_on_two_staves() -> scoretk_core::model::Score {
    let mut score = score_with_tempo("\u{ECA5} = 150");
    let second = score.add_staff(score.parts[0].id);
    let track = Track::new(second, 0);
    for segment in &mut score.measures[0].segments {
        if segment.kind == SegmentType::ChordRest {
            let tempo = Tempo::new("\u{ECA5} = 150");
            segment.add_annotation(track, Annotation::Tempo(tempo));
        }
    }
    score
}

/// Two voices of one staff carry the same global tempo (as in Morandi's
/// soprano/alto staff). The annotation must be drawn once; the metronome
/// note is a `<sym>` fragment of the tempo text, so MuseScore gives it the
/// tempo style's `MUSIC_SYMBOL_SIZE` (`tempoMusicalSymbolSize`, 20 pt),
/// not the 12 pt text size (`dom/textbase.cpp:899-905`).
fn score_with_tempo_on_two_voices() -> scoretk_core::model::Score {
    let mut score = score_with_tempo("\u{ECA5} = 150");
    let track = Track::from_raw(1);
    let tempo = Tempo::new("\u{ECA5} = 150");
    if let Some(segment) = score.measures[0]
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
    {
        segment.add_annotation(track, Annotation::Tempo(tempo));
    }
    score
}

#[test]
fn one_tempo_annotation_is_drawn_once_with_the_symbol_size() {
    let score = score_with_tempo_on_two_voices();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let tempo: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Tempo")
        .collect();
    assert_eq!(
        tempo
            .iter()
            .filter(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp"))
            .count(),
        1,
        "the metronome note must be drawn once, not once per voice: {tempo:?}"
    );
    let chars: Vec<char> = tempo
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Text { codepoint, .. } => char::from_u32(u32::from(codepoint)),
            _ => None,
        })
        .collect();
    for character in ['=', '1', '5', '0'] {
        assert_eq!(
            chars.iter().filter(|&&value| value == character).count(),
            1,
            "the tempo text must not be doubled: {chars:?}"
        );
    }
    let symbol_mag = tempo.iter().find_map(|item| match item.geometry {
        Geometry::Glyph { mag, .. } if page.glyph_name(item) == Some("text.metNoteQuarterUp") => {
            Some(mag)
        }
        _ => None,
    });
    let text_em = tempo.iter().find_map(|item| match item.geometry {
        Geometry::Text { size, .. } => Some(size),
        _ => None,
    });
    // At the default 1.75 mm spatium: the 12 pt text is 2477 fixed
    // (2.42 sp) and the 20 pt symbol mag is 1032 (4.03 sp). The symbol's
    // ink is the Leland Text outline (0.622 em for a quarter note), not the
    // 1.034 em notation outline, so it spans about 2.5 sp like MuseScore.
    assert_eq!(
        (symbol_mag, text_em),
        (Some(1032), Some(2477)),
        "the metronome note uses tempoMusicalSymbolSize (20 pt), the text 12 pt"
    );
}

#[test]
fn the_metronome_note_uses_the_text_font_outline() {
    // `TextFragment::font` picks `musicalTextFont` (`Leland Text`) for a
    // `<sym>` inside a text (`dom/textbase.cpp:900-902`). Its metronome
    // glyphs are drawn at roughly 0.6 em of the notation ones, so a 20 pt
    // symbol is visually close to the 12 pt text instead of 1.67x it.
    let score = score_with_tempo("\u{ECA5} = 150");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let symbol = page
        .items
        .iter()
        .find(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp"))
        .expect("the metronome note is a text-font glyph");
    let (_, top, _, bottom) = symbol.bbox(&page).expect("symbol box");
    let height = bottom - top;
    // 0.622 em at mag 1032 = 2568 fixed (2.51 sp); the notation glyph would
    // be 4268 (4.17 sp). One staff space is 1024.
    assert!(
        (2400..2700).contains(&height),
        "the text-font metronome note must span about 2.5 sp, got {height}"
    );
}

#[test]
fn tempo_symbol_and_rehearsal_mark_follow_the_text_size() {
    // cantus' « Taille du texte » reaches the engraver as `lyricSize`: every
    // written indication keeps its MuseScore style ratio to the effective
    // lyric em (`text_font_em`). The metronome figure is a 20 pt `<sym>` and
    // the mark a 14 pt text, so both must double from 4.5 to 9.
    let mut score = score_with_tempo("\u{ECA5} = 150");
    let track = Track::from_raw(0);
    if let Some(segment) = score.measures[0]
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
    {
        segment.add_annotation(track, Annotation::RehearsalMark(RehearsalMark::new("A")));
    }
    let page = |lyric_size: f64| {
        let spec = PageSpec {
            lyric_em_override: Some(scoretk_engrave::options::lyric_em_mei(lyric_size)),
            lyric_size_mei: Some(lyric_size),
            ..PageSpec::default()
        };
        Engraver::new(&score, spec).expect("engrave").page(0)
    };
    let at = |lyric_size: f64| {
        let page = page(lyric_size);
        let symbol = page
            .items
            .iter()
            .find(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp"))
            .and_then(|item| match item.geometry {
                Geometry::Glyph { mag, .. } => Some(mag),
                _ => None,
            })
            .expect("metronome symbol");
        let mark = page
            .items
            .iter()
            .filter(|item| item.kind == ItemKind::RehearsalMark)
            .filter_map(|item| match item.geometry {
                Geometry::Text { size, .. } => Some(size),
                _ => None,
            })
            .max()
            .expect("rehearsal mark text");
        (symbol, mark)
    };
    let small = at(4.5);
    let large = at(9.0);
    assert_eq!(small, (1152, 3226), "4.5: 20/10 and 14/10 of a 2304 em");
    assert_eq!(large.0, 2 * small.0, "the tempo symbol doubles");
    assert!(
        (large.1 - 2 * small.1).abs() <= 2,
        "the rehearsal mark doubles: {} vs {}",
        large.1,
        2 * small.1
    );

    // `set text` of the serve is `PageSpec::user_text_scale`, which
    // multiplies the same point styles.
    let page = Engraver::new(
        &score,
        PageSpec {
            user_text_scale: 2.0,
            ..PageSpec::default()
        },
    )
    .expect("engrave")
    .page(0);
    let symbol = page
        .items
        .iter()
        .find(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp"))
        .and_then(|item| match item.geometry {
            Geometry::Glyph { mag, .. } => Some(mag),
            _ => None,
        })
        .expect("metronome symbol");
    let mark = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::RehearsalMark)
        .filter_map(|item| match item.geometry {
            Geometry::Text { size, .. } => Some(size),
            _ => None,
        })
        .max()
        .expect("rehearsal mark text");
    assert_eq!((symbol, mark), (2064, 5778), "set text 2 doubles both");
}

#[test]
fn a_global_tempo_is_engraved_once_on_the_top_staff() {
    let score = score_with_tempo_on_two_staves();
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let note_symbols = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Tempo")
        .filter(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp"))
        .count();
    assert_eq!(
        note_symbols, 1,
        "a system tempo must be drawn once, not once per staff"
    );
}

#[test]
fn a_metronome_is_bold_text_with_a_note_symbol_above_the_staff() {
    let score = score_with_tempo("\u{ECA5} = 150");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let tempo: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Tempo")
        .collect();
    assert!(
        !tempo.is_empty(),
        "a <metronome> direction must be engraved, no Tempo item in the SVG classes"
    );
    assert!(
        tempo
            .iter()
            .any(|item| page.glyph_name(item) == Some("text.metNoteQuarterUp")),
        "the metronome note must be a SMuFL glyph, got {:?}",
        tempo
            .iter()
            .map(|item| page.glyph_name(item))
            .collect::<Vec<_>>()
    );
    let text: Vec<_> = tempo
        .iter()
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .collect();
    assert!(!text.is_empty(), "the '= 150' run must be drawn as text");
    assert!(
        text.iter()
            .all(|item| matches!(item.geometry, Geometry::Text { bold: true, .. })),
        "the 4.7.4 tempo text style is bold"
    );
    let bottom = tempo
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.3)
        .max()
        .expect("tempo box");
    let top = staff_top(&page);
    assert!(
        bottom < top,
        "tempo must sit above the staff: bottom={bottom}, staff top={top}"
    );
    let head = page
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(&page))
        .expect("the notehead");
    let left = tempo
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.0)
        .min()
        .expect("tempo left edge");
    assert!(
        (left - head.0).abs() <= 512,
        "tempo text must start at its segment (the note): left={left}, note={}",
        head.0
    );
}

#[test]
fn tempo_words_are_engraved_as_text_above_the_staff() {
    let score = score_with_tempo("Allegro");
    let page = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let text: Vec<_> = page
        .items
        .iter()
        .filter(|item| item.kind.as_str() == "Tempo")
        .collect();
    assert!(
        !text.is_empty(),
        "a tempo given by <words> must be engraved as Tempo text"
    );
    assert!(text
        .iter()
        .all(|item| matches!(item.geometry, Geometry::Text { .. })));
    let bottom = text
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.3)
        .max()
        .expect("tempo box");
    assert!(
        bottom < staff_top(&page),
        "tempo <words> must be above the staff"
    );
}
