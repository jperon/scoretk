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

//! Stroke widths and beam lengths read from the score style: a 3.x file, a
//! 4.x file, an explicit `<Style>` value and a reduced staff.

use scoretk_core::model::{
    BeamMode, Chord, ChordRest, ChordRestKind, Clef, ClefType, Duration, DurationType, Fraction,
    Hairpin, HairpinType, Measure, Note, NoteId, Part, Placement, Score, Segment, SegmentItem,
    SegmentType, Slur, Spanner, SpannerAnchor, SpannerNotation, SpannerType, Staff, StemDirection,
    StyleSettings, TimeSig, Track,
};
use scoretk_engrave::strokes::Strokes;
use scoretk_engrave::{DisplayList, EngraveOptions, Engraver, Geometry, ItemKind, SP};
use scoretk_musescore_import::{read::read_score, MsczContainer};

fn score_note(version: &str, style: &str, pitch: u8) -> Score {
    let mscx = format!(
        r#"<museScore version="{version}"><Score>{style}
        <Part><Staff id="1"/></Part>
        <Staff id="1"><Measure><voice><Chord>
          <durationType>quarter</durationType>
          <Note><pitch>{pitch}</pitch></Note>
        </Chord></voice></Measure></Staff>
        </Score></museScore>"#
    );
    let container = MsczContainer::from_bytes(mscx.as_bytes()).expect("container");
    read_score(&container).expect("score")
}

fn score(version: &str, style: &str) -> Score {
    score_note(version, style, 67)
}

fn render(score: &Score, options: &EngraveOptions) -> DisplayList {
    Engraver::from_score_with_options(score, options)
        .expect("engrave")
        .page(0)
}

fn staff_line_height(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { h, .. } if item.kind == ItemKind::StaffLine => Some(h),
            _ => None,
        })
        .expect("staff line")
}

fn stem_rect(list: &DisplayList) -> (i32, i32) {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } if item.kind == ItemKind::Stem => Some((x, w)),
            _ => None,
        })
        .expect("stem")
}

fn head_right(list: &DisplayList) -> i32 {
    list.items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(list))
        .expect("notehead")
        .2
}

#[test]
fn legacy_3x_file_reads_the_inherited_stem_and_staff_line_widths() {
    let score = score("3.01", "");
    assert_eq!(score.engraving.style.stem_width_sp, 0.13);
    assert_eq!(score.engraving.style.staff_line_width_sp, 0.08);
    let list = render(&score, &EngraveOptions::default());
    let strokes = Strokes::from_style(&score.engraving.style);
    assert_eq!(stem_rect(&list).1, strokes.stem_width);
    assert_eq!(staff_line_height(&list), strokes.staff_line_width);
    // `tlayout.cpp:5143-5215`: an up stem ends on the head's right edge.
    let (stem_x, stem_w) = stem_rect(&list);
    assert_eq!(stem_x + stem_w, head_right(&list));
}

#[test]
fn v4_file_keeps_the_4_7_4_stroke_widths() {
    let score = score("4.00", "");
    let list = render(&score, &EngraveOptions::default());
    let strokes = Strokes::default();
    assert_eq!(stem_rect(&list).1, strokes.stem_width);
    assert_eq!(staff_line_height(&list), strokes.staff_line_width);
    assert_eq!(stem_rect(&list).0 + stem_rect(&list).1, head_right(&list));
}

#[test]
fn an_explicit_style_stroke_width_wins() {
    let score = score(
        "3.01",
        "<Style><stemWidth>0.2</stemWidth><staffLineWidth>0.15</staffLineWidth></Style>",
    );
    let list = render(&score, &EngraveOptions::default());
    assert_eq!(stem_rect(&list).1, (0.2 * f64::from(SP)).round() as i32);
    assert_eq!(
        staff_line_height(&list),
        (0.15 * f64::from(SP)).round() as i32
    );
}

#[test]
fn a_reduced_staff_scales_the_stroke_widths() {
    let score = score("4.00", "");
    let options = EngraveOptions {
        part_mag_percent: vec![(0, 60)],
        ..EngraveOptions::default()
    };
    let list = render(&score, &options);
    let mag = EngraveOptions::mag_fixed(60);
    let strokes = Strokes::default();
    let expected_stem = i64::from(strokes.stem_width) * i64::from(mag) / 1024;
    let expected_line = i64::from(strokes.staff_line_width) * i64::from(mag) / 1024;
    assert!((i64::from(stem_rect(&list).1) - expected_stem).abs() <= 1);
    assert!((i64::from(staff_line_height(&list)) - expected_line).abs() <= 1);
    assert!((stem_rect(&list).0 + stem_rect(&list).1 - head_right(&list)).abs() <= 1);
}

