// SPDX-License-Identifier: GPL-3.0-only
//
// Copyright (C) 2026 jperon
//
// This file is original: tests of styled text runs and decorations.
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

//! Partial rich text: bold/italic fragments, explicit sizes, underline and
//! strike (`TextFragment::font`, `TextLayout::layoutTextBlock`,
//! `TDraw::draw(const TextFragment&, ...)`), and the plain-text identity.

use scoretk_core::model::{
    Annotation, Chord, ChordRest, ChordRestKind, Clef, ClefType, Credit, CreditJustify,
    CreditStyle, Duration, Fraction, FrameText, Measure, Note, Part, RichText, Score, Segment,
    SegmentItem, SegmentType, Staff, StaffText, Track, VerticalFrame, VerticalFrameKind,
};
use scoretk_engrave::display::DisplayList;
use scoretk_engrave::display::{Geometry, ItemKind};
use scoretk_engrave::Engraver;
use scoretk_musescore_import::{read::read_score, MsczContainer};
use scoretk_smufl::text_advance;

fn witness(bytes: &[u8]) -> Score {
    let container = MsczContainer::from_bytes(bytes).expect("container");
    read_score(&container).expect("read witness")
}

fn text_items(list: &DisplayList, kind: ItemKind) -> Vec<(u16, i32, i32, i32, bool, bool)> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| match item.geometry {
            Geometry::Text {
                codepoint,
                x,
                y,
                size,
                bold,
                italic,
            } => Some((codepoint, x, y, size, bold, italic)),
            _ => None,
        })
        .collect()
}

fn rule_items(list: &DisplayList, kind: ItemKind) -> Vec<(i32, i32, i32, i32)> {
    list.items
        .iter()
        .filter(|item| item.kind == kind)
        .filter_map(|item| match item.geometry {
            Geometry::Beam {
                x1,
                y1,
                x2,
                y2,
                width,
            } => Some((x1, y1, x2, y2 + width)),
            _ => None,
        })
        .collect()
}

#[test]
fn expression_partial_bold_italic_and_underline() {
    let score = witness(include_bytes!("../../../tests/corpus/v4/expression-1.mscx"));
    let engraver = Engraver::from_score(&score).expect("engrave expression-1");
    let list = engraver.page(0);
    let glyphs = text_items(&list, ItemKind::StaffText);
    assert!(
        glyphs
            .iter()
            .any(|&(_, _, _, _, bold, italic)| bold && italic),
        "measure 3 <b>text</b> in an italic expression"
    );
    assert!(
        glyphs
            .iter()
            .any(|&(_, _, _, _, bold, italic)| !bold && italic),
        "measure 4 <i>expr </i>"
    );
    assert!(
        glyphs
            .iter()
            .any(|&(_, _, _, _, bold, italic)| !bold && !italic),
        "measure 4 upright <u>text</u> after <italic>0</italic>"
    );

    let rules = rule_items(&list, ItemKind::StaffText);
    assert_eq!(rules.len(), 1, "one underline in expression-1");
    let (x1, top, x2, bottom) = rules[0];
    let thickness = bottom - top;
    let centre = (top + bottom) / 2;
    // The underlined run is the upright "text" at measure 4.
    let roman: Vec<_> = glyphs
        .iter()
        .filter(|&&(_, _, _, _, bold, italic)| !bold && !italic)
        .copied()
        .collect();
    assert!(!roman.is_empty());
    let baseline = roman[0].2;
    let em = roman[0].3;
    assert!(
        (centre - (baseline + 109 * em / 1000)).abs() <= 3,
        "underline centre {centre} below baseline {baseline}, em {em}"
    );
    assert!(
        (thickness - 61 * em / 1000).abs() <= 2,
        "underline thickness {thickness}, em {em}"
    );
    let first = roman
        .iter()
        .find(|&&(cp, ..)| cp == u16::from(b't'))
        .expect("first t of text");
    assert_eq!(x1, first.1);
    let advance: i32 = "text"
        .chars()
        .map(|c| text_advance(c as u16, em, false, false))
        .sum();
    assert_eq!(x2, x1 + advance);
}

