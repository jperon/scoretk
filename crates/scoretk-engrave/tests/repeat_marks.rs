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

//! Repeat marks (`Measure::repeat_marks`) must be engraved, not only exported:
//! a segno/coda marker is a SMuFL glyph at the start of its measure, and the
//! text markers and jumps (`Fine`, `D.S. al Fine`…) are Edwin text right
//! aligned on the measure's end bar line, above the top staff of the system.
//!
//! Regression scene: two 1/1 measures, a segno in the first, `Fine` and
//! `D.S. al Fine` in the second, over the final bar line.

use scoretk_core::model::{
    BarLine, BarLineType, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, Fraction,
    Jump, KeySig, Marker, MarkerType, Measure, Note, Part, Placement, RepeatMark, Score, Segment,
    SegmentItem, SegmentType, Spanner, SpannerAnchor, SpannerType, Staff, StaffBracket,
    StemDirection, TimeSig, Track, VoltaInfo,
};
use scoretk_engrave::{DisplayList, Engraver, Geometry, ItemKind, PageSpec};
use std::collections::BTreeMap;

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
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(1, 1)));
    measure.add_segment(time);
}

/// Repeat dots are SMuFL `repeatDot` glyphs (not rectangles): MuseScore's
/// `drawDots` emits that symbol twice, so the geometry oracle ignores them as
/// bar lines just as it ignores MuseScore's dot paths.
fn is_repeat_dot(item: &scoretk_engrave::DisplayItem) -> bool {
    let Some(index) = scoretk_smufl::glyph_index("repeatDot") else {
        return false;
    };
    matches!(item.geometry, Geometry::Glyph { glyph, .. } if glyph == index)
}

/// Horizontal extent of a bar-line rectangle, if the item is a stroke.
fn stroke_width(item: &scoretk_engrave::DisplayItem) -> Option<i32> {
    match item.geometry {
        Geometry::Rect { w, h, .. }
            if item.kind == ItemKind::BarLine && h > scoretk_engrave::SP =>
        {
            Some(w)
        }
        _ => None,
    }
}

fn rest_measure(number: usize) -> Measure {
    let mut measure = Measure::new(number, Fraction::new(number as i64, 1), Fraction::new(1, 1));
    header_segments(&mut measure);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::full_measure_rest()),
    );
    measure.add_segment(segment);
    measure
}

/// One 1/4 measure with a top-line note and an up stem reaching above the
/// staff; `Fine` is right-aligned on the same measure's bar line.
fn fine_over_high_stem_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(1, 4));
    header_segments(&mut measure);
    let note = score.add_note(Note::new(77, 13));
    let mut chord = Chord::default();
    chord.notes.push(note);
    chord.engraving.stem = StemDirection::Up;
    let mut chord_rest = ChordRest::chord(Duration::quarter());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    measure.repeat_marks.push(marker(MarkerType::Fine, "Fine"));
    score.add_measure(measure);
    score
}

/// One 4/4 measure with a double bar line inside it, as a MusicXML
/// `<barline location="middle"><bar-style>light-light</bar-style>` or a
/// LilyPond `\bar "||"` on beat 2.
fn mid_measure_bar_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 4));
    header_segments(&mut measure);
    let mut before = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    before.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::quarter())),
    );
    measure.add_segment(before);
    let mut bar = Segment::new(SegmentType::BarLine, Fraction::new(1, 4), 1);
    bar.set_element(
        Track::from_raw(0),
        SegmentItem::BarLine(BarLine::new(BarLineType::Double)),
    );
    measure.add_segment(bar);
    let mut after = Segment::new(SegmentType::ChordRest, Fraction::new(1, 4), 1);
    after.set_element(
        Track::from_raw(0),
        SegmentItem::ChordRest(ChordRest::rest(Duration::half())),
    );
    measure.add_segment(after);
    score.add_measure(measure);
    score
}

#[test]
fn a_double_bar_line_inside_a_measure_is_drawn() {
    let score = mid_measure_bar_score();
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let final_bar = end_bar_x(&list);
    let thin: Vec<i32> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. }
                if item.kind == ItemKind::BarLine
                    && w == scoretk_engrave::style::THIN_BARLINE_WIDTH =>
            {
                Some(x + w / 2)
            }
            _ => None,
        })
        .collect();
    let mut mid = thin
        .iter()
        .copied()
        .filter(|x| *x < final_bar - 3 * scoretk_engrave::SP / 2)
        .collect::<Vec<_>>();
    mid.sort_unstable();
    assert_eq!(
        mid.len(),
        2,
        "a mid-measure double bar line must draw two thin strokes, got {mid:?}"
    );
    // `barLineWidth`: `doubleBarDistance` separates the strokes' edges.
    assert_eq!(
        mid[1] - mid[0] - scoretk_engrave::style::THIN_BARLINE_WIDTH,
        scoretk_engrave::style::BARLINE_SEPARATION,
        "the two strokes must be separated like a normal double bar line"
    );
}