fn ledger_rect(list: &DisplayList) -> (i32, i32) {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Rect { w, h, .. } if item.kind == ItemKind::LedgerLine => Some((w, h)),
            _ => None,
        })
        .expect("ledger line")
}

fn notehead_width(list: &DisplayList) -> i32 {
    let (left, _, right, _) = list
        .items
        .iter()
        .find(|item| item.kind == ItemKind::Notehead)
        .and_then(|item| item.bbox(list))
        .expect("notehead");
    right - left
}

#[test]
fn ledger_line_width_and_extension_follow_the_style() {
    // C6 needs ledger lines in treble clef.
    let legacy = score_note("3.01", "", 84);
    let modern = score_note("4.00", "", 84);
    let legacy_list = render(&legacy, &EngraveOptions::default());
    let modern_list = render(&modern, &EngraveOptions::default());
    let legacy_strokes = Strokes::from_style(&legacy.engraving.style);
    let modern_strokes = Strokes::from_style(&modern.engraving.style);
    assert_eq!(
        legacy_strokes.ledger_extension,
        (0.38 * f64::from(SP)).round() as i32
    );
    assert_eq!(
        modern_strokes.ledger_extension,
        (0.33 * f64::from(SP)).round() as i32
    );
    let (legacy_w, legacy_h) = ledger_rect(&legacy_list);
    let (modern_w, modern_h) = ledger_rect(&modern_list);
    let head = notehead_width(&modern_list);
    assert_eq!(legacy_h, legacy_strokes.ledger_width);
    assert_eq!(modern_h, modern_strokes.ledger_width);
    assert_eq!(modern_w, head + 2 * modern_strokes.ledger_extension);
    assert_eq!(legacy_w, head + 2 * legacy_strokes.ledger_extension);

    let explicit = score_note(
        "3.01",
        "<Style><ledgerLineWidth>0.2</ledgerLineWidth>\
         <ledgerLineLength>0.5</ledgerLineLength></Style>",
        84,
    );
    let explicit_list = render(&explicit, &EngraveOptions::default());
    let explicit_strokes = Strokes::from_style(&explicit.engraving.style);
    let (width, height) = ledger_rect(&explicit_list);
    assert_eq!(height, (0.2 * f64::from(SP)).round() as i32);
    assert_eq!(width, head + 2 * explicit_strokes.ledger_extension);
}

fn beam_score(durations: &[(DurationType, u8)], up: bool) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::from_raw(0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let mut time = Segment::new(SegmentType::TimeSig, Fraction::ZERO, 1);
    time.set_element(Track::from_raw(0), SegmentItem::TimeSig(TimeSig::new(4, 4)));
    measure.add_segment(time);
    let mut tick = Fraction::ZERO;
    for &(kind, dots) in durations {
        let duration = Duration::with_dots(kind, dots);
        let note = score.add_note(Note::new(67, 4));
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut rest = ChordRest::chord(duration);
        rest.kind = ChordRestKind::Chord(chord);
        rest.engraving.beam_mode = BeamMode::Auto;
        rest.engraving.beam_direction = Some(if up {
            StemDirection::Up
        } else {
            StemDirection::Down
        });
        let mut segment = Segment::new(SegmentType::ChordRest, tick, 1);
        segment.set_element(Track::from_raw(0), SegmentItem::ChordRest(rest));
        measure.add_segment(segment);
        tick += duration.ticks();
    }
    score.add_measure(measure);
    score
}

fn beamed_score() -> Score {
    beam_score(
        &[
            (DurationType::Eighth, 0),
            (DurationType::Sixteenth, 0),
            (DurationType::Eighth, 0),
        ],
        true,
    )
}

#[test]
fn beam_width_and_beamlet_length_follow_the_style() {
    let mut score = beamed_score();
    score.engraving.style.beam_width_sp = 0.6;
    score.engraving.style.beam_min_len_sp = 1.5;
    let list = render(&score, &EngraveOptions::default());
    let beams: Vec<(i32, i32, i32)> = list
        .items
        .iter()
        .filter_map(|item| match item.geometry {
            Geometry::Beam { x1, x2, width, .. } => Some(((x2 - x1).abs(), width, 0)),
            _ => None,
        })
        .collect();
    let width = (0.6 * f64::from(SP)).round() as i32;
    let beamlet = (1.5 * f64::from(SP)).round() as i32;
    assert!(!beams.is_empty(), "the beamed group draws a beam");
    assert!(beams.iter().all(|&(_, w, _)| w == width), "{beams:?}");
    assert!(
        beams.iter().any(|&(len, _, _)| (len - beamlet).abs() <= 1),
        "a beamlet of beamMinLen: {beams:?}"
    );
}

