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
//! -2 sp, its text is bold and its metronome symbol is a `<sym>` drawn with
//! `Leland Text` (`musicalTextFont`), the text-metric variant of the music
//! font, so its ink is smaller than a notation glyph at the same point size
//! (`engraving/style/styledef.cpp:591,1149,1156-1157,2181`). The text size is
//! the lyric em (deliberate departure from MuseScore for e-reader
//! readability, `docs/agents/engraving.md` § 59), and the symbol keeps the
//! style's `tempoMusicalSymbolSize / tempoFontSize` ratio to it.
//! The LilyPond reader writes the metronome note as U+ECA5
//! (`events.rs::tempo_text`, `:3025-3029`).

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction, Measure, Note,
    Part, RehearsalMark, Segment, SegmentItem, SegmentType, Staff, Tempo, TimeSig, Track,
    UserOffset,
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

fn ink_bounds(list: &scoretk_engrave::DisplayList, kind: ItemKind) -> (i32, i32, i32, i32) {
    let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (x0, y0, x1, y1) in list
        .items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| item.bbox(list))
    {
        bounds.0 = bounds.0.min(x0);
        bounds.1 = bounds.1.min(y0);
        bounds.2 = bounds.2.max(x1);
        bounds.3 = bounds.3.max(y1);
    }
    bounds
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
    // At the default 1.75 mm spatium the tempo text is drawn at the lyric
    // em, 2064 fixed (2.02 sp), and the symbol keeps the style ratio
    // tempoMusicalSymbolSize / tempoFontSize = 20/12: 3440 fixed, mag 860.
    // The symbol's ink is the Leland Text outline (0.622 em for a quarter
    // note), not the 1.034 em notation outline.
    assert_eq!(
        (symbol_mag, text_em),
        (Some(860), Some(2064)),
        "the metronome note keeps its 20/12 ratio to the lyric-sized tempo text"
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
    // 0.622 em at mag 860 = 2140 fixed (2.09 sp); the notation glyph would
    // be 3473 (3.39 sp). One staff space is 1024.
    assert!(
        (2050..2250).contains(&height),
        "the text-font metronome note must span about 2.1 sp, got {height}"
    );
}

#[test]
fn tempo_symbol_and_rehearsal_mark_follow_the_text_size() {
    // cantus' « Taille du texte » reaches the engraver as `lyricSize`: the
    // tempo text and the rehearsal mark are drawn at the effective lyric em
    // (deliberate departure from MuseScore, for e-reader readability), and
    // the metronome figure keeps the style's 20/12 ratio to the tempo text.
    // Both must double from 4.5 to 9.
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
    assert_eq!(
        small,
        (960, 2304),
        "4.5: 20/12 of the 2304 lyric em, mark 2304"
    );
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
    assert_eq!((symbol, mark), (1720, 4128), "set text 2 doubles both");
}

/// One empty 1/4 measure at `index`.
fn rest_measure(index: usize) -> Measure {
    let mut measure = Measure::new(index, Fraction::new(index as i64, 1), Fraction::new(1, 4));
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    measure.add_segment(segment);
    measure
}

#[test]
fn a_mark_after_an_mmrest_tempo_sits_beside_it() {
    // A multi-measure rest is compressed: a tempo anchored on it can run past
    // its notational width, under the next measure's rehearsal mark.
    // MuseScore autoplaces the mark above the tempo; on a wide enough page we
    // slide it beside the tempo instead so both stay on one line (deliberate
    // departure for e-reader readability).
    let mut score = score_with_tempo("\u{ECA5} = 100");
    score.measures[0].multi_measure_rest = Some(4);
    for index in 1..4 {
        score.add_measure(rest_measure(index));
    }
    let mut measure = rest_measure(4);
    let segment = measure
        .segments
        .iter_mut()
        .find(|segment| segment.kind == SegmentType::ChordRest)
        .expect("chord/rest segment");
    segment.add_annotation(
        Track::from_raw(0),
        Annotation::RehearsalMark(RehearsalMark::new("Strophe 1")),
    );
    score.add_measure(measure);

    let page = Engraver::new(&score, PageSpec::for_px(1200, 400, 1.0))
        .expect("engrave")
        .page(0);
    let mark = ink_bounds(&page, ItemKind::RehearsalMark);
    let tempo = ink_bounds(&page, ItemKind::Tempo);
    assert!(
        mark.0 >= tempo.2,
        "the mark must sit right of the tempo, not above it: mark={mark:?} tempo={tempo:?}"
    );
    assert!(
        mark.1 < tempo.3 && tempo.1 < mark.3,
        "the mark and the tempo must share one line: mark={mark:?} tempo={tempo:?}"
    );
}

#[test]
fn a_mark_with_a_negative_offset_still_slides_beside_an_mmrest_tempo() {
    // The Douce nuit witness carries a negative x offset on the mark: its
    // ink starts left of the tempo's while running under it. The overlap
    // test must not require the tempo to start left of the mark, and the
    // slide must account for the offset applied before the drawn ink.
    // MuseScore's `XmlReader::readPoint` defaults a missing y to 0, which now
    // replaces rehearsalMarkPosAbove (-2 sp) and lifts the mark off the tempo
    // line; y = -2 sp is the style value, isolating the horizontal offset.
    let mut score = score_with_tempo("\u{ECA5} = 100");
    score.measures[0].multi_measure_rest = Some(4);
    let track = Track::from_raw(0);
    for index in 1..4 {
        score.add_measure(rest_measure(index));
    }
    // The mark sits later in the compressed measure, under the tempo's ink,
    // its left edge before the tempo's start; the negative user offset of
    // the witness then pushes the drawn ink further left.
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    segment.set_element(
        track,
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    segment.add_annotation(
        track,
        Annotation::RehearsalMark(RehearsalMark::new("Strophe 1")),
    );
    segment.annotations.last_mut().expect("mark").offset = Some(UserOffset { x: -3.7, y: -2.0 });
    score.measures[0].add_segment(segment);

    let page = Engraver::new(&score, PageSpec::for_px(1200, 400, 1.0))
        .expect("engrave")
        .page(0);
    let mark = ink_bounds(&page, ItemKind::RehearsalMark);
    let tempo = ink_bounds(&page, ItemKind::Tempo);
    assert!(
        mark.0 >= tempo.2,
        "the mark must clear the tempo's ink, not overlap it: mark={mark:?} tempo={tempo:?}"
    );
    assert!(
        mark.1 < tempo.3 && tempo.1 < mark.3,
        "the mark and the tempo must share one line: mark={mark:?} tempo={tempo:?}"
    );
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
    // `TLayout::layoutTempoText` (`tlayout.cpp:5565-5576`): a tempo on the
    // first chord/rest of a measure moves over the preceding TimeSig segment,
    // as MuseScore 4.7.4 does (the old expectation of the notehead x was
    // contradicted by the 4.7.4 reference).
    let time_sig_left = page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::TimeSig)
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.0)
        .min()
        .expect("the time signature");
    let left = tempo
        .iter()
        .filter_map(|item| item.bbox(&page))
        .map(|box_| box_.0)
        .min()
        .expect("tempo left edge");
    assert!(
        (left - time_sig_left).abs() <= 1024,
        "tempo text must start over the time signature: left={left}, time sign={time_sig_left}"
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