/// One incomplete 3/4 measure holding only a half note, closed by a
/// `|.` (`light-heavy`) segment right after it: no chord/rest follows the
/// bar line, so that segment *is* the measure's closing bar line. The model
/// still carries its generated `EndBarLine` segment at the measure end, as
/// `create_measures` adds it to every measure.
///
/// Regression scene: page 1 of `R-P-Morandi-Courons-à-la-fête.ly`, measure 25.
fn trailing_bar_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(3, 4));
    header_segments(&mut measure);
    let note = score.add_note(Note::new(77, 13));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut chord_rest = ChordRest::chord(Duration::half());
    chord_rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
    measure.add_segment(segment);
    let mut bar = Segment::new(SegmentType::BarLine, Fraction::new(1, 2), 1);
    bar.set_element(
        Track::from_raw(0),
        SegmentItem::BarLine(BarLine::new(BarLineType::End)),
    );
    measure.add_segment(bar);
    let mut end = Segment::new(SegmentType::EndBarLine, Fraction::new(3, 4), 1);
    end.set_element(
        Track::from_raw(0),
        SegmentItem::BarLine(BarLine::new(BarLineType::Normal)),
    );
    measure.add_segment(end);
    score.add_measure(measure);
    score
}

/// A bar line placed at the end of a measure's content closes that measure:
/// it must be engraved once, in place of the end bar line, and not beside it
/// (the regression drew « thin, thick, thin, thick » at the end of Morandi
/// page 1).
#[test]
fn a_bar_line_that_closes_a_measure_replaces_the_end_bar_line() {
    let score = trailing_bar_score();
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let strokes: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, h, .. }
                if item.kind == ItemKind::BarLine
                    && h >= 3 * scoretk_engrave::SP
                    && (w == scoretk_engrave::style::THIN_BARLINE_WIDTH
                        || w == scoretk_engrave::style::THICK_BARLINE_WIDTH) =>
            {
                Some((x, w))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        strokes.len(),
        2,
        "the closing bar line must be drawn once instead of both bar lines: {strokes:?}"
    );
    let thin = strokes
        .iter()
        .find(|(_, w)| *w == scoretk_engrave::style::THIN_BARLINE_WIDTH)
        .expect("the thin stroke of the closing bar line");
    let thick = strokes
        .iter()
        .find(|(_, w)| *w == scoretk_engrave::style::THICK_BARLINE_WIDTH)
        .expect("the thick stroke of the closing bar line");
    assert_eq!(
        thick.0 - (thin.0 + scoretk_engrave::style::THIN_BARLINE_WIDTH),
        scoretk_engrave::style::BARLINE_SEPARATION,
        "the closing `|.` keeps its own type: one thin stroke followed by one thick"
    );
}

/// Un `\repeat segno` dont le corps commence sur la levée : le segno est un
/// `SegnoMarkEvent` envoyé au début du corps (`lily/repeat-styler.cc:131-137`),
/// ici à la deuxième note d'une mesure 3/4, et non sur sa barre de début.
fn segno_sur_levee_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));

    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(3, 4));
    header_segments(&mut measure);
    for (index, duration) in [Duration::quarter(), Duration::half()]
        .into_iter()
        .enumerate()
    {
        let note = score.add_note(Note::new(77, 13));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut chord_rest = ChordRest::chord(duration);
        chord_rest.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(
            SegmentType::ChordRest,
            if index == 0 {
                Fraction::ZERO
            } else {
                Fraction::new(1, 2)
            },
            1,
        );
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(chord_rest));
        measure.add_segment(segment);
    }
    let mut segno = marker(MarkerType::Segno, "");
    if let RepeatMark::Marker(ref mut value) = segno {
        value.tick = Some(Fraction::new(1, 2));
    }
    measure.repeat_marks.push(segno);
    score.add_measure(measure);
    score
}

#[test]
fn segno_est_grave_sur_la_levee_pas_au_debut_de_mesure() {
    let score = segno_sur_levee_score();
    let list = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    let centre = |kind| {
        list.items
            .iter()
            .filter(|item| item.kind == kind)
            .filter_map(|item| item.bbox(&list).map(|b| (b.0 + b.2) / 2))
            .collect::<Vec<_>>()
    };
    let noteheads = centre(ItemKind::Notehead);
    let segno = centre(ItemKind::Marker);
    assert_eq!(noteheads.len(), 2, "{noteheads:?}");
    assert_eq!(segno.len(), 1, "{segno:?}");
    assert!(
        segno[0] > noteheads[0] + 4 * scoretk_engrave::SP,
        "le segno doit suivre la levée, pas la barre de début : segno={} notes={segno:?}/{noteheads:?}",
        segno[0]
    );
    assert!(
        (segno[0] - noteheads[1]).abs() <= 2 * scoretk_engrave::SP,
        "le segno doit être centré sur la levée : {} vs {}",
        segno[0],
        noteheads[1]
    );
}