fn two_quarter_score() -> (Score, Track, Vec<NoteId>) {
    let mut score = Score::new();
    let part = score.add_part(Part::new("Voice", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let track = Track::new(staff, 0);
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::new(4, 1));
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(track, SegmentItem::Clef(Clef::new(ClefType::G)));
    measure.add_segment(clef);
    let mut notes = Vec::new();
    for beat in 0..2 {
        let duration = Duration::quarter();
        let note = score.add_note(Note::new(67, 4));
        notes.push(note);
        let mut chord = Chord::default();
        chord.notes.push(note);
        let mut cr = ChordRest::chord(duration);
        cr.kind = ChordRestKind::Chord(chord);
        let mut segment = Segment::new(SegmentType::ChordRest, Fraction::new(beat, 4), 1);
        segment.set_element(track, SegmentItem::ChordRest(cr));
        measure.add_segment(segment);
    }
    score.add_measure(measure);
    (score, track, notes)
}

#[test]
fn hairpin_width_follows_the_style() {
    for (version, expected) in [(301, 133), (400, 123)] {
        let (mut score, track, _) = two_quarter_score();
        score.engraving.style = StyleSettings::for_msc_version(version);
        let mut spanner = Spanner::new(
            SpannerType::Hairpin(HairpinType::Crescendo),
            SpannerAnchor::new(Fraction::ZERO, track),
            SpannerAnchor::new(Fraction::new(1, 4), track),
        );
        spanner.hairpin = Some(Hairpin::new());
        score.add_spanner(spanner);
        let list = render(&score, &EngraveOptions::default());
        let width = list
            .items
            .iter()
            .find_map(|item| match item.geometry {
                Geometry::Beam { width, .. } if item.kind == ItemKind::Hairpin => Some(width),
                _ => None,
            })
            .expect("a hairpin stroke");
        assert_eq!(width, expected, "version {version}");
    }
}

#[test]
fn slur_contour_and_mid_thickness_follow_the_style() {
    for (version, end, mid) in [(301, 72, 82), (400, 51, 164)] {
        let (mut score, track, _) = two_quarter_score();
        score.engraving.style = StyleSettings::for_msc_version(version);
        let mut spanner = Spanner::new(
            SpannerType::Slur,
            SpannerAnchor::new(Fraction::ZERO, track),
            SpannerAnchor::new(Fraction::new(1, 4), track),
        );
        spanner.notation = Some(SpannerNotation::Slur(Slur {
            placement: Some(Placement::Above),
            visible: true,
        }));
        score.add_spanner(spanner);
        let list = render(&score, &EngraveOptions::default());
        let path = list
            .items
            .iter()
            .find_map(|item| match item.geometry {
                Geometry::Curve(path) if item.kind == ItemKind::Slur => Some(path),
                _ => None,
            })
            .expect("a slur outline");
        assert_eq!(path.stroke, end, "version {version}");
        // For a horizontal slur the controls are offset vertically by
        // `2 * (slurMidWidth - slurEndWidth)` (`slurtielayout.cpp:3185`).
        assert_eq!(
            (path.back1.1 - path.c1.1).abs(),
            2 * mid,
            "version {version}"
        );
    }
}

fn stem_rects(list: &DisplayList) -> Vec<(i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Stem)
        .filter_map(|item| match item.geometry {
            Geometry::Rect { x, w, .. } => Some((x, w)),
            _ => None,
        })
        .collect()
}

fn beam_spans(list: &DisplayList) -> Vec<(i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == ItemKind::Beam)
        .filter_map(|item| match item.geometry {
            Geometry::Beam { x1, x2, .. } => Some((x1.min(x2), x1.max(x2))),
            _ => None,
        })
        .collect()
}