fn plain_staff_score(markup: &str) -> Score {
    let mut score = Score::new();
    let part = score.add_part(Part::new("V", "V."));
    let staff = score.add_staff_with(part, Staff::new(part));
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(staff, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
    segment.add_annotation(
        Track::new(staff, 0),
        Annotation::StaffText(StaffText::new(markup)),
    );
    measure.add_segment(segment);
    score.add_measure(measure);
    score
}

#[test]
fn unmarked_text_keeps_the_plain_glyph_sequence() {
    let score = plain_staff_score("abc");
    let page = Engraver::from_score(&score).expect("engrave").page(0);
    let glyphs = text_items(&page, ItemKind::StaffText);
    assert_eq!(glyphs.len(), 3, "one glyph per character");
    assert!(rule_items(&page, ItemKind::StaffText).is_empty());
    let (cp0, x0, y0, em, bold, italic) = glyphs[0];
    assert_eq!(cp0, u16::from(b'a'));
    assert_eq!((bold, italic), (false, false));
    let expected_cps: Vec<(u16, i32)> = "abc"
        .chars()
        .scan(x0, |x, c| {
            let cp = c as u16;
            let here = *x;
            *x += text_advance(cp, em, false, false);
            Some((cp, here))
        })
        .collect();
    let got: Vec<(u16, i32)> = glyphs.iter().map(|&(cp, x, ..)| (cp, x)).collect();
    assert_eq!(got, expected_cps);
    assert!(glyphs
        .iter()
        .all(|&(_, _, y, size, b, i)| y == y0 && size == em && !b && !i));
}

fn frame_score(markup: &str) -> Score {
    let mut score = plain_staff_score("");
    // Replace the empty staff text with a TBox carrying rich markup.
    score.measures.clear();
    let staff = score.staves[0].id;
    let mut measure = Measure::new(0, Fraction::ZERO, Fraction::ONE);
    let mut clef = Segment::new(SegmentType::HeaderClef, Fraction::ZERO, 1);
    clef.set_element(
        Track::new(staff, 0),
        SegmentItem::Clef(Clef::new(ClefType::G)),
    );
    measure.add_segment(clef);
    let note = score.add_note(Note::new(67, 14));
    let mut chord = Chord::default();
    chord.notes.push(note);
    let mut rest = ChordRest::chord(Duration::whole());
    rest.kind = ChordRestKind::Chord(chord);
    let mut segment = Segment::new(SegmentType::ChordRest, Fraction::ZERO, 1);
    segment.set_element(Track::new(staff, 0), SegmentItem::ChordRest(rest));
    measure.add_segment(segment);
    score.add_measure(measure);
    score.engraving.vertical_frames.push(VerticalFrame {
        measure: 0,
        kind: VerticalFrameKind::Text,
        texts: vec![FrameText {
            text: RichText::new(markup),
            justify: CreditJustify::Left,
            font_size: None,
        }],
        ..VerticalFrame::default()
    });
    score
}

#[test]
fn frame_text_renders_partial_faces_and_decorations() {
    let score = frame_score("a<b>b</b><i>i</i><u>u</u><s>s</s>");
    let page = Engraver::from_score(&score).expect("engrave frame").page(0);
    let glyphs = text_items(&page, ItemKind::Text);
    let flags: Vec<(char, bool, bool)> = glyphs
        .iter()
        .filter_map(|&(cp, _, _, _, bold, italic)| {
            char::from_u32(u32::from(cp)).map(|c| (c, bold, italic))
        })
        .collect();
    assert!(flags.contains(&('a', false, false)));
    assert!(flags.contains(&('b', true, false)));
    assert!(flags.contains(&('i', false, true)));
    // Underline and strike rules are drawn as filled bands of the same kind.
    let rules = rule_items(&page, ItemKind::Text);
    assert_eq!(rules.len(), 2, "underline + strike: {rules:?}");
}

#[test]
fn credit_text_renders_partial_faces_and_decorations() {
    let mut score = frame_score("");
    score.engraving.vertical_frames.clear();
    let mut credit = Credit::new(
        RichText::new("A <b>B</b> <i>I</i> <u>U</u> <s>S</s>"),
        CreditStyle::Title,
    );
    credit.page = 1;
    score.add_credit(credit);
    let page = Engraver::from_score(&score)
        .expect("engrave credit")
        .page(0);
    let glyphs = text_items(&page, ItemKind::Text);
    assert!(glyphs.iter().any(|&(_, _, _, _, b, i)| b && !i));
    assert!(glyphs.iter().any(|&(_, _, _, _, b, i)| !b && i));
    let rules = rule_items(&page, ItemKind::Text);
    assert_eq!(rules.len(), 2, "underline + strike in a credit: {rules:?}");
}