#[test]
fn repeat_marks_follow_lyric_size() {
    use scoretk_engrave::PageSpec;
    let score = repeat_score();
    // Default: no override, text size is the style's 10 pt.
    let default_page = Engraver::from_score(&score).unwrap().page(0);
    let default_jump_size: i32 = default_page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Jump)
        .filter_map(|item| match item.geometry {
            Geometry::Text { size, .. } => Some(size),
            _ => None,
        })
        .next()
        .expect("a Jump text");
    // Verovio mode: the jump text must grow with the lyric em.
    let spec = PageSpec {
        lyric_em_override: Some(scoretk_engrave::options::lyric_em_mei(6.0)),
        ..PageSpec::default()
    };
    let override_page = Engraver::new(&score, spec).unwrap().page(0);
    let override_jump_size: i32 = override_page
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Jump)
        .filter_map(|item| match item.geometry {
            Geometry::Text { size, .. } => Some(size),
            _ => None,
        })
        .next()
        .expect("a Jump text");
    assert!(
        override_jump_size > default_jump_size,
        "Jump text must follow lyric size ({} -> {})",
        default_jump_size,
        override_jump_size
    );
    assert_eq!(
        override_jump_size,
        scoretk_engrave::options::lyric_em_mei(6.0),
        "Jump text must equal the lyric em in Verovio mode"
    );
}

fn marker(kind: MarkerType, text: &str) -> RepeatMark {
    RepeatMark::Marker(Marker {
        kind,
        label: match kind {
            MarkerType::Segno => "segno".to_owned(),
            MarkerType::Fine => "fine".to_owned(),
            _ => String::new(),
        },
        text: text.to_owned(),
        placement: Placement::Above,
        track: Track::from_raw(0),
        tick: None,
        visible: true,
    })
}

fn repeat_score() -> Score {
    repeat_score_with_staves(1)
}

fn repeat_score_with_staves(staves: usize) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    for _ in 0..staves {
        score.add_staff_with(part, Staff::new(part));
    }

    let mut first = rest_measure(0);
    first.repeat_marks.push(marker(MarkerType::Segno, ""));
    score.add_measure(first);

    let mut last = rest_measure(1);
    last.end_bar_line = BarLineType::End;
    last.repeat_marks.push(marker(MarkerType::Fine, "Fine"));
    last.repeat_marks.push(RepeatMark::Jump(Jump::new(
        "D.S. al Fine",
        "segno",
        "fine",
        "",
        Placement::Above,
        Track::from_raw(0),
    )));
    score.add_measure(last);
    score
}

/// Duplicates every measure's marks, as the LilyPond reader does for a mark
/// printed in several voices/staves of the same measure.
fn duplicate_marks(score: &mut Score, times: usize) {
    for measure in &mut score.measures {
        let marks = measure.repeat_marks.clone();
        for _ in 1..times {
            measure.repeat_marks.extend(marks.iter().cloned());
        }
    }
}

/// Bar-line centre of the last drawn bar line (the final one of the system).
fn end_bar_x(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, h, .. }
                if item.kind == ItemKind::BarLine && h >= 3 * scoretk_engrave::SP =>
            {
                Some(x + w)
            }
            _ => None,
        })
        .max()
        .expect("final bar line")
}

/// Top line of the first (and only) staff.
fn staff_top(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, .. } if item.kind == ItemKind::StaffLine => Some(y),
            _ => None,
        })
        .expect("staff lines")
}

fn items_of_kind<'a>(list: &'a DisplayList, class: &str) -> Vec<&'a scoretk_engrave::DisplayItem> {
    list.items
        .iter()
        .filter(|item| item.kind.as_str() == class)
        .collect()
}

#[test]
fn a_segno_marker_is_a_glyph_at_the_start_of_its_measure() {
    let score = repeat_score();
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let marker = items_of_kind(&list, "Marker");

    let segno = marker
        .iter()
        .find(|item| list.glyph_name(item) == Some("segno"))
        .expect("segno glyph in class Marker");
    let (left, _top, right, bottom) = segno.bbox(&list).expect("segno box");
    assert!(left > 0, "segno must sit inside the page, got x={left}");
    assert!(right - left > 0);
    assert!(
        bottom < staff_top(&list),
        "segno must be above the staff, bottom={bottom} staff={}",
        staff_top(&list)
    );
}

#[test]
fn text_markers_and_jumps_are_right_aligned_on_the_end_bar_line() {
    let score = repeat_score();
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let bar = end_bar_x(&list);
    let staff = staff_top(&list);

    for class in ["Marker", "Jump"] {
        let texts: Vec<_> = items_of_kind(&list, class)
            .into_iter()
            .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
            .collect();
        assert!(
            !texts.is_empty(),
            "no text drawn with class {class}: repeat marks stay unengraved"
        );
        let right = texts
            .iter()
            .filter_map(|item| item.bbox(&list).map(|box_| box_.2))
            .max()
            .expect("text box");
        assert!(
            (right - bar).abs() <= scoretk_engrave::SP / 2,
            "{class} text must end on the bar line: right={right}, bar={bar}"
        );
        for item in &texts {
            let (_, _, _, bottom) = item.bbox(&list).expect("text box");
            assert!(
                bottom < staff,
                "{class} text must be above the staff: bottom={bottom}, staff={staff}"
            );
        }
    }
}

#[test]
fn marks_repeated_by_several_voices_and_staves_are_drawn_once() {
    // The LilyPond reader appends the same mark for every voice that carries
    // it: a four-voice score ends up with four identical `RepeatMark`s in one
    // measure. The engraver must draw one symbol/text run per visual mark,
    // on the top staff only, and must not lose the jump.
    let mut score = repeat_score_with_staves(2);
    duplicate_marks(&mut score, 4);
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);

    let marker = items_of_kind(&list, "Marker");
    let segnos = marker
        .iter()
        .filter(|item| list.glyph_name(item) == Some("segno"))
        .count();
    assert_eq!(segnos, 1, "a segno copied per voice must be drawn once");

    let fine: Vec<_> = marker
        .iter()
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .collect();
    assert_eq!(
        fine.len(),
        "Fine".chars().count(),
        "the Fine text run must appear once, not once per voice"
    );

    let jumps = items_of_kind(&list, "Jump");
    assert_eq!(
        jumps.len(),
        "D.S. al Fine"
            .chars()
            .filter(|c| !c.is_whitespace())
            .count(),
        "the jump must be engraved exactly once"
    );
}