#[test]
fn a_beam_spans_first_stem_left_to_last_stem_right() {
    for up in [true, false] {
        let score = beam_score(&[(DurationType::Eighth, 0), (DurationType::Eighth, 0)], up);
        let list = render(&score, &EngraveOptions::default());
        let stems = stem_rects(&list);
        assert_eq!(stems.len(), 2);
        let left = stems.iter().map(|&(x, _)| x).min().expect("left stem");
        let right = stems.iter().map(|&(x, w)| x + w).max().expect("right stem");
        let spans = beam_spans(&list);
        assert_eq!(spans.len(), 1, "up {up}: {spans:?}");
        let (beam_left, beam_right) = spans[0];
        assert!(
            (beam_left - left).abs() <= 1,
            "up {up}: beam left {beam_left}, stem left {left}"
        );
        assert!(
            (beam_right - right).abs() <= 1,
            "up {up}: beam right {beam_right}, stem right {right}"
        );
    }
}

#[test]
fn a_backward_beamlet_starts_at_the_stem_right_edge() {
    let score = beam_score(
        &[(DurationType::Eighth, 1), (DurationType::Sixteenth, 0)],
        true,
    );
    let list = render(&score, &EngraveOptions::default());
    let min_len = Strokes::default().beam_min_len;
    let beamlet = beam_spans(&list)
        .into_iter()
        .find(|&(left, right)| (right - left - min_len).abs() <= 1)
        .expect("a beamlet");
    let stems = stem_rects(&list);
    let right = stems
        .iter()
        .map(|&(x, w)| x + w)
        .max()
        .expect("the last stem");
    assert!(
        (beamlet.1 - right).abs() <= 1,
        "beamlet right {} vs last stem right {right}",
        beamlet.1
    );
}

fn tied_and_slurred_score(style: StyleSettings) -> Score {
    let (mut score, track, notes) = two_quarter_score();
    score.engraving.style = style;
    let (first, second) = (notes[0], notes[1]);
    score.notes[first.index()].tie_forward = Some(second);
    score.notes[first.index()].tie_forward_visible = true;
    score.notes[second.index()].tie_back = Some(first);
    let mut spanner = Spanner::new(
        SpannerType::Slur,
        SpannerAnchor::new(Fraction::ZERO, track),
        SpannerAnchor::new(Fraction::new(1, 4), track),
    );
    spanner.notation = Some(SpannerNotation::Slur(Slur {
        placement: Some(Placement::Above),
        visible: true,
    }));
    score.add_spanner(spanner);
    score
}

fn curve_of(list: &DisplayList, kind: ItemKind) -> scoretk_engrave::display::CurvePath {
    list.items
        .iter()
        .find_map(|item| match item.geometry {
            Geometry::Curve(path) if item.kind == kind => Some(path),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a {kind:?} outline"))
}

#[test]
fn tie_and_slur_widths_use_their_own_style_keys_by_version() {
    let fixed = |value: f64| (value * f64::from(SP)).round() as i32;
    // 4.50: tieEndWidth changes the tie only, not the slur.
    let style = score_note("4.50", "<Style><tieEndWidth>0.1</tieEndWidth></Style>", 67)
        .engraving
        .style;
    let list = render(&tied_and_slurred_score(style), &EngraveOptions::default());
    let tie = curve_of(&list, ItemKind::Tie);
    let slur = curve_of(&list, ItemKind::Slur);
    assert_eq!(tie.stroke, fixed(0.1));
    assert_eq!(slur.stroke, fixed(0.05));
    assert_eq!(
        (tie.back1.1 - tie.c1.1).abs(),
        2 * (fixed(0.21) - fixed(0.1))
    );
    assert_eq!(
        (slur.back1.1 - slur.c1.1).abs(),
        2 * (fixed(0.21) - fixed(0.05))
    );

    // 3.01: slurEndWidth applies to both the slur and the tie
    // (`style/style.cpp:438-453`).
    let style = score_note(
        "3.01",
        "<Style><slurEndWidth>0.1</slurEndWidth></Style>",
        67,
    )
    .engraving
    .style;
    let list = render(&tied_and_slurred_score(style), &EngraveOptions::default());
    let tie = curve_of(&list, ItemKind::Tie);
    let slur = curve_of(&list, ItemKind::Slur);
    assert_eq!(tie.stroke, fixed(0.1));
    assert_eq!(slur.stroke, fixed(0.1));
    assert_eq!(
        (tie.back1.1 - tie.c1.1).abs(),
        2 * (fixed(0.15) - fixed(0.1))
    );
    assert_eq!(
        (slur.back1.1 - slur.c1.1).abs(),
        2 * (fixed(0.15) - fixed(0.1))
    );
}