#[test]
fn a_repeat_text_is_placed_above_the_tallest_staff_ink() {
    // The north skyline must be read at its highest *top* edge: a tall up
    // stem starts near the staff and reaches above the default 2 sp repeat
    // position. Reading only the lowest bottom edge (as the lyric helper
    // does for the south skyline) left "Fine" on the stem.
    //
    // Minimum measure width stretches only ChordRest springs
    // (`HorizontalSpacing::stretchMeasureToTargetWidth`,
    // `horizontalspacing.cpp:1075-1085`), which pushes the end bar line and
    // the right-aligned Fine text away from the note stem on this narrow
    // 1/4 measure. Disable the minimum width so the stem and the text keep
    // the horizontal overlap this skyline assertion exercises.
    let score = fine_over_high_stem_score();
    let spec = PageSpec {
        min_measure_width: 0,
        ..PageSpec::default()
    };
    let engraver = Engraver::new(&score, spec).expect("engrave");
    let list = engraver.page(0);
    let marker_bottom = items_of_kind(&list, "Marker")
        .into_iter()
        .filter(|item| matches!(item.geometry, Geometry::Text { .. }))
        .filter_map(|item| item.bbox(&list).map(|box_| box_.3))
        .max()
        .expect("Fine text");
    let stem_top = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y.min(y + h)),
            _ => None,
        })
        .min()
        .expect("stem");
    assert!(
        marker_bottom < stem_top,
        "Fine must clear the stem: text bottom={marker_bottom}, stem top={stem_top}"
    );
}

#[test]
fn a_double_bar_line_is_not_drawn_like_a_final_one() {
    let mut score = repeat_score();
    score.measures[0].end_bar_line = BarLineType::Double;
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let mut thin = 0;
    let mut thick = 0;
    for item in &list.items {
        if item.kind != ItemKind::BarLine {
            continue;
        }
        if let Geometry::Rect { w, .. } = item.geometry {
            if w == scoretk_engrave::style::THIN_BARLINE_WIDTH {
                thin += 1;
            } else if w == scoretk_engrave::style::THICK_BARLINE_WIDTH {
                thick += 1;
            }
        }
    }
    assert_eq!(thick, 1, "a final bar line carries one thick stroke");
    assert!(
        thin >= 3,
        "the double bar line and the final thin stroke must stay distinct, got {thin} thin strokes"
    );
}

#[test]
fn start_repeat_at_an_inner_measure_boundary_is_drawn() {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let first = rest_measure(0);
    score.add_measure(first);
    let mut second = rest_measure(1);
    second.start_bar_line = BarLineType::StartRepeat;
    score.add_measure(second);
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let dots = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine && is_repeat_dot(item))
        .count();
    assert_eq!(dots, 2, "start-repeat dots at the inner boundary");
}

#[test]
fn repeat_bar_lines_carry_a_heavy_stroke_and_dots() {
    let mut score = repeat_score();
    score.measures[0].start_bar_line = BarLineType::StartRepeat;
    score.measures[1].end_bar_line = BarLineType::EndRepeat;
    score.measures[1].repeat_count = 2;

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let mut thin = 0;
    let mut thick = 0;
    let mut dots = 0;
    for item in &list.items {
        if item.kind != ItemKind::BarLine {
            continue;
        }
        if let Some(width) = stroke_width(item) {
            if width == scoretk_engrave::style::THIN_BARLINE_WIDTH {
                thin += 1;
            } else if width == scoretk_engrave::style::THICK_BARLINE_WIDTH {
                thick += 1;
            }
        } else if is_repeat_dot(item) {
            dots += 1;
        }
    }
    assert!(thick >= 2, "|: and :| need a heavy stroke each: {thick}");
    assert!(thin >= 2, "|: and :| need a thin stroke each: {thin}");
    assert_eq!(dots, 4, "two dots on each repeat bar line");
}

#[test]
fn a_volta_draws_its_bracket_over_the_spanned_measures() {
    let mut score = repeat_score();
    let mut volta = Spanner::new(
        SpannerType::Volta,
        SpannerAnchor::new(Fraction::ZERO, Track::from_raw(0)),
        SpannerAnchor::new(Fraction::new(2, 1), Track::from_raw(0)),
    );
    volta.text = Some("1.".to_owned());
    volta.volta = Some(VoltaInfo {
        endings: vec![1],
        closed: true,
    });
    score.add_spanner(volta);

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let brackets: Vec<i32> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Rect { w, h, .. }
                if item.kind == ItemKind::Volta
                    && w > scoretk_engrave::SP
                    && h < scoretk_engrave::SP / 4 =>
            {
                Some(w)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        brackets.len(),
        1,
        "one bracket for the one volta: {brackets:?}"
    );
    assert!(
        brackets[0] > scoretk_engrave::SP * 4,
        "the bracket spans both measures: {}",
        brackets[0]
    );
    let label_kinds: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .map(|item| item.geometry)
        .collect();
    assert!(
        label_kinds
            .iter()
            .any(|geometry| matches!(geometry, Geometry::Text { .. })),
        "the label is drawn with the bracket: {label_kinds:?}"
    );
}

fn volta_spanner(text: &str, start: i64, end: i64, closed: bool) -> Spanner {
    let mut spanner = Spanner::new(
        SpannerType::Volta,
        SpannerAnchor::new(Fraction::new(start, 1), Track::from_raw(0)),
        SpannerAnchor::new(Fraction::new(end, 1), Track::from_raw(0)),
    );
    spanner.text = Some(text.to_owned());
    spanner.volta = Some(VoltaInfo {
        endings: vec![1],
        closed,
    });
    spanner
}

type VoltaRect = (i32, i32, i32, i32);
type VoltaHook = (i32, i32);

/// Horizontal brackets and vertical hooks, in their drawing order.
fn volta_geometry(list: &DisplayList) -> (Vec<VoltaRect>, Vec<VoltaHook>) {
    let mut lines = Vec::new();
    let mut hooks = Vec::new();
    for item in &list.items {
        if item.kind != ItemKind::Volta {
            continue;
        }
        if let Geometry::Rect { x, y, w, h } = item.geometry {
            if w > scoretk_engrave::SP && h < scoretk_engrave::SP / 4 {
                lines.push((x, y, w, h));
            } else if w <= scoretk_engrave::style::THIN_BARLINE_WIDTH && h >= scoretk_engrave::SP {
                hooks.push((x, y));
            }
        }
    }
    (lines, hooks)
}

#[test]
fn a_closed_volta_has_both_hooks_and_its_label_inside_the_bracket() {
    let mut score = repeat_score();
    score.add_spanner(volta_spanner("1.", 0, 2, true));
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let (lines, hooks) = volta_geometry(&list);
    assert_eq!(lines.len(), 1, "one horizontal bracket: {lines:?}");
    assert_eq!(
        hooks.len(),
        2,
        "a hook at each end of a closed volta: {hooks:?}"
    );
    let (x, y, w, _) = lines[0];
    let width = scoretk_engrave::style::THIN_BARLINE_WIDTH;
    assert!(
        (hooks[0].0 + width / 2 - x).abs() <= width,
        "left hook on the bracket start"
    );
    assert!(
        (hooks[1].0 + width / 2 - (x + w)).abs() <= width,
        "right hook on the bracket end"
    );
    let label = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Volta)
        .filter_map(|item| match item.geometry {
            Geometry::Text { x, y, .. } => Some((x, y)),
            _ => None,
        })
        .next()
        .expect("volta label");
    assert!(
        label.0 > x && label.0 < x + w,
        "the number sits just inside the opening hook"
    );
    assert!(label.1 >= y, "the number sits below the horizontal line");
}

#[test]
fn the_last_volta_keeps_its_right_end_open() {
    let mut score = repeat_score();
    score.add_spanner(volta_spanner("1.", 0, 1, true));
    score.add_spanner(volta_spanner("2.", 1, 2, false));
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let (lines, hooks) = volta_geometry(&list);
    assert_eq!(lines.len(), 2, "one bracket per volta: {lines:?}");
    let width = scoretk_engrave::style::THIN_BARLINE_WIDTH;
    assert_eq!(
        hooks.len(),
        3,
        "two openings and one closing hook: {hooks:?}"
    );
    let mut by_x: Vec<_> = hooks.iter().map(|hook| hook.0).collect();
    by_x.sort_unstable();
    for (index, (x, _, _, _)) in lines.iter().enumerate() {
        assert!(
            by_x.iter()
                .any(|hook| (hook + width / 2 - x).abs() <= width),
            "volta {index} opens with a hook"
        );
    }
    let last_end = lines[1].0 + lines[1].2;
    let last_hooks = by_x
        .iter()
        .filter(|hook| (**hook + width / 2 - last_end).abs() <= width)
        .count();
    assert_eq!(last_hooks, 0, "the last volta has no right hook");
}

#[test]
fn a_volta_at_a_system_start_begins_after_the_clef() {
    let mut score = repeat_score();
    score.add_spanner(volta_spanner("1.", 0, 2, true));
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let clef_right = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Clef)
        .filter_map(|item| item.bbox(&list))
        .map(|(_, _, x, _)| x)
        .max()
        .expect("a generated clef");
    let (lines, hooks) = volta_geometry(&list);
    assert_eq!(lines.len(), 1, "one bracket: {lines:?}");
    assert!(
        lines[0].0 >= clef_right,
        "the bracket starts after the clef/key header: bracket={}, clef right={clef_right}",
        lines[0].0
    );
    assert_eq!(hooks.len(), 2, "the bracket is hooked at both ends");
}

#[test]
fn a_volta_continuing_on_the_next_system_has_no_second_label() {
    let mut score = repeat_score();
    score.measures[0].line_break = true;
    score.add_spanner(volta_spanner("1.", 0, 2, true));
    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let (lines, hooks) = volta_geometry(&list);
    assert_eq!(lines.len(), 2, "one bracket per system: {lines:?}");
    // `TLayout::layoutTextLineBaseSegment` (`tlayout.cpp:5917-5940`): the
    // begin hook belongs to SINGLE/BEGIN segments only, so the continuation
    // on the second system has the closing hook but no left hook.
    assert_eq!(
        hooks.len(),
        2,
        "an opening hook on the first system and the closing hook on the last one"
    );
    let mut baselines: Vec<i32> = items_of_kind(&list, "Volta")
        .into_iter()
        .filter_map(|item| match item.geometry {
            Geometry::Text { y, .. } => Some(y),
            _ => None,
        })
        .collect();
    baselines.sort_unstable();
    baselines.dedup();
    assert_eq!(
        baselines.len(),
        1,
        "only the system where the volta starts is labelled: {baselines:?}"
    );
}

/// A repeat sign must keep MuseScore's ink proportions: 0.55 sp thick,
/// 0.18 sp thin, 0.37 sp between ink edges, and SMuFL `repeatDot` glyphs
/// centred in the 2nd and 3rd spaces (±0.5 sp from the middle line).
///
/// // Port of `tdraw.cpp`'s `draw(BarLine*)` and `drawDots` (v4.7.4), measured
/// on MuseScore's SVG of `v4/repeat65.mscx`: staff spacing 83.33, thin
/// stroke 15.00, thick stroke 45.83, stroke centres 61.25 apart (0.735 sp),
/// dot-to-thin gap 30.81 (0.37 sp), dot centres at +1.5 sp and +2.5 sp.
#[test]
fn repeat_barline_has_musescore_stroke_and_dot_geometry() {
    use scoretk_engrave::style::{
        BARLINE_SEPARATION, REPEAT_DOT_SEPARATION, SP, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH,
    };

    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = rest_measure(0);
    measure.start_bar_line = BarLineType::StartRepeat;
    measure.end_bar_line = BarLineType::EndRepeat;
    score.add_measure(measure);

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let top = list
        .items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, .. } if item.kind == ItemKind::StaffLine => Some(y),
            _ => None,
        })
        .expect("staff line");
    // Staff-line rects are centred on their line, so their top edge is
    // half a stroke above the staff's top line.
    let staff_top = top + scoretk_engrave::strokes::Strokes::default().staff_line_width / 2;
    let staff_height = 4 * SP;
    let smufl_dot = scoretk_smufl::glyph("repeatDot").expect("SMuFL repeatDot");
    let dot_width = scoretk_smufl::units_to_fixed(smufl_dot.bbox[2] - smufl_dot.bbox[0]);

    let mut strokes: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::BarLine, Geometry::Rect { x, w, h, .. }) if h == staff_height => {
                Some((x, w))
            }
            _ => None,
        })
        .collect();
    strokes.sort_unstable();
    let mut dots: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { x, y, .. }
                if item.kind == ItemKind::BarLine && is_repeat_dot(item) =>
            {
                Some((x, y))
            }
            _ => None,
        })
        .collect();
    dots.sort_unstable();

    assert_eq!(
        strokes.len(),
        4,
        "one thick and one thin per sign: {strokes:?}"
    );
    assert_eq!(dots.len(), 4, "two dots per sign: {dots:?}");
    assert_eq!(strokes[0].1, THICK_BARLINE_WIDTH, "|: thick stroke");
    assert_eq!(strokes[1].1, THIN_BARLINE_WIDTH, "|: thin stroke");
    assert_eq!(strokes[2].1, THIN_BARLINE_WIDTH, ":| thin stroke");
    assert_eq!(strokes[3].1, THICK_BARLINE_WIDTH, ":| thick stroke");

    // Edge-to-edge gaps, not centre-to-centre offsets: the old code glued
    // the thick stroke to the thin one (5 fixed units instead of 379).
    // Odd stroke widths round by at most one fixed unit (0.001 sp).
    let gap = |actual: i32, expected: i32, what: &str| {
        assert!(
            (actual - expected).abs() <= 1,
            "{what}: gap {actual}, expected {expected}"
        );
    };
    gap(
        strokes[1].0 - (strokes[0].0 + strokes[0].1),
        BARLINE_SEPARATION,
        "thick-to-thin gap of |:",
    );
    gap(
        strokes[3].0 - (strokes[2].0 + strokes[2].1),
        BARLINE_SEPARATION,
        "thin-to-thick gap of :|",
    );

    // Dots are sorted by x: `|:` is at the system's left, `:|` at the
    // measure's right end. Their ink must clear the thin stroke by one
    // SMuFL gap on each side.
    gap(
        strokes[2].0 - (dots[2].0 + dot_width),
        REPEAT_DOT_SEPARATION,
        ":| dot-to-stroke gap",
    );
    gap(
        dots[0].0 - (strokes[1].0 + strokes[1].1),
        REPEAT_DOT_SEPARATION,
        "|: stroke-to-dot gap",
    );

    let centre = staff_top + staff_height / 2;
    for &(x, y) in &dots {
        assert!(
            y == centre - SP / 2 || y == centre + SP / 2,
            "dot at x={x}, y={y} must sit at the 2nd/3rd space centres \
             {}/{} (staff top {staff_top})",
            centre - SP / 2,
            centre + SP / 2
        );
    }
    assert_eq!(dots[0].1, centre - SP / 2);
    assert_eq!(dots[1].1, centre + SP / 2);
    assert_eq!(dots[2].1, centre - SP / 2);
    assert_eq!(dots[3].1, centre + SP / 2);
}

/// `:|:` (end-start repeat) is the composition of `:|` and `|:`: three
/// strokes (thin, thick, thin) and two pairs of dots, with symmetric gaps
/// and the same 2nd/3rd-space dot centres.
#[test]
fn end_start_repeat_is_symmetric() {
    use scoretk_engrave::style::{
        BARLINE_SEPARATION, REPEAT_DOT_SEPARATION, SP, THICK_BARLINE_WIDTH, THIN_BARLINE_WIDTH,
    };

    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = rest_measure(0);
    measure.end_bar_line = BarLineType::EndStartRepeat;
    score.add_measure(measure);

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let top = list
        .items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { y, .. } if item.kind == ItemKind::StaffLine => Some(y),
            _ => None,
        })
        .expect("staff line");
    // Staff-line rects are centred on their line, so their top edge is
    // half a stroke above the staff's top line.
    let staff_top = top + scoretk_engrave::strokes::Strokes::default().staff_line_width / 2;
    let staff_height = 4 * SP;
    let smufl_dot = scoretk_smufl::glyph("repeatDot").expect("SMuFL repeatDot");
    let dot_width = scoretk_smufl::units_to_fixed(smufl_dot.bbox[2] - smufl_dot.bbox[0]);

    let mut strokes: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::BarLine, Geometry::Rect { x, w, h, .. }) if h == staff_height => {
                Some((x, w))
            }
            _ => None,
        })
        .collect();
    strokes.sort_unstable();
    let mut dots: Vec<(i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { x, y, .. }
                if item.kind == ItemKind::BarLine && is_repeat_dot(item) =>
            {
                Some((x, y))
            }
            _ => None,
        })
        .collect();
    dots.sort_unstable();

    assert_eq!(strokes.len(), 3, "thin, thick, thin: {strokes:?}");
    assert_eq!(dots.len(), 4, "two dots on each side: {dots:?}");
    assert_eq!(strokes[0].1, THIN_BARLINE_WIDTH);
    assert_eq!(strokes[1].1, THICK_BARLINE_WIDTH);
    assert_eq!(strokes[2].1, THIN_BARLINE_WIDTH);
    let gap = |actual: i32, expected: i32, what: &str| {
        assert!(
            (actual - expected).abs() <= 1,
            "{what}: gap {actual}, expected {expected}"
        );
    };
    for pair in strokes.windows(2) {
        gap(
            pair[1].0 - (pair[0].0 + pair[0].1),
            BARLINE_SEPARATION,
            "stroke pair of :|:",
        );
    }
    gap(
        strokes[0].0 - (dots[1].0 + dot_width),
        REPEAT_DOT_SEPARATION,
        "left dot-to-stroke gap",
    );
    gap(
        dots[2].0 - (strokes[2].0 + strokes[2].1),
        REPEAT_DOT_SEPARATION,
        "right stroke-to-dot gap",
    );
    let centre = staff_top + staff_height / 2;
    for &(_, y) in &dots {
        assert!(
            y == centre - SP / 2 || y == centre + SP / 2,
            "dots at {dots:?}"
        );
    }
}

/// At a system start MuseScore puts the clef/key/time header before the
/// start-repeat bar line (`measurelayout.cpp` / `repeat65`'s 4.7.4 SVG: clef
/// at 1187, `|:` at 3124). Drawing `|:` at the bare staff edge put its dots
/// on the clef glyph, especially once the dots got their full SMuFL gap.
#[test]
fn start_repeat_at_a_system_start_follows_the_header() {
    use scoretk_engrave::style::THICK_BARLINE_WIDTH;

    let mut score = Score::new();
    let part = score.add_part(Part::new("Part", "P."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = rest_measure(0);
    measure.start_bar_line = BarLineType::StartRepeat;
    score.add_measure(measure);

    let engraver = Engraver::new(&score, PageSpec::default()).expect("engrave");
    let list = engraver.page(0);
    let clef_x = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Clef)
        .and_then(|item| match item.geometry {
            Geometry::Glyph { x, .. } => Some(x),
            _ => None,
        })
        .expect("clef glyph");
    let smufl_clef = scoretk_smufl::glyph("gClef").expect("SMuFL gClef");
    let clef_right =
        clef_x + scoretk_smufl::units_to_fixed(smufl_clef.bbox[2] - smufl_clef.bbox[0]);
    let thick = list
        .items
        .iter()
        .filter_map(|item| match (item.kind, item.geometry) {
            (ItemKind::BarLine, Geometry::Rect { x, w, .. }) if w == THICK_BARLINE_WIDTH => Some(x),
            _ => None,
        })
        .min()
        .expect("start-repeat thick stroke");
    assert!(
        thick >= clef_right,
        "the start-repeat bar line must follow the clef: clef ends at {clef_right}, stroke at {thick}"
    );
    let dot_x = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Glyph { x, .. } if item.kind == ItemKind::BarLine && is_repeat_dot(item) => {
                Some(x)
            }
            _ => None,
        })
        .min()
        .expect("start-repeat dots");
    assert!(dot_x > clef_right, "dots must clear the clef: {dot_x}");
}

/// A PianoStaff: one part, two staves joined by a brace, with the bar line
/// shared between them (`barLineSpan`, as in a MuseScore grand staff).
/// The three repeat signs cover `|:`, `:|` and `:|:` in the same system.
fn piano_staff_repeat_score() -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Piano", "Pno."));
    let mut upper = Staff::new(part);
    upper.brackets.push(StaffBracket {
        kind: 1, // accolade
        span: 2,
        visible: true,
    });
    upper.bar_line_span = true;
    score.add_staff_with(part, upper);
    score.add_staff_with(part, Staff::new(part));

    let mut first = rest_measure(0);
    first.start_bar_line = BarLineType::StartRepeat;
    score.add_measure(first);
    let mut second = rest_measure(1);
    second.end_bar_line = BarLineType::EndRepeat;
    score.add_measure(second);
    let mut third = rest_measure(2);
    third.end_bar_line = BarLineType::EndStartRepeat;
    score.add_measure(third);
    score
}

/// Centres of the five engraved staff lines of one staff.
fn staff_line_centres(list: &DisplayList, staff: usize) -> Vec<i32> {
    let mut lines: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::StaffLine && item.source.staff() == Some(staff))
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some(y + h / 2),
            _ => None,
        })
        .collect();
    lines.sort_unstable();
    lines
}

/// Every repeat sign must put two dots in the 2nd and 3rd spaces of *each*
/// staff of the group, whatever that staff's magnitude. The strokes stay
/// shared: one spanning bar per sign, not one bar per staff.
fn assert_dots_on_every_staff(list: &DisplayList, staff_count: usize, dot_groups: usize) {
    let lines: Vec<Vec<i32>> = (0..staff_count)
        .map(|staff| staff_line_centres(list, staff))
        .collect();
    for (staff, staff_lines) in lines.iter().enumerate() {
        assert_eq!(
            staff_lines.len(),
            5,
            "staff {staff} must keep its five lines: {staff_lines:?}"
        );
    }

    let mut dots: BTreeMap<(i32, usize), Vec<i32>> = BTreeMap::new();
    for item in &list.items {
        if item.kind != ItemKind::BarLine || !is_repeat_dot(item) {
            continue;
        }
        if let Geometry::Glyph { x, y, .. } = item.geometry {
            let staff = item.source.staff().expect("a staff on the dot");
            dots.entry((x, staff)).or_default().push(y);
        }
    }
    assert_eq!(
        dots.len(),
        dot_groups,
        "one pair of dots per staff and per side of a repeat: {dots:?}"
    );
    for ((x, staff), mut ys) in dots {
        ys.sort_unstable();
        let staff_lines = &lines[staff];
        let step = (staff_lines[4] - staff_lines[0]) / 4;
        let expected = [staff_lines[0] + 3 * step / 2, staff_lines[0] + 5 * step / 2];
        assert_eq!(
            ys.len(),
            2,
            "staff {staff} at x={x} has {} dots: {ys:?}",
            ys.len()
        );
        assert!(
            // A small staff's magnitude (0.7) rounds each glyph's scaled
            // position by a few fixed units (0.001 sp).
            (ys[0] - expected[0]).abs() <= 4 && (ys[1] - expected[1]).abs() <= 4,
            "dots at x={x} on staff {staff} must sit in its 2nd/3rd spaces \
             {} and {}, got {ys:?} (lines {staff_lines:?})",
            expected[0],
            expected[1]
        );
    }

    // The group's strokes span from the top line of the first staff to the
    // bottom line of the last one: they are not repeated on each staff.
    let span = lines[1][4] - lines[0][0];
    let spanning: Vec<i32> = list
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::BarLine)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { y, h, .. } => Some((y, h)),
            _ => None,
        })
        .filter(|(_, h)| *h >= span - 1)
        .map(|(y, _)| y)
        .collect();
    assert!(
        spanning.len() >= 7,
        "|:, :| and :|: need seven spanning strokes: {spanning:?}"
    );
    assert!(
        spanning.iter().all(|&y| y == lines[0][0]),
        "spanned strokes start at the group's top line: {spanning:?}"
    );
}

#[test]
fn each_staff_of_a_piano_staff_gets_its_own_repeat_dots() {
    let score = piano_staff_repeat_score();
    let list = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    // |: and :| have one pair per staff, :|: has one pair on each side:
    // (1 + 1 + 2) x 2 staves = 8 groups of dots.
    assert_dots_on_every_staff(&list, 2, 8);
}

#[test]
fn repeat_dots_follow_a_reduced_staff_magnitude() {
    let mut score = piano_staff_repeat_score();
    // An ossia/cue staff inside the group: its spatium (and therefore its
    // interline spaces) is smaller than the first staff's.
    score.staves[1].small = true;
    let list = Engraver::new(&score, PageSpec::default())
        .expect("engrave")
        .page(0);
    assert!(
        staff_line_centres(&list, 1)[1] - staff_line_centres(&list, 1)[0]
            < staff_line_centres(&list, 0)[1] - staff_line_centres(&list, 0)[0]
    );
    assert_dots_on_every_staff(&list, 2, 8);
}
